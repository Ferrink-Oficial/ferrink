"""Collect reproducible, content-addressed benchmark inputs and runtime pins.

These observations do not establish that the machine is isolated or that its
configuration remains unchanged during a run. Compare them before each run.
"""

import hashlib
from importlib import metadata
import os
from pathlib import Path
import platform
import shlex
import subprocess
import shutil
import sys


def _sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _tree(directory, *, python_sources_only=False):
    directory = Path(directory).resolve(strict=True)
    if not directory.is_dir():
        raise ValueError(f"Not a directory: {directory}")
    files = {}
    for path in sorted(directory.rglob("*")):
        if path.is_symlink():
            raise ValueError(f"Symlinks are not supported in fingerprinted trees: {path}")
        if path.is_file() and (not python_sources_only or path.suffix == ".py"):
            files[path.relative_to(directory).as_posix()] = _sha256(path)
    if not files:
        raise ValueError(f"Empty fingerprinted tree: {directory}")
    return files


def _package(name):
    try:
        return metadata.version(name)
    except metadata.PackageNotFoundError:
        return None


def _file(path):
    resolved = Path(path).resolve(strict=True)
    if not resolved.is_file():
        raise ValueError(f"Not a file: {resolved}")
    return {"path": str(resolved), "sha256": _sha256(resolved)}


def _executable(command):
    args = shlex.split(command)
    if not args:
        raise ValueError("Empty engine command")
    executable = shutil.which(args[0])
    if executable is None:
        raise ValueError(f"Engine executable not found: {args[0]}")
    # A command may invoke a script through an interpreter. Pin existing file
    # arguments too, but do not assume that flags or arbitrary values are files.
    arguments = {}
    for index, value in enumerate(args[1:], 1):
        path = Path(value)
        if path.is_file():
            arguments[str(index)] = _file(path)
    return {"argv": args, "executable": _file(executable), "file_arguments": arguments}



def _tool(name):
    """Pin the tool executable, without reading configuration or its contents."""
    path = shutil.which(name)
    if path is None:
        return {"status": "unavailable"}
    try:
        return {"status": "available", "binary": _file(path)}
    except OSError:
        return {"status": "unavailable"}


def _font_inventory():
    # Fontconfig supplies actual configured font files, not its configuration
    # files, which may contain user-specific or sensitive data.
    tool = _tool("fc-list")
    inventory = {"status": "unavailable", "fontconfig": tool, "files": {}}
    if tool["status"] != "available":
        return inventory
    try:
        output = subprocess.run(
            [tool["binary"]["path"], "--format", "%{file}\\n"],
            check=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=30,
        ).stdout
        paths = output.decode("utf-8").splitlines()
        if not paths or any(not path for path in paths):
            return inventory
        files = {}
        for path in sorted(set(paths)):
            entry = _file(path)
            files[entry["path"]] = entry["sha256"]
        inventory.update(status="available", files=files)
    except (OSError, ValueError, UnicodeError, subprocess.SubprocessError):
        pass
    return inventory


def _bundled_fonts():
    directory = Path(__file__).resolve().parent.parent / "assets" / "fonts"
    if not directory.is_dir():
        return {"status": "unavailable", "files": {}}
    try:
        paths = sorted(directory.rglob("*"))
        if any(path.is_symlink() for path in paths) or directory.is_symlink():
            return {"status": "unavailable", "files": {}}
        files = {path.relative_to(directory).as_posix(): _sha256(path) for path in paths
                 if path.is_file() and path.suffix.lower() in (".ttf", ".otf", ".ttc")}
    except OSError:
        return {"status": "unavailable", "files": {}}
    return {"status": "available" if files else "unavailable", "files": files}

def collect_provenance(corpus_dir, engines):
    """Return JSON-serializable observations for a predeclared campaign.

    ``engines`` maps selected engine names to the candidate command, Chromium
    executable path, or None for the built-in WeasyPrint engine. Missing pins
    raise rather than being represented as an apparently valid observation.
    """
    pins = {}
    for name, command in sorted(engines.items()):
        if name == "candidate":
            if not command:
                raise ValueError("Candidate command is required")
            pins[name] = _executable(command)
        elif name == "chromium":
            if not command:
                command = shutil.which("chromium") or shutil.which("google-chrome")
            if not command:
                from playwright.sync_api import sync_playwright
                with sync_playwright() as playwright:
                    command = playwright.chromium.executable_path
            executable = shutil.which(command) or command
            version = subprocess.check_output([executable, "--version"], text=True, timeout=10).strip()
            if not version:
                raise ValueError("Chromium did not report its version")
            pins[name] = {"binary": _file(executable), "version": version,
                          "playwright": _package("playwright")}
        elif name == "weasyprint":
            version = _package("WeasyPrint")
            if version is None:
                raise ValueError("WeasyPrint is not installed")
            pins[name] = {"package_version": version}
        else:
            raise ValueError(f"Unknown engine: {name}")
    if not pins:
        raise ValueError("At least one engine is required")
    package_names = ("WeasyPrint", "playwright", "psutil", "Pillow", "pypdf", "pypdfium2", "reportlab")
    return {
        "schema_version": 1,
        "corpus_files_sha256": _tree(corpus_dir),
        "pdfbench_files_sha256": _tree(Path(__file__).parent, python_sources_only=True),
        "engines": pins,
        "font_inventory": {"fontconfig": _font_inventory(), "bundled": _bundled_fonts()},
        "evidence_tools": {name: _tool(name) for name in ("pdftotext", "pdftoppm")},
        "environment": {
            "python": sys.version,
            "python_executable": _file(sys.executable),
            "platform": platform.platform(),
            "machine": platform.machine(),
            "processor": platform.processor(),
            "cpu_count": os.cpu_count(),
            "cpu_affinity": sorted(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None,
            "locale_environment": {key: os.environ.get(key) for key in ("LANG", "LC_ALL", "LC_CTYPE", "TZ")},
            "packages": {name: _package(name) for name in package_names},
        },
    }
