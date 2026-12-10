# Baseline inicial

[English](../../bench/baseline/README.md) · **Português (Brasil)** · [Español](../es/baseline.md)

AMD EPYC 9V74, Linux, afinidade de dois núcleos lógicos e quota de duas CPUs, limite de 8 GiB. WeasyPrint 70.0, Playwright 1.62.0 e Chromium 156.0.8078.79. Cada worker do Chromium mantém seu próprio navegador.

```bash
python -m bench corpus
python -m bench run --cpus 2 --workers 1 2 --mixed --jobs 5 --repeat 1
python -m bench run --cpus 2 --workers 1 2 --mixed-only \
  --tag quick --jobs 12 --seconds 5 --repeat 2
python -m bench verify
python -m bench profile --case table-240 --jobs 3
```

A matriz exploratória tem 48 células. Ela usa uma repetição e lotes pequenos por documento. É adequada para identificar diferenças grandes, como a vantagem do WeasyPrint na fatura curta e do Chromium na tabela longa. Repita os testes com lotes maiores para comparar mudanças pequenas ou caudas de latência. A carga curta sustentada usa dois lotes de pelo menos cinco segundos por célula, com fatura, tabela de 240 linhas, contrato e SVG.

| Documento, um worker | WeasyPrint PDF/s | Chromium PDF/s | WeasyPrint pico PSS | Chromium pico PSS |
|---|---:|---:|---:|---:|
| Fatura, 1 página | 31,35 | 9,75 | 56,9 MiB | 466,2 MiB |
| Tabela de 240 linhas, 8 páginas | 2,56 | 7,15 | 71,3 MiB | 586,8 MiB |
| Tabela de 1.200 linhas, 61 páginas | 0,34 | 2,44 | 136,6 MiB | 754,5 MiB |

O corpus é sintético. O resultado de concorrência descreve essa topologia de processos e esse ambiente. Compare o porte com os templates de produção e use os PDFs do WeasyPrint como referência de layout.

Com dois workers, a carga mista curta ficou em **11,43 PDFs/s no WeasyPrint** e **11,58 PDFs/s no Chromium**. O pico amostrado foi de 136,1 MiB e 1.016,4 MiB, respectivamente. Na carga mista completa, que inclui a tabela de 1.200 linhas, a vazão com dois workers foi de 4,10 e 8,81 PDFs/s, respectivamente.

| Relatório | Dados |
|---|---|
| Matriz por documento e carga mista completa | [CSV](../../bench/baseline/matrix.csv) · [JSON](../../bench/baseline/matrix.json) |
| Carga sustentada com o grupo `quick` | [CSV](../../bench/baseline/sustained.csv) · [JSON](../../bench/baseline/sustained.json) |
| Fidelidade semântica e comparação entre motores | [JSON](../../bench/baseline/fidelity.json) |
