import unittest

from pdfbench.performance import cgroup_cpu_seconds


class CpuAccountingTests(unittest.TestCase):
    def test_delta_requires_monotone_counter_and_same_scope(self):
        start = {"cpu_usage_path": "/bench", "cpu_usage_version": 2, "cpu_usage_ns": 500_000_000}
        end = {**start, "cpu_usage_ns": 2_000_000_000}
        self.assertEqual(cgroup_cpu_seconds(start, end), 1.5)
        self.assertIsNone(cgroup_cpu_seconds(start, {**end, "cpu_usage_path": "/other"}))
        self.assertIsNone(cgroup_cpu_seconds(start, {**end, "cpu_usage_version": 1}))
        self.assertIsNone(cgroup_cpu_seconds(start, {**end, "cpu_usage_ns": None}))
        self.assertIsNone(cgroup_cpu_seconds(end, start))
