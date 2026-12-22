# Evaluaciones, benchmarks y revisión cruzada de M4 (`#34`, `#33`, `#4`)

[English](../en/m4-evidence.md) · [Português (Brasil)](../m4-evidence.md) · **Español**

Este informe consolida las evaluaciones reproducibles, los benchmarks diagnósticos locales, la reconciliación de bidi y la revisión adversarial independiente necesarios para cerrar **M4 — Recursos de documentos reales** (`#4`), incluidos `#34` (fusionado en el PR `#45`) y `#33`. La evidencia legible por máquina se registra en [tests/evidence/m4-evals-and-benchmarks.json](../../tests/evidence/m4-evals-and-benchmarks.json) y [tests/evidence/m4-invoice-profile-evidence.json](../../tests/evidence/m4-invoice-profile-evidence.json).

## Reconciliación de bidi en el roadmap

- **Entregado en M4 (PR `#31`):** reordenación visual UAX #9 (`unicode-bidi`), shaping RTL con `harfrust` (unión contextual y ligaduras árabes), HTML `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl`, alineación derecha predeterminada para párrafos RTL y `text-align: start|end` lógico, permitiendo que el fixture `typography` del corpus sin modificaciones (incluido `"مرحبا بالعالم"`) pase `tests/real_document_validation.py` frente a WeasyPrint 70.0 (diferencia visual `0.001322`).
- **Pendiente en M8 (`#35`):** sobrescrituras CSS `unicode-bidi`, propiedades lógicas de caja (`margin-inline`, `padding-inline`, `border-inline`), Flexbox, Grid, propiedades personalizadas, posicionamiento y JavaScript (`#36`).

## Resultados de las evaluaciones

| Suite | Resultado | Detalles |
|---|---|---|
| `tests/native_pdf_validation.py` | Aprobado | Verificado de forma nativa con `pypdf` 7.3.1 y `pypdfium2` 5.15.2 |
| `tests/fidelity/invoice.py` | Aprobado | `matched_word_ratio: 1.0`, `word_displacement_p95_pt: 0.0017`, `full_page_visual_diff: 0.002449`, 4/4 mutaciones negativas detectadas |
| `tests/fidelity/table.py` | Aprobado | `table-240` (8 páginas, 12 negativas), `table-1200` (61 páginas, 12 negativas), `page-breaks` (6 páginas) |
| `tests/table_fidelity.py` | Aprobado | `table-240` píxel máx `0.006133`, `table-1200` píxel máx `0.003894`, `matched_word_ratio: 1.0`, mutaciones de color de encabezado detectadas |
| `tests/real_document_validation.py` | Aprobado | 9 fixtures del corpus (incl. `typography` árabe sin modificaciones), 6 plantillas reales (incl. `multipage-invoice`, `enterprise-statement`), 7 comprobaciones negativas detectadas |
| `tests/iso32000_validation.py --require-qpdf` | Aprobado | 5 fixtures (`invoice`, `table-1200`, `svg`, `business-letter`, `multipage-invoice`), `qpdf` exit 0, Arlington 1.7/2.0 (`0983c7dd39f2c7ac82f43c1f492b62187a241384`) 0 errores, 5 negativas estructurales + 4 Arlington detectadas |
| `python3 -m bench wpt` | Limitación conocida | WeasyPrint 70.0: 6 aprobados / 2 `visual_diff`. Candidato nativo: 8/8 `error` (`normalization:resource_denied` porque las cabeceras HTML de WPT incluyen `<link rel="author|help|match">` externos bloqueados por `DenyAllResolver`). |

## Benchmarks nativos aplicables a M4 (solo diagnóstico)

Se ejecutaron dos benchmarks diagnósticos locales en la VM compartida de desarrollo (commit base `e99e9bb86bea8e55f44a480ae4d84fbb1e30550c`, `rustc 1.91.1`, `WeasyPrint 70.0`):

