# Calidad y publicación

## Gates configurados

| Workflow | Se ejecuta | Gate y resultado |
|---|---|---|
| [Checks](../../.github/workflows/checks.yml) | PR y push a `main` | Formato, Clippy, pruebas Rust/Python, gate independiente de PDF nativo con dos lectores (`tests/native_pdf_validation.py` con `pypdf`, `pypdfium2` y Poppler), gate diferencial de `invoice` frente a WeasyPrint (`tests/fidelity/invoice.py` con `tests/invoice_thresholds.json`), gate M6 de resiliencia/aislamiento/sesión/publicación (`tests/resilience_validation.py`), gate estructural ISO 32000 (`tests/iso32000_validation.py` con qpdf), política de dependencias y prueba diferencial estricta mediante el binario Rust con WeasyPrint como delegado. Los informes de fidelidad, resiliencia e ISO 32000 se guardan como artefactos. |
| [Benchmark corpus](../../.github/workflows/benchmark.yml) | Programado o manual | Verificación semántica de todo el corpus en WeasyPrint y Chromium y comparación estricta mediante el worker Rust. Publica métricas de carga mixta y diferencias visuales. |
| [Fuzzing](../../.github/workflows/fuzz.yml) | Semanal programado o manual | Ejecuciones con tiempo acotado de `cargo-fuzz` en Rust nightly para los 5 objetivos (`fuzz_html_render`, `fuzz_css_styles`, `fuzz_svg_vector`, `fuzz_table_pagination`, `fuzz_asset_decoders`) con diccionarios y corpus semilla. |
| [Determinismo multiplataforma](../../.github/workflows/determinism.yml) | PR, push a `main` (ignorando cambios solo de documentación) o manual | Emite PDFs deterministas en `ubuntu-24.04`, `windows-latest`, `macos-15` y `wasm32-wasip1` (`wasmtime`) y verifica paridad SHA-256 byte a byte en todos los objetivos. |

La prueba estricta del PR compara la salida de referencia con la salida transferida por el worker. Los tiempos en runners compartidos son diagnósticos. Use un runner dedicado con CPU, memoria, fuentes y versiones fijas para evaluar regresiones de tiempo y costo.

## Regresión de memoria del worker

En Linux, compile el worker en release y ejecute `python3 tools/validation/worker_memory.py --output runs/worker-memory/results.json`. Tras 50 trabajos de calentamiento, la prueba ejecuta 3.000 trabajos secuenciales en un proceso `--job-protocol`: carta del corpus con recursos autorizados, CSS no admitido y archivo faltante. Se comprueban todas las respuestas; los PDF correctos deben tener bytes idénticos. Se registran el RSS tras cada trabajo y el RSS máximo informado por el kernel. Los límites predefinidos son 256 MiB de RSS máximo y 32 MiB de crecimiento entre los máximos de los primeros y últimos 1.000 trabajos medidos. El JSON registra cada muestra y los errores. Es una regresión Linux para esa carga, no un límite de recursos impuesto, una medición del máximo de otros procesos ni una prueba para entradas arbitrarias. Los tiempos de espera y las mediciones ausentes hacen fallar la prueba.


## Gates para promover el motor nativo

- **Fidelidad.** Homologar cada versión de plantilla. Verificar texto, paginación, encabezados, orden y geometría. Aplicar límites de diferencias visuales elegidos para esa plantilla. Comprobar que las funciones no admitidas generan diagnósticos. Si PDF/A o PDF/UA forma parte del contrato, incluir validadores del perfil requerido.
- **Resiliencia.** Aplicar fuzzing a HTML/CSS/recursos inválidos y probar duplicados, timeout, terminación del proceso y fallo después de la escritura. Para Azure, verificar escritura condicional e identidad administrada sin acceso adicional a los recursos del worker.
- **Rendimiento.** Comparar con el motor compatible de menor costo. Ejecutar cargas cortas, largas, mixtas y en ráfagas. Medir p95 de extremo a extremo, memoria máxima del contenedor, primeras ejecuciones, fallos y fallback. El objetivo inicial es reducir 20 % el costo por mil PDF válidos sin empeorar el p95. Recalibrar con plantillas y tráfico reales.
- **Release.** Publicar imágenes por digest con SBOM. Probar el candidato en modo sombra, liberar por versión de plantilla y canario, y mantener el último motor homologado para rollback. Activar CD para Azure depende de la suscripción, identidades, registro y entorno de destino.

Las automatizaciones actuales generan artefactos de validación. La publicación de imágenes y el cambio de tráfico se incorporan al pipeline cuando exista un worker nativo homologado y una infraestructura de destino.

Ejecute `python tests/fidelity/table.py --output runs/ci/tables` después de compilar el worker en modo release para comprobar `table-240` y `table-1200` con pypdf y PDFium. La comprobación verifica el texto de las celdas, el orden y recuento de filas, los encabezados repetidos, los contadores de página, las fuentes incrustadas y la repetibilidad entre trabajos intercalados en el worker. Guarda los PDF y un informe JSON. Ejecute `python tests/table_fidelity.py --output runs/ci/table-fidelity` para comparar la geometría y los píxeles de cada página y verificar encabezados, filas, regiones de salto y pies frente a WeasyPrint. Los umbrales están fijados en `tests/table_thresholds.json`. La comprobación semántica confirma que el fixture original `page-breaks` tenga exactamente seis páginas, cada una con el título del capítulo y el pie correcto.
