from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from pdfbench.cgroup import read_cgroup


def put(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)


class CgroupTests(unittest.TestCase):
    def setUp(self):
        self.directory = Path(self.enterContext(TemporaryDirectory()))

    def test_v2_nested_limits_and_metrics(self):
        tmp_path = self.directory
        mount = tmp_path / 'unified'
        leaf = mount / 'child' / 'job'
        put(tmp_path / 'cgroup', '0::/tenant/child/job\n')
        put(tmp_path / 'mountinfo', f'22 1 0:22 /tenant {mount} rw - cgroup2 cgroup rw\n')
        put(mount / 'cpu.max', '200000 100000')
        put(mount / 'child' / 'cpu.max', '50000 100000')
        put(leaf / 'cpu.max', 'max 100000')
        put(mount / 'memory.max', '1000')
        put(mount / 'child' / 'memory.max', '500')
        put(leaf / 'memory.max', 'max')
        put(leaf / 'memory.current', '100')
        put(leaf / 'memory.peak', '200')
        result = read_cgroup(tmp_path / 'cgroup', tmp_path / 'mountinfo')
        assert result['cpu_quota_cores'] == 0.5
        assert result['memory_limit_bytes'] == 500
        assert result['memory_current_bytes'] == 100
        assert result['memory_peak_bytes'] == 200
        assert result['memory_path'] == str(leaf)
        assert result['cpu_version'] == result['memory_version'] == 2


    def test_v1_separate_mounts_unlimited_and_parent_quota(self):
        tmp_path = self.directory
        cpu, memory = tmp_path / 'cpu', tmp_path / 'memory'
        put(tmp_path / 'cgroup', '2:cpu,cpuacct:/group/job\n3:memory:/group/job\n')
        put(tmp_path / 'mountinfo', f'1 0 0:1 /group {cpu} rw - cgroup cgroup rw,cpu,cpuacct\n2 0 0:2 /group {memory} rw - cgroup cgroup rw,memory\n')
        put(cpu / 'cpu.cfs_quota_us', '150000')
        put(cpu / 'cpu.cfs_period_us', '100000')
        put(cpu / 'job' / 'cpu.cfs_quota_us', '-1')
        put(cpu / 'job' / 'cpu.cfs_period_us', '100000')
        put(memory / 'memory.limit_in_bytes', '9223372036854771712')
        put(memory / 'job' / 'memory.limit_in_bytes', '4096')
        put(memory / 'job' / 'memory.usage_in_bytes', '123')
        put(memory / 'job' / 'memory.max_usage_in_bytes', '456')
        result = read_cgroup(tmp_path / 'cgroup', tmp_path / 'mountinfo')
        assert result['cpu_quota_cores'] == 1.5
        assert result['memory_limit_bytes'] == 4096
        assert result['memory_current_bytes'] == 123
        assert result['memory_peak_bytes'] == 456
        assert result['cpu_version'] == result['memory_version'] == 1


    def test_missing_malformed_and_unmatched_are_unavailable(self):
        tmp_path = self.directory
        mount = tmp_path / 'cgroup mount'
        put(tmp_path / 'cgroup', '0::/elsewhere/job\n')
        escaped = str(mount).replace(' ', r'\040')
        put(tmp_path / 'mountinfo', f'1 0 0:1 /tenant {escaped} rw - cgroup2 cgroup rw\n')
        assert read_cgroup(tmp_path / 'cgroup', tmp_path / 'mountinfo')['cpu_path'] is None
        put(tmp_path / 'cgroup', '0::/tenant/job\n')
        put(mount / 'job' / 'cpu.max', '1 0')
        put(mount / 'job' / 'memory.current', 'bad')
        result = read_cgroup(tmp_path / 'cgroup', tmp_path / 'mountinfo')
        assert result['cpu_path'] == str(mount / 'job')
        assert result['cpu_quota_cores'] is None
        assert result['memory_current_bytes'] is None
        assert result['memory_limit_bytes'] is None

    def test_hybrid_prefers_the_attached_v1_controller(self):
        cpu = self.directory / "cpu"
        unified = self.directory / "unified"
        proc = self.directory / "cgroup"
        mounts = self.directory / "mountinfo"
        put(proc, "0::/job\n2:cpu,cpuacct:/job\n")
        put(mounts, f"1 0 0:1 / {unified} rw - cgroup2 cgroup rw\n"
                    f"2 0 0:2 / {cpu} rw - cgroup cgroup rw,cpu,cpuacct\n")
        put(cpu / "job" / "cpu.cfs_quota_us", "50000")
        put(cpu / "job" / "cpu.cfs_period_us", "100000")
        put(unified / "job" / "memory.max", "1024")
        result = read_cgroup(proc, mounts)
        self.assertEqual(result["cpu_quota_cores"], .5)
        self.assertEqual(result["memory_limit_bytes"], 1024)

    def test_cpu_usage_v2_and_unavailable(self):
        base = self.directory
        mount = base / "unified"
        proc, mounts = base / "cgroup", base / "mountinfo"
        put(proc, "0::/job\n")
        put(mounts, f"1 0 0:1 / {mount} rw - cgroup2 cgroup rw\n")
        stat = mount / "job" / "cpu.stat"
        put(stat, "usage_usec 12345\nuser_usec 10000\n")
        result = read_cgroup(proc, mounts)
        self.assertEqual(result["cpu_usage_ns"], 12345000)
        self.assertEqual(result["cpu_usage_path"], str(mount / "job"))
        self.assertEqual(result["cpu_usage_version"], 2)
        for contents in ("user_usec 10\n", "usage_usec -1\n", "usage_usec bad\n",
                         "usage_usec 1\nusage_usec 2\n"):
            put(stat, contents)
            self.assertIsNone(read_cgroup(proc, mounts)["cpu_usage_ns"])
        stat.unlink()
        self.assertIsNone(read_cgroup(proc, mounts)["cpu_usage_ns"])

    def test_cpu_usage_v1_separate_accounting_and_hybrid(self):
        base = self.directory
        cpu, accounting, unified = base / "cpu", base / "accounting", base / "unified"
        proc, mounts = base / "cgroup", base / "mountinfo"
        put(proc, "0::/job\n2:cpu:/cpu/job\n3:cpuacct:/acct/job\n")
        put(mounts, f"1 0 0:1 / {unified} rw - cgroup2 cgroup rw\n"
                    f"2 0 0:2 /cpu {cpu} rw - cgroup cgroup rw,cpu\n"
                    f"3 0 0:3 /acct {accounting} rw - cgroup cgroup rw,cpuacct\n")
        put(unified / "job" / "cpu.stat", "usage_usec 999\n")
        put(accounting / "job" / "cpuacct.usage", "123456789")
        result = read_cgroup(proc, mounts)
        self.assertEqual(result["cpu_usage_ns"], 123456789)
        self.assertEqual(result["cpu_usage_path"], str(accounting / "job"))
        self.assertEqual(result["cpu_usage_version"], 1)
        put(accounting / "job" / "cpuacct.usage", "-1")
        self.assertIsNone(read_cgroup(proc, mounts)["cpu_usage_ns"])
