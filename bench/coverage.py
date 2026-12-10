"""Derive conservative campaign coverage from predeclared fidelity evidence."""

import math


_OPTIONS = ("strict", "dpi", "pixel_delta", "max_displacement_pt", "max_pixel_fraction")


def _finite(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def _declaration(item):
    if not isinstance(item, dict):
        raise ValueError("Fidelity expectation must be an object")
    identifier, reference = item.get("id"), item.get("reference")
    fixtures, engines, options = item.get("fixtures"), item.get("engines"), item.get("options")
    if not isinstance(identifier, str) or not identifier or not isinstance(reference, str):
        raise ValueError("Fidelity expectation needs an id and reference")
    if (not isinstance(fixtures, dict) or not fixtures or
            any(not isinstance(k, str) or not k or not isinstance(v, str) or not v
                for k, v in fixtures.items()) or len(set(fixtures.values())) != len(fixtures)):
        raise ValueError("Fidelity fixtures must map unique names to unique paths")
    if (not isinstance(engines, list) or len(engines) < 2 or
            any(not isinstance(engine, str) or not engine for engine in engines) or
            len(set(engines)) != len(engines) or reference not in engines):
        raise ValueError("Fidelity engines must include the reference without duplicates")
    if not isinstance(options, dict) or any(key not in options for key in _OPTIONS):
        raise ValueError("Fidelity options are incomplete")
    if (options["strict"] is not True or type(options["dpi"]) is not int or options["dpi"] <= 0
            or type(options["pixel_delta"]) is not int or not 0 <= options["pixel_delta"] <= 255
            or not _finite(options["max_displacement_pt"]) or options["max_displacement_pt"] < 0
            or not _finite(options["max_pixel_fraction"]) or not 0 <= options["max_pixel_fraction"] <= 1):
        raise ValueError("Fidelity options must specify strict raster validation")
    minimum = item.get("min_word_coverage")
    if not _finite(minimum) or not 0 < minimum <= 1:
        raise ValueError("Fidelity minimum word coverage must be in (0, 1]")
    return identifier, reference, fixtures, engines, options, minimum


def _report_status(plan, item, report):
    _, reference, fixtures, engines, options, minimum = _declaration(item)
    unknown = {(path, engine): None for path in fixtures.values() for engine in engines}
    if not isinstance(report, dict) or report.get("reference") != reference or report.get("fixtures") != fixtures:
        return unknown
    observed_options = report.get("options")
    expected_options = {**{key: options[key] for key in _OPTIONS}, "min_word_coverage": minimum}
    if not isinstance(observed_options, dict) or any(
        observed_options.get(key) != value
        or isinstance(observed_options.get(key), bool) != isinstance(value, bool)
        or (key in ("dpi", "pixel_delta") and type(observed_options.get(key)) is not int)
        for key, value in expected_options.items()
    ):
        return unknown
    expected_pins, pins = plan.get("fingerprints"), report.get("fingerprints")
    if not isinstance(expected_pins, dict) or not isinstance(pins, dict):
        return unknown
    corpus, actual_corpus = expected_pins.get("corpus_files_sha256"), pins.get("corpus_files_sha256")
    expected_engines, actual_engines = expected_pins.get("engines"), pins.get("engines")
    if (not isinstance(corpus, dict) or not corpus or corpus != actual_corpus
            or any(path not in corpus for path in fixtures.values())
            or not isinstance(expected_engines, dict) or not isinstance(actual_engines, dict)
            or any(engine not in expected_engines or engine not in actual_engines or
                   expected_engines[engine] != actual_engines[engine] for engine in engines)):
        return unknown
    for key, names in (("font_inventory", ("fontconfig", "bundled")),
                       ("evidence_tools", ("pdftotext", "pdftoppm"))):
        if key not in expected_pins:
            continue
        expected = expected_pins[key]
        if (not isinstance(expected, dict) or expected != pins.get(key)
                or any(not isinstance(expected.get(name), dict)
                       or expected[name].get("status") != "available" for name in names)):
            return unknown
    rows = report.get("results")
    if not isinstance(rows, list):
        return unknown
    indexed = {}
    for row in rows:
        if not isinstance(row, dict):
            return unknown
        key = (row.get("fixture"), row.get("engine"))
        if any(not isinstance(value, str) for value in key):
            return unknown
        if key in indexed:
            return unknown
        indexed[key] = row
    result = {}
    for name, path in fixtures.items():
        ref = indexed.get((name, reference))
        for engine in engines:
            row = indexed.get((name, engine))
            status = _row_status(row)
            if engine != reference and status is True:
                ref_status = _row_status(ref)
                status = ref_status if ref_status is not True else _differential_status(row.get("differential"), options, minimum)
            result[(path, engine)] = status
    return result


def _row_status(row):
    if not isinstance(row, dict) or not isinstance(row.get("errors"), list):
        return None
    if row["errors"]:
        return False
    if (not isinstance(row.get("pages"), int) or isinstance(row["pages"], bool) or row["pages"] < 1
            or not isinstance(row.get("bytes"), int) or isinstance(row["bytes"], bool) or row["bytes"] < 1):
        return None
    return True


def _differential_status(diff, options, minimum):
    if not isinstance(diff, dict):
        return None
    flags = [diff.get(key) for key in ("same_page_count", "same_page_size_within_1pt", "same_text_by_page")]
    if any(flag is False for flag in flags):
        return False
    if any(flag is not True for flag in flags):
        return None
    ratio = diff.get("matched_word_positions_ratio")
    displacement = diff.get("word_position_displacement_p95_pt")
    raster = diff.get("visual_changed_fraction_max")
    # Missing word metrics are unknown, including blank documents: an empty
    # extraction alone does not prove that no visible text was expected.
    if not all(_finite(value) for value in (ratio, displacement, raster)):
        return None
    if not (0 <= ratio <= 1 and displacement >= 0 and 0 <= raster <= 1):
        return None
    return (ratio >= minimum and displacement <= options["max_displacement_pt"]
            and raster <= options["max_pixel_fraction"])


def derive_coverage(plan, reports, *, comparison=None):
    """Derive case/engine flags; missing or mismatched evidence stays unknown.

    Expectations are embedded in the frozen plan. Reports are supplied by ID;
    identity comparisons cannot prove when evidence was produced or approved.
    """
    if not isinstance(plan, dict) or not isinstance(reports, dict):
        raise ValueError("Plan and reports must be objects")
    expectations = plan.get("fidelity_expectations")
    cases, batches = plan.get("cases"), plan.get("batches")
    if not isinstance(expectations, list) or not expectations or not isinstance(cases, dict) or not isinstance(batches, list):
        raise ValueError("Plan must declare fidelity expectations, cases and batches")
    declared = {}
    for item in expectations:
        identifier, *_ = _declaration(item)
        if identifier in declared:
            raise ValueError("Duplicate fidelity expectation id")
        declared[identifier] = item
    if set(reports) - set(declared):
        raise ValueError("Unexpected fidelity report id")
    evidence = {}
    for identifier, item in declared.items():
        if comparison is not None:
            candidate, reference = comparison
            if item["reference"] != reference or candidate not in item["engines"]:
                continue
        for key, status in _report_status(plan, item, reports.get(identifier)).items():
            evidence.setdefault(key, []).append(status)
    coverage = {}
    for batch in batches:
        if (not isinstance(batch, dict) or not isinstance(batch.get("case"), str)
                or batch["case"] not in cases or not isinstance(batch.get("engine"), str)):
            raise ValueError("Invalid planned batch")
        case, engine = batch["case"], batch["engine"]
        paths = cases[case]
        if not isinstance(paths, list) or not paths or any(not isinstance(path, str) for path in paths):
            raise ValueError("Invalid planned case paths")
        statuses = [status for path in paths for status in evidence.get((path, engine), [None])]
        coverage.setdefault(case, {})[engine] = (False if False in statuses else
                                                  True if all(status is True for status in statuses) else None)
    return coverage
