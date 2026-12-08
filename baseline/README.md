# Initial baseline

**English** · [Português (Brasil)](../docs/pt-BR/baseline.md) · [Español](../docs/es/baseline.md)

AMD EPYC 9V74, Linux, two logical core affinity and two-CPU quota, 8 GiB limit. WeasyPrint 70.0, Playwright 1.62.0 and Chromium 156.0.8078.79. Each Chromium worker keeps its own browser.

```bash
python -m pdfbench corpus
python -m pdfbench run --cpus 2 --workers 1 2 --mixed --jobs 5 --repeat 1
python -m pdfbench run --cpus 2 --workers 1 2 --mixed-only \
  --tag quick --jobs 12 --seconds 5 --repeat 2
python -m pdfbench verify
python -m pdfbench profile --case table-240 --jobs 3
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
