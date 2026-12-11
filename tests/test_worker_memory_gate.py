import unittest

from tools.validation.worker_memory import MAX_GROWTH_KIB, MAX_PEAK_KIB, MEASURED, evaluate


class WorkerMemoryGateTest(unittest.TestCase):
    def test_boundaries_and_missing_evidence(self):
        stable = [1000] * MEASURED
        self.assertTrue(evaluate(stable, MAX_PEAK_KIB))
        self.assertFalse(evaluate(stable, MAX_PEAK_KIB + 1))
        self.assertFalse(evaluate(stable[:-1], MAX_PEAK_KIB))
        self.assertFalse(evaluate(stable, None))
        stable[-1] += MAX_GROWTH_KIB
        self.assertTrue(evaluate(stable, MAX_PEAK_KIB))
        stable[-1] += 1
        self.assertFalse(evaluate(stable, MAX_PEAK_KIB))

    def test_retained_growth_is_detected(self):
        leak = [1000] * (MEASURED // 3) + [2000] * (MEASURED // 3)
        leak += [1000 + MAX_GROWTH_KIB + 1] * (MEASURED // 3)
        self.assertFalse(evaluate(leak, MAX_PEAK_KIB))


if __name__ == '__main__':
    unittest.main()
