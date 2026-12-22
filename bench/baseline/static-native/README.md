# Intermediate static native baseline (M5, `#38`)

This directory records the reproducible intermediate static native baseline for **M5 — Performance and scale** (`#38`). It **does NOT close `#39` or `#5`**.

- **Environment:** shared devbox VM (non-dedicated), Linux, `rustc 1.91.1 (ed61e7d7e 2025-11-07)`, WeasyPrint `70.0`, Chromium `158.0.8127.36` (`/usr/bin/google-chrome`), `pypdf 7.3.1`, `pypdfium2 5.15.2`, `qpdf 11.9.0`. (`plan.fingerprints.environment` captures host details; `candidate.argv` points to local `runs/m5-static/corpus/real` and `target/release/pdf-worker`.)
- **Population:** 17 static fixtures (`invoice`, `table-240`, `table-1200`, `contract`, `page-breaks`, `table-spans`, `columns`, `svg`, `images`, `typography`, `labels`, `real-business-letter`, `real-technical-report`, `real-product-brochure`, `real-inventory-labels`, `real-multipage-invoice`, `real-enterprise-statement`).
- **Excluded cases:** `scripted-summary` (requires M8 JavaScript DOM runtime, `#36`) and `modern-layout` (requires M8 CSS Flexbox/Grid, `#35`).
- **Method:** frozen plan (`plan.json`), 6-component illustrative cost policy (`cost-policy.json`), 1 worker, 1 warmup, 2 jobs per batch, 2 paired randomized repetitions, 100% post-batch audit (`102/102` batches, `204/204` jobs, `0` render/audit/batch failures). In this warm closed-loop run, `idle`, `queue`, and `other` usage quantities are `0.0`.
- **Compute vs storage cost inversion (critical limitation):**
  - Under `summary.md` compute-only rates (`cpu`/`memory`), native `candidate` shows lower modeled cost, lower p95 latency, lower CPU ms/PDF, and lower per-case peak PSS across repetitions (`28.5–59.3 MiB` vs WeasyPrint `50.2–132.4 MiB` vs Chromium `435.4–559.7 MiB`) on **16/17** cases. On `typography`, WeasyPrint `70.0` was faster (`12.77` vs `6.68` Valid PDFs/s; p95 `78.2` vs `159.1 ms`), while `candidate` used lower PSS (`30.3` vs `52.5 MiB`).
  - Under `ledger.json`'s 6-component `cost-policy.json` (which includes illustrative `storage` at `$1e-8/byte`), **`candidate` is more expensive than WeasyPrint on `17/17` cases (`0/17` cheaper; up to `85.4×` on `svg` and `69.4×` on `invoice`)**. Root cause: without `--deterministic` font subsetting enabled, `pdf-worker --native` embeds full TrueType fonts (`747,270–1,307,946 B` total PDF size vs WeasyPrint `7,518–567,871 B` and Chromium `15,004–575,876 B`). For `invoice`, `candidate` `font_stream_bytes` is `741,846 B` of `747,855 B` (`99.2%`), compared with `5,944 B` (WeasyPrint) and `14,575 B` (Chromium). Enabling font subsetting by default or calibrating real cloud storage rates is a clear prerequisite before M5 target approval.
- **Separate fidelity audit (`fidelity-audit.json`):** every `candidate` PDF was checked independently for textual extraction (`pypdf` strict + `pypdfium2`), structural validity (`ferrink validate --iso32000 --json` + `qpdf --check`), and visual/positional difference vs WeasyPrint `70.0` at 72 DPI (`17/17` structurally valid; `chromium` was not audited by `pypdf`/`qpdf`/visual diff here). **Hash parity never implies fidelity.**
  - **Text/page parity:** `4/17` cases have `same_text_by_page: false` (`contract`, `columns`, `real-product-brochure`, `real-inventory-labels`).
  - **Word-position match:** `real-inventory-labels` (`0.8244`, `disp_p95: 156.84pt`) and `contract` (`0.8666`, `disp_p95: 338.40pt`), while `invoice`, `table-240`, and `table-1200` achieved `1.0000` (`disp_p95 <= 0.018pt`).
  - **Displacement & pixel exceedances:** `11/17` cases exceed `1.0pt` p95 displacement (`contract` `338.4pt`, `real-inventory-labels` `156.84pt`, `real-product-brochure` `14.17pt`, `columns` `10.0pt`, `svg` `9.87pt`, `images` `6.58pt`, `real-technical-report` `5.67pt`, `real-business-letter` `3.64pt`, `table-spans` `2.63pt`, `real-enterprise-statement` `2.14pt`, `real-multipage-invoice` `1.19pt`). `11/17` cases exceed `verify_options.max_pixel_fraction: 0.02` (up to `0.2641` on `contract`, `0.1121` on `columns`, `0.1040` on `real-multipage-invoice`, `0.0891` on `real-enterprise-statement`).
  - **Contract vs diagnostic verify options:** `fidelity-contract.json` declares `strict: true`, `max_pixel_fraction: 0.26`, `min_word_coverage: 0.99`, while the diagnostic `bench verify` run used default non-strict options (`strict: false`, `max_pixel_fraction: 0.02`, `min_word_coverage: 1.0`). Even `0.26` is exceeded by `contract` (`0.2641`). Consequently, `ledger.json` keeps all `51` (`17 × 3`) coverage entries `null`, and `comparison/comparison.json` marks all `34` paired comparisons `inconclusive` (`coverage is unknown`, fail-closed as designed).
- **Readiness scope (`readiness/readiness.json`):** generated from the 1-scenario manifest (`readiness-manifest.json`, `static-invoice` only) to demonstrate pending workload dimensions (`open`/`ramp`/`burst`/`saturation`/`sustained`, `javascript`, dedicated runner). Because it evaluates only `invoice`, it marks `images` and `real` as missing even though the archived 17-case run contains them.
- **Remaining blockers for `#39` and `#5`:** dedicated controlled Linux runner (isolated cgroup, fixed CPU/memory quotas, open/closed/ramp/burst/saturation/sustained/cold workloads), M8 JavaScript runtime (`#36`), default/comparable PDF font subsetting, full-population strict fidelity coverage, and quantitative gate meeting `cost_ratio_interval[1] <= 0.8` and `p95_ratio_interval[1] <= 1.0` (see [../m5-dedicated-gate-template.json](../m5-dedicated-gate-template.json)).

## Files

| File | Purpose |
|---|---|
| `plan.json` | Frozen execution plan and input/tool fingerprints |
| `cost-policy.json` | Illustrative 6-component USD cost model |
| `fidelity-contract.json` | Strict fidelity contract declaration |
| `results.json`, `results.csv`, `summary.md` | Raw and summarized 102-batch measurements |
| `fidelity-audit.json` | Separate textual, structural, and visual audit (17/17 `candidate` cases) |
| `ledger.json` | Evidence-bound ledger derived via `bench ledger --usage --fidelity-report` |
| `comparison/comparison.json` | Seeded paired bootstrap comparison (`seed=31`, `10,000` resamples, `95%` CI) |
| `readiness-manifest.json`, `readiness/readiness.json` | Single-scenario (`static-invoice`) readiness inventory demonstration |
| `../static-native-index.json` | External SHA-256 archive index (`bench archive --verify`) |
