# Initial baseline

**English** · [Português (Brasil)](../../docs/pt-BR/baseline.md) · [Español](../../docs/es/baseline.md)

AMD EPYC 9V74, Linux, two logical core affinity and two-CPU quota, 8 GiB limit. WeasyPrint 70.0, Playwright 1.62.0 and Chromium 156.0.8078.79. Each Chromium worker keeps its own browser.

```bash
python -m bench corpus
python -m bench run --cpus 2 --workers 1 2 --mixed --jobs 5 --repeat 1
python -m bench run --cpus 2 --workers 1 2 --mixed-only \
  --tag quick --jobs 12 --seconds 5 --repeat 2
python -m bench verify
python -m bench profile --case table-240 --jobs 3
```

The exploratory matrix has 48 cells. It uses one repetition and small batches per document. It is suited to identifying large differences, such as WeasyPrint's advantage on the short invoice and Chromium's on the long table. Repeat tests with larger batches to compare small changes or latency tails. The short sustained load uses two batches of at least five seconds per cell, with invoice, 240-row table, contract and SVG.

| Document, one worker | WeasyPrint PDF/s | Chromium PDF/s | WeasyPrint peak PSS | Chromium peak PSS |
|---|---:|---:|---:|---:|
| Invoice, 1 page | 31.35 | 9.75 | 56.9 MiB | 466.2 MiB |
| 240-row table, 8 pages | 2.56 | 7.15 | 71.3 MiB | 586.8 MiB |
| 1,200-row table, 61 pages | 0.34 | 2.44 | 136.6 MiB | 754.5 MiB |

The corpus is synthetic. The concurrency result describes this process topology and environment. Compare scale against production templates and use WeasyPrint PDFs as the layout reference.

With two workers, the short mixed load reached **11.43 PDFs/s on WeasyPrint** and **11.58 PDFs/s on Chromium**. Sampled peak was 136.1 MiB and 1,016.4 MiB, respectively. On the full mixed load, which includes the 1,200-row table, throughput with two workers was 4.10 and 8.81 PDFs/s, respectively.

| Report | Data |
|---|---|
| Per-document matrix and full mixed load | [CSV](matrix.csv) · [JSON](matrix.json) |
| Sustained load with the `quick` group | [CSV](sustained.csv) · [JSON](sustained.json) |
| Semantic fidelity and engine comparison | [JSON](fidelity.json) |

## Intermediate static native baseline (M5, `#38`)

An intermediate diagnostic baseline comparing native `candidate`, WeasyPrint `70.0`, and Chromium `158.0.8127.36` across 17 static fixtures (`102/102` audited batches, `0` failures) is archived in [static-native/README.md](static-native/README.md) with a verified SHA-256 index ([static-native-index.json](static-native-index.json)), separate textual/structural/visual audit ([fidelity-audit.json](static-native/fidelity-audit.json)), and the pending dedicated-runner gate template ([dedicated-gate-template.json](dedicated-gate-template.json)). Before executing the gate on a dedicated Linux host, run `python3 -m bench.preflight` to verify cgroup isolation, CPU affinity, governor, host load, and tool availability (it never approves the gate). This shared-VM sample is diagnostic only: while `candidate` beat both references on compute-only throughput/p95/PSS on 16/17 cases (`typography` was faster on WeasyPrint: `12.77` vs `6.68` Valid PDFs/s), **under `ledger.json`'s 6-component `cost-policy.json` (illustrative `storage` at `$1e-8/byte`, `idle`/`queue`/`other` = `0.0`), `candidate` was more expensive on 17/17 cases** (`747 KiB–1.31 MiB` full-font PDFs vs WeasyPrint `7.5–568 KiB`; `741,846 B` `font_stream_bytes` on `invoice` without `--deterministic` subsetting). Additionally, `4/17` cases had `same_text_by_page: false` and `11/17` exceeded `1.0pt` p95 displacement / `0.02` pixel diff; paired comparison remains `inconclusive` (non-strict diagnostic verify), and **#39 and #5 remain open** pending a dedicated runner and M8 JavaScript runtime (`#36`).

## Illustrative reference cost policy

The archived [static-native/cost-policy.json](static-native/cost-policy.json) is retained unmodified to preserve the SHA-256 integrity of [static-native-index.json](static-native-index.json). Its illustrative storage rate (`$1e-8/byte`) corresponds to `$10.00/GB`, which overweights raw PDF bytes by ~`435×` relative to the selected one-month S3 example.

For future dedicated-runner M5 gating, [dedicated-gate-template.json](dedicated-gate-template.json) references [calibrated-cost-policy.json](calibrated-cost-policy.json), using illustrative rates based on published on-demand reference prices (USD, **must be frozen before the dedicated run** and are not an invoice guarantee):

| Component | Rate | Unit | Basis / assumption |
|---|---:|---|---|
| `processing` | `0.0000112444` | `cpu-second` | Approximation of the AWS Fargate Linux/x86 US East (N. Virginia) example rate for allocated vCPU-seconds (`$0.04048 / 3600`); measured CPU consumption is not allocated capacity |
| `storage` | `0.000000000023` | `byte` | Object storage with 1-month retention (`$0.023 / 1,000,000,000` per byte-month, AWS S3 Standard `us-east-1` reference) |
| `startup` | `0.000001` | `job` | Illustrative, unmeasured per-job allowance |
| `idle` | `0.000003` | `second` | Illustrative, unmeasured allowance |
| `queue` | `0.000003` | `second` | Illustrative, unmeasured allowance |
| `other` | `0.0` | `job` | No additional surcharge in reference model |

These rates remain subject to final pinning on the dedicated runner environment before closing `#39` and `#5`.


Reference sources checked 2026-12-22 are [AWS Fargate pricing](https://aws.amazon.com/fargate/pricing/) and [AWS S3 pricing](https://aws.amazon.com/s3/pricing/). The Fargate example is Linux/x86 in US East (N. Virginia), and lists $0.000011244 per allocated vCPU-second. The policy uses $0.0000112444, a rounded hourly conversion, so it is an approximation. The [AWS S3 example](https://docs.aws.amazon.com/pdfs/solutions/latest/live-streaming-on-aws-with-amazon-s3/live-streaming-on-aws-with-amazon-s3.pdf) states $0.023 per decimal GB-month for the first 50 TB. This model assumes one month of retention for each byte, no overwrite or deletion and no requests or transfer charges. Actual prices, region, tiers, architecture and retention must be checked and frozen before a dedicated run.

The collector reports cgroup CPU consumption in seconds and successful PDF sizes in bytes. Usage records for the ledger are supplied explicitly and are not automatically derived or validated against those observations. CPU-seconds consumed and PDF bytes have compatible dimensions with the policy, but multiplying consumed CPU by an allocated-capacity price is a proxy, not Fargate billing. Fargate also bills allocated memory and may bill storage. Startup, idle and queue allowances are arbitrary and not empirically calibrated. Define nonoverlapping accounting boundaries before populating the ledger. In particular, avoid charging the same allocated startup or idle interval both as processing and as an allowance. Queue residence is not automatically allocated compute time. Do not add object storage again through another component. The policy is an illustrative scenario, not evidence of measured savings, production expense or M5 completion.
