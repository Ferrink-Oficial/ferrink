"""Run pinned veraPDF profiles independently and retain the original evidence."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import xml.etree.ElementTree as ET

PROFILES = {"3b": "PDF/A-3b", "ua1": "PDF/UA-1"}


def parse_report(xml, flavour, exit_code):
    root = ET.fromstring(xml)
    core = root.find("./buildInformation/releaseDetails[@id='core']")
    if core is None or core.get("version") != "1.30.4":
        raise ValueError("expected veraPDF 1.30.4")
    report, = root.findall("./jobs/job/validationReport")
    summary = root.find("./batchSummary")
    if summary is None or summary.get("totalJobs") != "1" or any(
        summary.get(key) != "0" for key in ("failedToParse", "encrypted", "outOfMemory", "veraExceptions")
    ):
        raise ValueError("incomplete batch")
    if report.get("jobEndStatus") != "normal" or report.get("profileName") != PROFILES[flavour] + " validation profile":
        raise ValueError("unexpected profile or abnormal termination")
    details, = report.findall("details")
    failed = int(details.attrib["failedRules"])
    rules = [dict(rule.attrib) for rule in details.findall("rule[@status='failed']")]
    if (failed != len(rules) or int(details.attrib["passedChecks"]) <= 0
            or exit_code != int(bool(failed))
            or report.get("isCompliant") != str(not failed).lower()):
        raise ValueError("inconsistent validation result")
    return {"status": "failed" if failed else "passed", "counts": details.attrib, "failures": rules}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pdf", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--profile", choices=PROFILES, action="append")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    results = {}
    for flavour in args.profile or PROFILES:
        command = ["verapdf", "-f", flavour, "--format", "xml", str(args.pdf.resolve())]
        record = results[flavour] = {"command": command}
        try:
            run = subprocess.run(command, capture_output=True, timeout=120, check=False)
            (args.output / f"{flavour}.xml").write_bytes(run.stdout)
            (args.output / f"{flavour}.log").write_bytes(run.stderr)
            record.update(parse_report(run.stdout, flavour, run.returncode))
        except (OSError, subprocess.TimeoutExpired, ET.ParseError, KeyError, ValueError) as error:
            record.update(status="error", reason=str(error))
    evidence = {"sha256": hashlib.sha256(args.pdf.read_bytes()).hexdigest(),
                "profiles": results, "human_review": "not_executed"}
    (args.output / "report.json").write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf8")
    return int(any(row["status"] != "passed" for row in results.values()))


if __name__ == "__main__":
    raise SystemExit(main())
