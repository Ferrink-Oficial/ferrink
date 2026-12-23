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

## Baseline nativo estático intermediário (M5, `#38`)

Um baseline diagnóstico intermediário comparando o `candidate` nativo, WeasyPrint `70.0` e Chromium `158.0.8127.36` em 17 fixtures estáticas (`102/102` lotes auditados, `0` falhas) está arquivado em [static-native/README.md](../../bench/baseline/static-native/README.md) com índice SHA-256 verificado ([static-native-index.json](../../bench/baseline/static-native-index.json)), auditoria separada textual/estrutural/visual ([fidelity-audit.json](../../bench/baseline/static-native/fidelity-audit.json)) e o template do gate dedicado pendente ([dedicated-gate-template.json](../../bench/baseline/dedicated-gate-template.json)). Antes de executar o gate em um host Linux dedicado, execute `python3 -m bench.preflight` para verificar isolamento de cgroup, afinidade de CPU, governor, carga do host e disponibilidade de ferramentas (o utilitário nunca aprova o gate). Esta amostra em VM compartilhada é apenas diagnóstica: embora o `candidate` tenha superado ambas as referências em vazão/p95/PSS apenas de computação em 16/17 casos (`typography` foi mais rápido no WeasyPrint: `12,77` vs `6,68` PDFs válidos/s), **sob a `cost-policy.json` de 6 componentes em `ledger.json` (`storage` ilustrativo a `$1e-8/byte`, `idle`/`queue`/`other` = `0,0`), o `candidate` foi mais caro em 17/17 casos** (PDFs de `747 KiB–1,31 MiB` com fontes completas vs WeasyPrint `7,5–568 KiB`; `741.846 B` de `font_stream_bytes` em `invoice` sem subsetting `--deterministic`). Além disso, `4/17` casos tiveram `same_text_by_page: false` e `11/17` excederam `1,0pt` de deslocamento p95 / `0,02` de diferença de pixels; a comparação pareada permanece `inconclusive` (verificação diagnóstica sem `--strict`) e **#39 e #5 permanecem abertas** aguardando runner dedicado e runtime JavaScript de M8 (`#36`).


A política de custos futura usa preços públicos como referência parcial e premissas ilustrativas. CPU consumida não é capacidade alocada faturada. Retenção de um mês e ausência de contagem dupla devem ser verificadas antes do gate. Startup, ociosidade e fila não foram calibrados empiricamente. Veja as fontes e limites em [bench/baseline/README.md](../../bench/baseline/README.md).
