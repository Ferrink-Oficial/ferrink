# Línea base inicial

[English](../../bench/baseline/README.md) · [Português (Brasil)](../pt-BR/baseline.md) · **Español**

AMD EPYC 9V74, Linux, afinidad de dos núcleos lógicos y cuota de dos CPUs, límite de 8 GiB. WeasyPrint 70.0, Playwright 1.62.0 y Chromium 156.0.8078.79. Cada worker de Chromium mantiene su propio navegador.

```bash
python -m bench corpus
python -m bench run --cpus 2 --workers 1 2 --mixed --jobs 5 --repeat 1
python -m bench run --cpus 2 --workers 1 2 --mixed-only \
  --tag quick --jobs 12 --seconds 5 --repeat 2
python -m bench verify
python -m bench profile --case table-240 --jobs 3
```

La matriz exploratoria tiene 48 celdas. Usa una repetición y lotes pequeños por documento. Es adecuada para identificar diferencias grandes, como la ventaja de WeasyPrint en la factura corta y de Chromium en la tabla larga. Repita las pruebas con lotes más grandes para comparar cambios pequeños o colas de latencia. La carga corta sostenida usa dos lotes de al menos cinco segundos por celda, con factura, tabla de 240 filas, contrato y SVG.

| Documento, un worker | WeasyPrint PDF/s | Chromium PDF/s | WeasyPrint pico PSS | Chromium pico PSS |
|---|---:|---:|---:|---:|
| Factura, 1 página | 31,35 | 9,75 | 56,9 MiB | 466,2 MiB |
| Tabla de 240 filas, 8 páginas | 2,56 | 7,15 | 71,3 MiB | 586,8 MiB |
| Tabla de 1.200 filas, 61 páginas | 0,34 | 2,44 | 136,6 MiB | 754,5 MiB |

El corpus es sintético. El resultado de concurrencia describe esa topología de procesos y ese entorno. Compare la escala con las plantillas de producción y use los PDFs de WeasyPrint como referencia de diseño.

Con dos workers, la carga mixta corta alcanzó **11,43 PDFs/s en WeasyPrint** y **11,58 PDFs/s en Chromium**. El pico muestreado fue de 136,1 MiB y 1.016,4 MiB, respectivamente. En la carga mixta completa, que incluye la tabla de 1.200 filas, el rendimiento con dos workers fue de 4,10 y 8,81 PDFs/s, respectivamente.

| Informe | Datos |
|---|---|
| Matriz por documento y carga mixta completa | [CSV](../../bench/baseline/matrix.csv) · [JSON](../../bench/baseline/matrix.json) |
| Carga sostenida con el grupo `quick` | [CSV](../../bench/baseline/sustained.csv) · [JSON](../../bench/baseline/sustained.json) |
| Fidelidad semántica y comparación entre motores | [JSON](../../bench/baseline/fidelity.json) |

## Baseline nativo estático intermedio (M5, `#38`)

Un baseline diagnóstico intermedio que compara el `candidate` nativo, WeasyPrint `70.0` y Chromium `158.0.8127.36` en 17 fixtures estáticos (`102/102` lotes auditados, `0` fallos) está archivado en [static-native/README.md](../../bench/baseline/static-native/README.md) con índice SHA-256 verificado ([static-native-index.json](../../bench/baseline/static-native-index.json)), auditoría separada textual/estructural/visual ([fidelity-audit.json](../../bench/baseline/static-native/fidelity-audit.json)) y la plantilla de la puerta dedicada pendiente ([dedicated-gate-template.json](../../bench/baseline/dedicated-gate-template.json)). Antes de ejecutar el gate en un host Linux dedicado, ejecute `python3 -m bench.preflight` para verificar el aislamiento de cgroup, afinidad de CPU, governor, carga del host y disponibilidad de herramientas (nunca aprueba el gate). Esta muestra en VM compartida es solo diagnóstica: aunque `candidate` superó a ambas referencias en rendimiento/p95/PSS solo de cómputo en 16/17 casos (`typography` fue más rápido en WeasyPrint: `12,77` vs `6,68` PDFs válidos/s), **bajo la `cost-policy.json` de 6 componentes en `ledger.json` (`storage` ilustrativo a `$1e-8/byte`, `idle`/`queue`/`other` = `0,0`), `candidate` resultó más caro en 17/17 casos** (PDFs de `747 KiB–1,31 MiB` con fuentes completas vs WeasyPrint `7,5–568 KiB`; `741.846 B` de `font_stream_bytes` en `invoice` sin subsetting `--deterministic`). Además, `4/17` casos tuvieron `same_text_by_page: false` y `11/17` superaron `1,0pt` de desplazamiento p95 / `0,02` de diferencia de píxeles; la comparación emparejada permanece `inconclusive` (verificación diagnóstica sin `--strict`) y **#39 y #5 permanecen abiertas** pendientes de runner dedicado y runtime JavaScript de M8 (`#36`).


La política de costes futura usa precios públicos como referencia parcial y supuestos ilustrativos. La CPU consumida no equivale a capacidad asignada facturada. Deben verificarse la retención de un mes y la ausencia de doble contabilización antes del gate. Inicio, inactividad y cola no se calibraron empíricamente. Véanse fuentes y límites en [bench/baseline/README.md](../../bench/baseline/README.md).
