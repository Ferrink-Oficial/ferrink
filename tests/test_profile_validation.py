import unittest

from profile_validation import parse_report


REPORT = """<report>
<buildInformation><releaseDetails id="core" version="1.30.4"/></buildInformation>
<jobs><job><validationReport jobEndStatus="normal" profileName="PDF/UA-1 validation profile"
isCompliant="true"><details passedChecks="1" failedRules="0"/></validationReport></job></jobs>
<batchSummary totalJobs="1" failedToParse="0" encrypted="0" outOfMemory="0" veraExceptions="0"/>
</report>"""


class ProfileTests(unittest.TestCase):
    def test_pass(self):
        self.assertEqual(parse_report(REPORT, "ua1", 0)["status"], "passed")

    def test_failure(self):
        xml = REPORT.replace("true", "false").replace(
            'failedRules="0"/>', 'failedRules="1"><rule status="failed" clause="7.1"/></details>')
        self.assertEqual(parse_report(xml, "ua1", 1)["failures"][0]["clause"], "7.1")

    def test_reject_incomplete_or_inconsistent_results(self):
        for key, value in [("normal", "aborted"), ("true", "false"), ("1.30.4", "1.29"),
                           ('passedChecks="1"', 'passedChecks="0"'), ('totalJobs="1"', 'totalJobs="2"')]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                parse_report(REPORT.replace(key, value), "ua1", 0)
        with self.assertRaises(ValueError):
            parse_report(REPORT, "3b", 0)
        with self.assertRaises(ValueError):
            parse_report(REPORT, "ua1", 1)