1. **`tests/table_benchmark.py --repetitions 5`:** las 5 rondas emparejadas en `invoice`, `table-240`, `table-1200` y `table-2400` pasaron `semantic-pass`, con `native_cache_preserved_pdf_bytes: true`.
2. **`python3 -m bench run --workers 1 --jobs 5 --repeat 2 --audit`:** 28/28 lotes auditados completados con 0 fallos de auditoría en 7 casos representativos de M4 (`invoice`, `images`, `svg`, `typography`, `real-business-letter`, `real-technical-report`, `real-multipage-invoice`).
   - **Compromisos observados:** el candidato utilizó menor pico de PSS (`~29–37 MiB` vs `~53–65 MiB`) y obtuvo mayor rendimiento en `real-multipage-invoice`, `real-technical-report`, `real-business-letter`, `svg` e `invoice`; WeasyPrint 70.0 fue más rápido en `typography` (`13.01–13.66` vs `7.65–7.76` válidos/s) e `images` repetición 2 (`7.34` vs `5.71` válidos/s).
   - **Benchmarks no aplicables:** los gates cuantitativos de coste/p95 en runner dedicado de M5 (`closes_m5_dedicated_gate: false`) y los benchmarks JavaScript de M8 (`scripted-summary`) no se aplican a M4 y siguen abiertos en `#39` y `#5`. Las otras 8 plantillas estáticas del corpus/reales se miden en el baseline estático intermedio de 17 casos de M5 (`#38`).

## Revisión cruzada adversarial independiente

Una auditoría independiente por subagente revisó M4 frente a `docs/en/roadmap/documents-performance-production-pdf.md` (líneas 5–15), `docs/en/roadmap/validation.md` y `#33`/`#4`. Veredicto inicial: `HOLD` (1 BLOCKER, 1 HIGH, 3 MEDIUM, 3 LOW). Todos los hallazgos accionables se resolvieron antes de abrir el PR:

| Severidad | Hallazgo | Resolución |
|---|---|---|
| `BLOCKER` | `docs/*/m4-evidence.md` registrado en Docusaurus pero aún ausente | Añadidos los 3 archivos `m4-evidence.md` (`en`, `pt-BR`, `es`) |
| `HIGH` | Frase desactualizada de rechazo RTL/bidi en `docs/pt-BR/README.md:54` | Frase actualizada y aserción de regresión añadida en `test_real_document_evidence.py` |
| `MEDIUM` | Campos vacíos `invoice_fidelity.negative_checks_caught` y `wpt_print_reftests.{source,revision}` | Mapeo corregido en `m4-evals-and-benchmarks.json` y aserciones reforzadas |
| `MEDIUM` | Contradicción de `text-align: start|end` entre código/compatibilidad línea 9 y README/roadmap/perfil de factura | Reconciliado en `diagnostics.rs`, `compatibility.md`, `README.md`, `roadmap`, `invoice-profile.md` e `invoice_profile.json` |
| `MEDIUM` | Faltaban el comando de generación del corpus, versiones completas y hashes de artefactos brutos | Añadidos comando `bench corpus`, `pypdfium2`/`Pillow`/`psutil`/`playwright`/CPUs y `raw_artifact_sha256` |
| `LOW` | Frase de dependencia de `typography` desactualizada en `docs/*/roadmap.md` | Actualizada en EN, pt-BR y ES |
| `LOW` | Faltaban el resumen explícito de compromisos y `header_color_mutation_caught` | Ambos registrados en `m4-evals-and-benchmarks.json` |
| `LOW` | Aserciones laxas en la prueba unitaria de evidencias | Añadidas verificaciones de `pinned_hashes`, negativas no vacías y `source`/`revision` WPT no vacíos |

## Limitaciones

- Los tiempos de la VM compartida son solo diagnósticos y no cierran el gate cuantitativo de M5.
- Los reftests de impresión WPT fallan en el `candidate` nativo bajo `DenyAllResolver` debido a etiquetas `<link>` externas de metadatos.
- `raw_artifact_sha256` registra hashes de los informes locales ignorados por git en `runs/m4-evals/`; CI `Checks` conserva los artefactos de `invoice`, `tables`, `table-fidelity`, `real-documents` e `iso32000` en cada PR y push a `main`.
