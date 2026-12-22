# M4 evaluations, benchmarks, and cross-review (`#34`, `#33`, `#4`)

**English** · [Português (Brasil)](../m4-evidence.md) · [Español](../es/m4-evidence.md)

This report consolidates the reproducible evaluations, host diagnostic benchmarks, bidi reconciliation, and independent adversarial cross-review required to close **M4 — Real-document capabilities** (`#4`), including `#34` (merged in PR `#45`) and `#33`. Machine-readable evidence is recorded in [tests/evidence/m4-evals-and-benchmarks.json](../../tests/evidence/m4-evals-and-benchmarks.json) and [tests/evidence/m4-invoice-profile-evidence.json](../../tests/evidence/m4-invoice-profile-evidence.json).

## Bidi roadmap reconciliation

- **Delivered in M4 (PR `#31`):** UAX #9 visual run reordering (`unicode-bidi`), `harfrust` RTL shaping (Arabic contextual joining/ligatures), HTML `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl`, default right alignment for RTL paragraphs, and logical `text-align: start|end`, allowing the unmodified corpus `typography` fixture (including `"مرحبا بالعالم"`) to pass `tests/real_document_validation.py` against WeasyPrint 70.0 (`0.001322` visual diff).
- **Remaining in M8 (`#35`):** CSS `unicode-bidi` overrides, logical box properties (`margin-inline`, `padding-inline`, `border-inline`), Flexbox, Grid, custom properties, positioning, and JavaScript (`#36`).

## Evaluation results

| Suite | Result | Details |
|---|---|---|
| `tests/native_pdf_validation.py` | Pass | Verified natively with `pypdf` 7.3.1 and `pypdfium2` 5.15.2 |
| `tests/fidelity/invoice.py` | Pass | `matched_word_ratio: 1.0`, `word_displacement_p95_pt: 0.0017`, `full_page_visual_diff: 0.002449`, 4/4 negative mutations caught |
| `tests/fidelity/table.py` | Pass | `table-240` (8 pages, 12 negatives), `table-1200` (61 pages, 12 negatives), `page-breaks` (6 pages) |
| `tests/table_fidelity.py` | Pass | `table-240` max pixel `0.006133`, `table-1200` max pixel `0.003894`, `matched_word_ratio: 1.0`, header-color mutations caught |
| `tests/real_document_validation.py` | Pass | 9 corpus fixtures (incl. unmodified Arabic `typography`), 6 real templates (incl. `multipage-invoice`, `enterprise-statement`), 7 negative checks caught |
| `tests/iso32000_validation.py --require-qpdf` | Pass | 5 fixtures (`invoice`, `table-1200`, `svg`, `business-letter`, `multipage-invoice`), `qpdf` exit 0, Arlington 1.7/2.0 (`0983c7dd39f2c7ac82f43c1f492b62187a241384`) 0 errors, 5 structural + 4 Arlington negatives caught |
| `python3 -m bench wpt` | Known limitation | WeasyPrint 70.0: 6 pass / 2 `visual_diff`. Native candidate: 8/8 `error` (`normalization:resource_denied` because WPT HTML headers include external `<link rel="author|help|match">` metadata blocked by `DenyAllResolver`). |

## Applicable M4 native benchmarks (diagnostic only)

Two host diagnostic benchmarks were run on the shared devbox VM (base commit `e99e9bb86bea8e55f44a480ae4d84fbb1e30550c`, `rustc 1.91.1`, `WeasyPrint 70.0`):

1. **`tests/table_benchmark.py --repetitions 5`:** all 5 paired rounds across `invoice`, `table-240`, `table-1200`, and `table-2400` passed `semantic-pass`, with `native_cache_preserved_pdf_bytes: true`.
2. **`python3 -m bench run --workers 1 --jobs 5 --repeat 2 --audit`:** 28/28 audited batches succeeded with 0 audit failures across 7 representative M4 cases (`invoice`, `images`, `svg`, `typography`, `real-business-letter`, `real-technical-report`, `real-multipage-invoice`).
   - **Tradeoffs observed:** candidate used lower peak PSS (`~29–37 MiB` vs `~53–65 MiB`) and achieved higher throughput on `real-multipage-invoice`, `real-technical-report`, `real-business-letter`, `svg`, and `invoice`; WeasyPrint 70.0 was faster on `typography` (`13.01–13.66` vs `7.65–7.76` valid/s) and `images` repeat 2 (`7.34` vs `5.71` valid/s).
   - **Non-applicable benchmarks:** M5 dedicated-runner cost/p95 gates (`closes_m5_dedicated_gate: false`) and M8 JavaScript benchmarks (`scripted-summary`) do not apply to M4 and remain open under `#39` and `#5`. The remaining 8 static corpus/real templates are measured in the intermediate 17-case M5 static baseline (`#38`).

## Independent adversarial cross-review

An independent subagent audit reviewed M4 against `docs/en/roadmap/documents-performance-production-pdf.md` (lines 5–15), `docs/en/roadmap/validation.md`, and `#33`/`#4`. Initial verdict: `HOLD` (1 BLOCKER, 1 HIGH, 3 MEDIUM, 3 LOW). All actionable findings were resolved before opening the PR:

| Severity | Finding | Resolution |
|---|---|---|
| `BLOCKER` | `docs/*/m4-evidence.md` staged in Docusaurus but not yet written | Added trilingual `m4-evidence.md` (`en`, `pt-BR`, `es`) |
| `HIGH` | Stale RTL/bidi rejection sentence in `docs/pt-BR/README.md:54` | Updated sentence and added regression assertion in `test_real_document_evidence.py` |
| `MEDIUM` | Dropped `invoice_fidelity.negative_checks_caught` and `wpt_print_reftests.{source,revision}` keys | Fixed raw-key mapping in `m4-evals-and-benchmarks.json` and tightened assertions |
| `MEDIUM` | `text-align: start|end` contradiction between code/compatibility line 9 and README/roadmap/invoice profile | Reconciled across `diagnostics.rs`, `compatibility.md`, `README.md`, `roadmap`, `invoice-profile.md`, and `invoice_profile.json` |
| `MEDIUM` | Missing corpus-gen command, full tool versions, and raw-artifact hashes | Added `bench corpus` command, `pypdfium2`/`Pillow`/`psutil`/`playwright`/CPU count, and `raw_artifact_sha256` |
| `LOW` | Outdated `typography` dependency sentence in `docs/*/roadmap.md` | Updated in EN, pt-BR, and ES |
| `LOW` | Missing explicit benchmark tradeoff summary and `header_color_mutation_caught` | Recorded both in `m4-evals-and-benchmarks.json` |
| `LOW` | Loose evidence unit-test checks | Added `pinned_hashes`, non-empty negatives, and non-empty WPT source/revision checks |

## Limitations

- Shared-VM timings are diagnostic only and do not close the M5 quantitative gate.
- WPT print reftests fail on native `candidate` under `DenyAllResolver` due to external metadata `<link>` tags.
- `raw_artifact_sha256` hashes gitignored local reports under `runs/m4-evals/`; CI `Checks` retains `invoice`, `tables`, `table-fidelity`, `real-documents`, and `iso32000` artifacts on every PR and push to `main`.
