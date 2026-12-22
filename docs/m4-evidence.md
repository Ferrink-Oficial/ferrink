# Avaliações, benchmarks e revisão cruzada de M4 (`#34`, `#33`, `#4`)

[English](en/m4-evidence.md) · **Português (Brasil)** · [Español](es/m4-evidence.md)

Este relatório consolida as avaliações reproduzíveis, benchmarks diagnósticos locais, reconciliação de bidi e revisão adversarial independente necessários para concluir o **M4 — Recursos de documentos reais** (`#4`), incluindo `#34` (mesclado no PR `#45`) e `#33`. As evidências legíveis por máquina estão registradas em [tests/evidence/m4-evals-and-benchmarks.json](../tests/evidence/m4-evals-and-benchmarks.json) e [tests/evidence/m4-invoice-profile-evidence.json](../tests/evidence/m4-invoice-profile-evidence.json).

## Reconciliação de bidi no roadmap

- **Entregue no M4 (PR `#31`):** reordenação visual UAX #9 (`unicode-bidi`), shaping RTL via `harfrust` (ligações contextuais/ligaduras árabes), HTML `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl`, alinhamento à direita padrão para parágrafos RTL e `text-align: start|end` lógico, permitindo que a fixture `typography` do corpus sem modificações (incluindo `"مرحبا بالعالم"`) passe em `tests/real_document_validation.py` contra o WeasyPrint 70.0 (diferença visual `0.001322`).
- **Remanescente no M8 (`#35`):** sobrescritas CSS `unicode-bidi`, propriedades lógicas de caixa (`margin-inline`, `padding-inline`, `border-inline`), Flexbox, Grid, custom properties, posicionamento e JavaScript (`#36`).

## Resultados das avaliações

| Suíte | Resultado | Detalhes |
|---|---|---|
| `tests/native_pdf_validation.py` | Aprovado | Verificado nativamente com `pypdf` 7.3.1 e `pypdfium2` 5.15.2 |
| `tests/fidelity/invoice.py` | Aprovado | `matched_word_ratio: 1.0`, `word_displacement_p95_pt: 0.0017`, `full_page_visual_diff: 0.002449`, 4/4 mutações negativas capturadas |
| `tests/fidelity/table.py` | Aprovado | `table-240` (8 páginas, 12 negativas), `table-1200` (61 páginas, 12 negativas), `page-breaks` (6 páginas) |
| `tests/table_fidelity.py` | Aprovado | `table-240` pixel máx `0.006133`, `table-1200` pixel máx `0.003894`, `matched_word_ratio: 1.0`, mutações de cor de cabeçalho capturadas |
| `tests/real_document_validation.py` | Aprovado | 9 fixtures do corpus (incl. `typography` árabe sem modificações), 6 templates reais (incl. `multipage-invoice`, `enterprise-statement`), 7 verificações negativas capturadas |
| `tests/iso32000_validation.py --require-qpdf` | Aprovado | 5 fixtures (`invoice`, `table-1200`, `svg`, `business-letter`, `multipage-invoice`), `qpdf` exit 0, Arlington 1.7/2.0 (`0983c7dd39f2c7ac82f43c1f492b62187a241384`) 0 erros, 5 negativas estruturais + 4 Arlington capturadas |
| `python3 -m bench wpt` | Limitação conhecida | WeasyPrint 70.0: 6 aprovados / 2 `visual_diff`. Candidato nativo: 8/8 `error` (`normalization:resource_denied` porque os cabeçalhos HTML do WPT incluem `<link rel="author|help|match">` externos bloqueados por `DenyAllResolver`). |

## Benchmarks nativos aplicáveis ao M4 (apenas diagnóstico)

Dois benchmarks diagnósticos locais foram executados na VM compartilhada de desenvolvimento (commit base `e99e9bb86bea8e55f44a480ae4d84fbb1e30550c`, `rustc 1.91.1`, `WeasyPrint 70.0`):

