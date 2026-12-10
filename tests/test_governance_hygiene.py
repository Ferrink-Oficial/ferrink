import json
import subprocess
import tomllib
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]


def evaluate_license_expression(expr: str, allowed: set[str]) -> bool:
    """Evaluate a simple SPDX license expression (`AND`, `OR`, `/`, parentheses) against `allowed`."""
    normalized = expr.replace("/", " OR ").replace("(", " ( ").replace(")", " ) ")
    tokens = [tok for tok in normalized.split() if tok]
    if not tokens:
        return False

    pos = 0

    def parse_or() -> bool:
        nonlocal pos
        left = parse_and()
        while pos < len(tokens) and tokens[pos] == "OR":
            pos += 1
            right = parse_and()
            left = left or right
        return left

    def parse_and() -> bool:
        nonlocal pos
        left = parse_atom()
        while pos < len(tokens) and tokens[pos] == "AND":
            pos += 1
            right = parse_atom()
            left = left and right
        return left

    def parse_atom() -> bool:
        nonlocal pos
        if pos >= len(tokens):
            raise ValueError(f"Unexpected end of SPDX expression: {expr!r}")
        tok = tokens[pos]
        if tok == "(":
            pos += 1
            val = parse_or()
            if pos >= len(tokens) or tokens[pos] != ")":
                raise ValueError(f"Unclosed parenthesis in SPDX expression: {expr!r}")
            pos += 1
            return val
        if tok in ("AND", "OR", ")"):
            raise ValueError(f"Unexpected token {tok!r} in SPDX expression: {expr!r}")
        pos += 1
        return tok in allowed

    result = parse_or()
    if pos != len(tokens):
        raise ValueError(f"Trailing tokens in SPDX expression: {expr!r}")
    return result


def validate_governance_inventory(
    root: Path,
    cargo_packages: list[dict],
    allowed_licenses: set[str],
) -> list[str]:
    """Return a list of governance, license, notice, or hygiene violations (empty when valid)."""
    errors: list[str] = []

    required_files = [
        "LICENSE",
        "NOTICE",
        "SECURITY.md",
        "CONTRIBUTING.md",
        "CODE_OF_CONDUCT.md",
        "tests/wpt/LICENSE",
    ]
    for rel in required_files:
        path = root / rel
        if not path.is_file() or path.stat().st_size == 0:
            errors.append(f"Missing or empty required file: {rel}")

    license_path = root / "LICENSE"
    if license_path.is_file():
        license_text = license_path.read_text(encoding="utf-8")
        if "Apache License" not in license_text or "Version 2.0, January 2004" not in license_text:
            errors.append("Root LICENSE does not contain canonical Apache-2.0 text")

    notice_path = root / "NOTICE"
    notice_text = notice_path.read_text(encoding="utf-8") if notice_path.is_file() else ""
    if "tests/wpt/LICENSE" not in notice_text:
        errors.append("NOTICE does not attribute tests/wpt/LICENSE")

    manifest_path = root / "assets/fonts/MANIFEST.json"
    if not manifest_path.is_file():
        errors.append("Missing assets/fonts/MANIFEST.json")
    else:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        for font in manifest.get("fonts", []):
            font_file = font["file"]
            license_file = font["license_file"]
            if not (root / "assets/fonts" / font_file).is_file():
                errors.append(f"Missing bundled font file: {font_file}")
            if not (root / "assets/fonts" / license_file).is_file():
                errors.append(f"Missing font license file: {license_file}")
            if font_file not in notice_text:
                errors.append(f"NOTICE does not mention bundled font: {font_file}")
            if license_file not in notice_text:
                errors.append(f"NOTICE does not reference font license file: {license_file}")

    excluded_roots = {".git", ".venv", "target", "node_modules", "runs", ".automation-runs"}
    for item in root.rglob("*:Zone.Identifier"):
        if not (set(item.relative_to(root).parts) & excluded_roots):
            errors.append(f"OS Zone.Identifier artifact present: {item.relative_to(root)}")

    for pkg in cargo_packages:
        name = pkg.get("name", "<unknown>")
        lic = pkg.get("license") or ""
        if pkg.get("source") is None:
            if lic != "Apache-2.0":
                errors.append(f"Workspace crate {name} must declare license = 'Apache-2.0' (got {lic!r})")
            if not pkg.get("repository"):
                errors.append(f"Workspace crate {name} missing repository metadata")
            if not pkg.get("homepage"):
                errors.append(f"Workspace crate {name} missing homepage metadata")
        else:
            if not lic or not evaluate_license_expression(lic, allowed_licenses):
                errors.append(f"Dependency {name} has disallowed or missing license {lic!r}")

    return errors


class GovernanceHygieneTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        deny_cfg = tomllib.loads((REPO_ROOT / "deny.toml").read_text(encoding="utf-8"))
        cls.allowed_licenses = set(deny_cfg["licenses"]["allow"])
        cls.deny_private_ignore = deny_cfg["licenses"].get("private", {}).get("ignore", True)
        raw_meta = subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked"],
            cwd=REPO_ROOT,
        )
        cls.cargo_packages = json.loads(raw_meta)["packages"]

    def test_repository_governance_notices_licenses_and_hygiene(self) -> None:
        self.assertFalse(
            self.deny_private_ignore,
            "deny.toml must enforce license checks on workspace crates (private.ignore = false)",
        )
        errors = validate_governance_inventory(
            REPO_ROOT,
            self.cargo_packages,
            self.allowed_licenses,
        )
        self.assertEqual(errors, [])

    def test_negative_checks_detect_missing_notice_disallowed_license_and_zone_files(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            tmp_root = Path(tmp)
            for rel in [
                "LICENSE",
                "NOTICE",
                "SECURITY.md",
                "CONTRIBUTING.md",
                "CODE_OF_CONDUCT.md",
                "tests/wpt/LICENSE",
                "assets/fonts/MANIFEST.json",
                "assets/fonts/LICENSE-DejaVu.txt",
                "assets/fonts/LICENSE-Liberation.txt",
            ]:
                src = REPO_ROOT / rel
                dst = tmp_root / rel
                dst.parent.mkdir(parents=True, exist_ok=True)
                dst.write_bytes(src.read_bytes())

            manifest = json.loads((REPO_ROOT / "assets/fonts/MANIFEST.json").read_text(encoding="utf-8"))
            for font in manifest["fonts"]:
                (tmp_root / "assets/fonts" / font["file"]).write_bytes(b"TTF")

            # Baseline synthetic copy passes cleanly.
            valid_pkgs = [
                {
                    "name": "render-core",
                    "source": None,
                    "license": "Apache-2.0",
                    "repository": "https://github.com/ferrink/ferrink",
                    "homepage": "https://ferrink.dev",
                },
                {
                    "name": "safe-dep",
                    "source": "registry+https://github.com/rust-lang/crates.io-index",
                    "license": "(MIT OR Apache-2.0) AND Unicode-3.0",
                },
            ]
            self.assertEqual(
                validate_governance_inventory(tmp_root, valid_pkgs, self.allowed_licenses),
                [],
            )

            # 1. Disallowed copyleft dependency must fail.
            bad_dep_pkgs = valid_pkgs + [
                {
                    "name": "copyleft-dep",
                    "source": "registry+https://github.com/rust-lang/crates.io-index",
                    "license": "AGPL-3.0-only",
                }
            ]
            dep_errors = validate_governance_inventory(tmp_root, bad_dep_pkgs, self.allowed_licenses)
            self.assertTrue(any("copyleft-dep" in err for err in dep_errors))

            # 2. Workspace crate without Apache-2.0 must fail.
            bad_ws_pkgs = [
                {
                    "name": "render-core",
                    "source": None,
                    "license": "",
                    "repository": "",
                    "homepage": "",
                }
            ]
            ws_errors = validate_governance_inventory(tmp_root, bad_ws_pkgs, self.allowed_licenses)
            self.assertEqual(len(ws_errors), 3)

            # 3. Missing font attribution in NOTICE and stray :Zone.Identifier must fail.
            (tmp_root / "NOTICE").write_text("Ferrink\n", encoding="utf-8")
            (tmp_root / "stray.txt:Zone.Identifier").write_text("[ZoneTransfer]\n", encoding="utf-8")
            hygiene_errors = validate_governance_inventory(tmp_root, valid_pkgs, self.allowed_licenses)
            self.assertTrue(any("NOTICE" in err for err in hygiene_errors))
            self.assertTrue(any("Zone.Identifier" in err for err in hygiene_errors))


if __name__ == "__main__":
    unittest.main()
