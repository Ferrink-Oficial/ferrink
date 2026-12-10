"""Read resource limits for the current process's visible Linux cgroups.

Limits may also be imposed above the visible mount root and cannot be observed
from inside a cgroup namespace. Missing or malformed files are reported as None.
"""
from pathlib import Path, PurePosixPath
import re


def _unescape(value):
    return re.sub(r"\\([0-7]{3})", lambda m: chr(int(m.group(1), 8)), value)


def _mounts(text):
    for line in text.splitlines():
        before, sep, after = line.partition(" - ")
        fields, details = before.split(), after.split()
        if not sep or len(fields) < 6 or len(details) < 3:
            continue
        if details[0] in ("cgroup", "cgroup2"):
            yield (details[0], PurePosixPath(_unescape(fields[3])),
                   Path(_unescape(fields[4])), set(details[2].split(",")))


def _memberships(text):
    groups = {}
    for line in text.splitlines():
        parts = line.split(":", 2)
        if len(parts) != 3 or not parts[2].startswith("/"):
            continue
        for controller in parts[1].split(","):
            groups[controller] = PurePosixPath(parts[2])
    return groups


def _resolve(mounts, groups, controller):
    candidates = []
    for kind, root, mount, controllers in mounts:
        if kind == "cgroup2" and controller in groups:
            continue
        key = "" if kind == "cgroup2" else controller
        if kind == "cgroup" and controller not in controllers:
            continue
        group = groups.get(key)
        if group is None:
            continue
        try:
            relative = group.relative_to(root)
        except ValueError:
            continue
        if ".." in relative.parts:
            continue
        candidates.append((len(root.parts), kind, mount, mount.joinpath(*relative.parts)))
    if not candidates:
        return None
    _, kind, mount, leaf = max(candidates, key=lambda item: item[0])
    return kind, mount, leaf


def _read(path):
    try:
        return path.read_text().strip()
    except (OSError, UnicodeError):
        return None


def _number(value):
    try:
        number = int(value)
        return number if number >= 0 else None
    except (TypeError, ValueError):
        return None


def _ancestors(mount, leaf):
    while True:
        yield leaf
        if leaf == mount:
            break
        leaf = leaf.parent


def read_cgroup(proc_cgroup=Path('/proc/self/cgroup'), mountinfo=Path('/proc/self/mountinfo')):
    """Return observable CPU quota and memory metrics, or None when unavailable.

    CPU quota and memory limit are the tightest visible finite ancestor limits.
    Current and peak memory and cumulative CPU usage describe the process's
    cgroup, including other members and descendants, not just benchmark workers.
    """
    groups = _memberships(_read(Path(proc_cgroup)) or "")
    mounts = list(_mounts(_read(Path(mountinfo)) or ""))
    result = {"cpu_quota_cores": None, "memory_current_bytes": None,
              "memory_peak_bytes": None, "memory_limit_bytes": None,
              "cpu_path": None, "memory_path": None, "cpu_version": None,
              "memory_version": None, "cpu_usage_ns": None,
              "cpu_usage_path": None, "cpu_usage_version": None}
    for controller in ("cpu", "memory"):
        resolved = _resolve(mounts, groups, controller)
        if resolved is None:
            continue
        kind, mount, leaf = resolved
        version = 2 if kind == "cgroup2" else 1
        result[f"{controller}_path"] = str(leaf)
        result[f"{controller}_version"] = version
        if controller == "cpu":
            limits = []
            for path in _ancestors(mount, leaf):
                if version == 2:
                    fields = (_read(path / 'cpu.max') or '').split()
                    quota, period = (_number(fields[0]), _number(fields[1])) if len(fields) == 2 else (None, None)
                else:
                    quota = _number(_read(path / 'cpu.cfs_quota_us'))
                    period = _number(_read(path / 'cpu.cfs_period_us'))
                if quota is not None and quota > 0 and period:
                    limits.append(quota / period)
            result['cpu_quota_cores'] = min(limits, default=None)
        else:
            current, peak, limit = (("memory.current", "memory.peak", "memory.max") if version == 2 else
                                    ("memory.usage_in_bytes", "memory.max_usage_in_bytes", "memory.limit_in_bytes"))
            result['memory_current_bytes'] = _number(_read(leaf / current))
            result['memory_peak_bytes'] = _number(_read(leaf / peak))
            limits = [_number(_read(path / limit)) for path in _ancestors(mount, leaf)]
            # v1 encodes unlimited using a page-aligned value near LONG_MAX.
            limits = [value for value in limits if value is not None and (version == 2 or value < 2**60)]
            result['memory_limit_bytes'] = min(limits, default=None)
    accounting = _resolve(mounts, groups, "cpuacct")
    if accounting is not None:
        kind, _, leaf = accounting
        result["cpu_usage_path"] = str(leaf)
        result["cpu_usage_version"] = 2 if kind == "cgroup2" else 1
        if kind == "cgroup2":
            lines = (_read(leaf / "cpu.stat") or "").splitlines()
            values = [line.split() for line in lines if line.split()[:1] == ["usage_usec"]]
            if len(values) == 1 and len(values[0]) == 2:
                usage = _number(values[0][1])
                if usage is not None:
                    result["cpu_usage_ns"] = usage * 1000
        else:
            result["cpu_usage_ns"] = _number(_read(leaf / "cpuacct.usage"))
    return result