1. **`tests/table_benchmark.py --repetitions 5`:** todas as 5 rodadas pareadas em `invoice`, `table-240`, `table-1200` e `table-2400` passaram em `semantic-pass`, com `native_cache_preserved_pdf_bytes: true`.
2. **`python3 -m bench run --workers 1 --jobs 5 --repeat 2 --audit`:** 28/28 lotes auditados concluídos com 0 falhas de auditoria em 7 casos representativos do M4 (`invoice`, `images`, `svg`, `typography`, `real-business-letter`, `real-technical-report`, `real-multipage-invoice`).
   - **Tradeoffs observados:** o candidato utilizou menor pico de PSS (`~29–37 MiB` vs `~53–65 MiB`) e atingiu maior vazão em `real-multipage-invoice`, `real-technical-report`, `real-business-letter`, `svg` e `invoice`; o WeasyPrint 70.0 foi mais rápido em `typography` (`13.01–13.66` vs `7.65–7.76` válidos/s) e `images` repetição 2 (`7.34` vs `5.71` válidos/s).
   - **Benchmarks não aplicáveis:** os gates quantitativos de custo/p95 em runner dedicado do M5 (`closes_m5_dedicated_gate: false`) e os benchmarks JavaScript do M8 (`scripted-summary`) não se aplicam ao M4 e seguem abertos em `#39` e `#5`. Os outros 8 templates estáticos do corpus/reais são medidos no baseline estático intermediário de 17 casos do M5 (`#38`).

## Revisão cruzada adversarial independente

Uma auditoria independente por subagente revisou o M4 contra `docs/en/roadmap/documents-performance-production-pdf.md` (linhas 5–15), `docs/en/roadmap/validation.md` e `#33`/`#4`. Veredito inicial: `HOLD` (1 BLOCKER, 1 HIGH, 3 MEDIUM, 3 LOW). Todos os achados acionáveis foram resolvidos antes da abertura do PR:

| Severidade | Achado | Resolução |
|---|---|---|
| `BLOCKER` | `docs/*/m4-evidence.md` registrado no Docusaurus mas ainda ausente | Adicionados os 3 arquivos `m4-evidence.md` (`en`, `pt-BR`, `es`) |
| `HIGH` | Frase desatualizada de rejeição RTL/bidi em `docs/pt-BR/README.md:54` | Frase atualizada e asserção de regressão adicionada em `test_real_document_evidence.py` |
| `MEDIUM` | Campos ausentes `invoice_fidelity.negative_checks_caught` e `wpt_print_reftests.{source,revision}` | Mapeamento corrigido em `m4-evals-and-benchmarks.json` e asserções endurecidas |
| `MEDIUM` | Contradição de `text-align: start|end` entre código/compatibilidade linha 9 e README/roadmap/perfil de fatura | Reconciliado em `diagnostics.rs`, `compatibility.md`, `README.md`, `roadmap`, `invoice-profile.md` e `invoice_profile.json` |
| `MEDIUM` | Ausência do comando de geração do corpus, versões completas e hashes dos artefatos brutos | Adicionados comando `bench corpus`, `pypdfium2`/`Pillow`/`psutil`/`playwright`/CPUs e `raw_artifact_sha256` |
| `LOW` | Frase de dependência de `typography` desatualizada em `docs/*/roadmap.md` | Atualizada em EN, pt-BR e ES |
| `LOW` | Resumo explícito de tradeoffs e `header_color_mutation_caught` ausentes | Ambos registrados em `m4-evals-and-benchmarks.json` |
| `LOW` | Asserções fracas no teste unitário de evidências | Adicionadas verificações de `pinned_hashes`, negativas não vazias e `source`/`revision` WPT não vazios |

## Limitações

- Os tempos da VM compartilhada são apenas diagnósticos e não encerram o gate quantitativo de M5.
- Os reftests de impressão WPT falham no `candidate` nativo sob `DenyAllResolver` devido às tags `<link>` externas de metadados.
- `raw_artifact_sha256` registra hashes dos relatórios locais ignorados pelo git em `runs/m4-evals/`; o CI `Checks` retém artefatos de `invoice`, `tables`, `table-fidelity`, `real-documents` e `iso32000` em cada PR e push para `main`.
