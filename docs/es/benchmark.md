# Benchmark de HTML a PDF

Suite en Linux para comparar WeasyPrint, Chromium y un motor candidato. El objetivo es medir el costo de generar PDFs paginados y seguir la fidelidad de un futuro porte a Rust.

## JavaScript confiable en el worker

Compile con `cargo build --locked -p ferrink-worker --features javascript` e inicie `pdf-worker --native --trusted-javascript /ruta/absoluta/archivo.html`. La opción autoriza solo la ruta absoluta exacta aprobada por el operador, con bytes fijados al inicio; se rechazan bytes modificados. Las demás rutas siguen estáticas. La opción no admite assets, perfil, sesión ni delegación. Funciona con los protocolos clásico y `--job-protocol`. Use solo archivos locales confiables; use un supervisor de proceso para la cancelación.
El diagnóstico usa el caso versionado `scripted-summary` del corpus ampliado en dos lotes de cuatro intentos por motor y audita cada salida. El informe conserva los fallos de los comparadores. Consulte `results/results.json` en el directorio nuevo. Una ejecución compartida no sustituye la validación dedicada de M5.

```sh
cargo build --locked --release -p ferrink-worker --features javascript
python tests/worker_dynamic.py target/release/pdf-worker
python -m bench.worker_dynamic runs/trusted-summary
```

## Instalación

Requiere Python 3.11+, Chromium, Poppler y las bibliotecas nativas de WeasyPrint. Ejemplo para Debian 13:

```bash
sudo apt-get install python3-venv chromium poppler-utils fonts-dejavu-core \
  libpango-1.0-0 libpangoft2-1.0-0 libharfbuzz-subset0
python3 -m venv .venv
. .venv/bin/activate
python -m pip install -r requirements.txt
python -m bench corpus
```

Chromium proviene del sistema. Para comparar máquinas o commits, fije su versión, las bibliotecas del sistema, las fuentes y las dependencias Python transitivas en el entorno de ejecución. Use `--chromium /ruta/al/binario` para seleccionar otra instalación.

## Ejecución

```bash
# Verificaciones de contenido, paginación, posición y diferencias visuales.
python -m bench verify --output runs/fidelidad

# Ejecución rápida en un núcleo.
python -m bench run --tag quick --cpus 1 --workers 1 --jobs 10 --repeat 1

# Matriz completa, con documentos individuales y una carga mixta.
python -m bench run --cpus 2 --workers 1 2 4 --jobs 20 --repeat 3 --mixed

# Carga mixta sostenida. El límite de tiempo por fase debe acomodar el lote.
python -m bench run --tag quick --mixed-only --seconds 30 --workers 1 2 4 --timeout 180

# Perfilado de la ruta Python, fuera de la medición de rendimiento.
python -m bench profile --case table-240 --case table-1200 --jobs 3

python -m unittest discover -s tests -v
python -m unittest discover -s bench/tests -v
```

`--case`, `--tag` y `--engine` pueden repetirse. La selección por nombre y por etiqueta es acumulativa entre ambos filtros. Cada comando escribe sus resultados en un nuevo directorio bajo `runs/` por defecto. Consulte `python -m bench run --help` para ver los parámetros disponibles.

## Corpus

| Caso | Ejercita |
|---|---|
| `invoice` | Factura de una página y 12 líneas identificables |
| `table-240` | Tabla de 240 filas y encabezados repetidos |
| `table-1200` | Tabla larga con 1.200 filas y alturas variables |
| `contract` | Texto fluido, secciones, huérfanas y viudas |
| `page-breaks` | Saltos de página explícitos y seis capítulos |
| `table-spans` | Celdas con `rowspan` y `colspan`, además de bloques indivisibles |
| `columns` | Texto en múltiples columnas |
| `svg` | Gráficos vectoriales en SVG |
| `images` | Tres JPEGs incrustados con generación determinista |
| `typography` | Acentos, fuentes, pesos y muestras en árabe, griego y cirílico |
| `labels` | 90 etiquetas de tamaño fijo distribuidas en páginas |

Pase `--corpus ruta` para incluir plantillas reales. El directorio debe contener un `manifest.json` y los archivos HTML. Los recursos locales pueden estar junto al HTML o en subdirectorios. Use rutas relativas y UTF-8. Ejemplo de manifiesto:

```json
{
  "fixtures": [
    {
      "name": "proposal",
      "description": "Propuesta comercial",
      "html": "proposal.html",
      "min_pages": 1,
      "max_pages": 3,
      "required_text": ["Total amount"],
      "ordered_ids": ["ROW000001", "ROW000002"],
      "tags": ["proposal"],
      "page_counter": false
    }
  ]
}
```

`repeated_text` exige el fragmento en todas las páginas. `page_counter` configura la verificación del pie de página `PAG n / total` y está habilitado por defecto. La suite usa los HTML sintéticos como entradas confiables. Para medir su producto, incluya los documentos reales más comunes, los más costosos y el conjunto de fuentes que entrega en producción.

## Mediciones

- Cada celda de la matriz inicia procesos independientes. Cada proceso de Chromium mantiene abierto el navegador y una página. Cada proceso de WeasyPrint reutiliza la configuración de fuentes. Cada worker procesa un PDF a la vez.
- El primer PDF y el calentamiento preceden a la carga sincronizada. El lote medido comienza cuando se liberan los workers y termina cuando finaliza el último worker. `--jobs` y `--seconds` son mínimos por worker. En la carga mixta, cada worker recorre el corpus seleccionado al menos una vez. Cada repetición baraja el orden de las celdas de forma reproducible.
- CPU es la diferencia de tiempo de CPU del árbol de procesos durante el lote. El informe incluye rendimiento, latencias p50/p95/p99 y máxima, tamaño promedio del PDF, memoria calentada y picos muestreados de PSS y RSS. PSS prorratea páginas compartidas. RSS puede contarlas más de una vez. Picos más rápidos que el intervalo de muestreo pueden pasar desapercibidos. Para dimensionamiento de producción, mida también `memory.peak` en un cgroup dedicado.
- El tiempo hasta el primer PDF incluye iniciar el worker y su motor. Se mide con el entorno del sistema ya activo y puede beneficiarse de la caché del SO. La latencia del lote mide una generación en curso. Una cola de producción puede agregar tiempo de espera.
- Chromium recibe el HTML desde una ruta interceptada localmente vía Playwright. WeasyPrint recibe el HTML ya leído y usa la ubicación original como base para los recursos. La medición incluye las llamadas de integración de cada motor. Durante la carga, los PDFs permanecen en memoria, salvo con `--audit` (que los guarda durante el lote y los valida después). La verificación escribe PDFs y se ejecuta fuera del temporizador.
- `results.json` contiene resultados por repetición, versiones, afinidad, cuotas visibles y hashes de los HTML. `results.csv` permite análisis externo y `summary.md` resume medianas. Para estimar p99 con pocas muestras, amplíe el lote. El perfil `.prof` incluye el costo de instrumentación y sirve para localizar cuellos de botella dentro de WeasyPrint.

### Costo

`USD/1.000 = 1.000 × (vCPU asignada × tarifa CPU/s + GiB asignado × tarifa RAM/s) ÷ PDFs/s`

Las tarifas por defecto son ilustrativas. Use `--cpu-rate`, `--memory-rate`, `--vcpus` y `--memory-gib` para reflejar el proveedor y el tamaño de instancia. Para comparar configuraciones con distinta RAM asignada, ejecute cada motor con sus propios parámetros. Compare primero con asignaciones iguales para aislar el efecto del rendimiento. La proyección cubre procesamiento activo. Sume costos de inactividad, arranque, cola y almacenamiento en una proyección operativa.

## Fidelidad

`verify` guarda el PDF de cada motor y genera `fidelity.json`. Verifica presencia de texto, orden de IDs, encabezados repetidos y conteo de páginas según el manifiesto. La comparación usa WeasyPrint como referencia por defecto. El informe muestra igualdad de texto por página, tamaño de página, cobertura y desplazamiento p95 de coordenadas de palabras, así como la mayor fracción de píxeles alterados en una página. Las imágenes se comparan a 72 DPI por defecto. `--pixel-delta` define la diferencia de color ignorada por píxel.

Ejecute `verify --strict --evidence` para conservar las huellas de los motores y del corpus. Los casos fallidos o con tiempo límite permanecen en el informe junto con los resultados correctos. La verificación estricta exige las métricas aplicables y, por defecto, la coincidencia de todas las posiciones de palabras extraídas. Ajuste `--min-word-coverage` solo mediante los criterios declarados de antemano.

Para Chromium, las diferencias respecto a la referencia sirven como diagnóstico. Para validar el porte, use `--strict` con tolerancias explícitas de posición e imagen. `--dpi 0` omite la etapa raster. El resultado también incluye los errores semánticos, que hacen que el comando devuelva un código distinto de cero.

## Conectar un candidato

El [protocolo del worker](worker-protocol.md) documenta el formato aceptado por `--candidate` y los comandos para probar contra el WeasyPrint de referencia.

## Resultados iniciales

La [línea base](baseline.md) registra la ejecución completa en el entorno de desarrollo, con CSV y JSON de medición.

## Mediciones de tablas nativas

Con las dependencias fijadas de Python instaladas, ejecute el benchmark aislado indicado abajo. Mide las tablas de 12, 240, 1.200 y 2.400 filas en 15 rondas emparejadas con semilla fija de aleatorización. El informe conserva cada intento, su resultado de auditoría, los tiempos de las etapas nativas, el tiempo de texto en layout y los recuentos de mediciones de ancho, además del tiempo total de renderizado de WeasyPrint. El tiempo de texto forma parte del layout y excluye el texto de los márgenes de página. Cada PDF se comprueba en pypdf y PDFium fuera del intervalo medido. La medición incluye la lectura de la entrada y excluye el inicio del proceso y la escritura del PDF. Los resultados sirven para diagnosticar este equipo. Una afirmación sobre rendimiento exige pruebas separadas de fidelidad visual y carga controlada.

Instale GNU time en `/usr/bin/time`. Mide CPU y RSS máximo del proceso completo, incluido el inicio y la escritura. El informe incluye p50, p95, p99 y rango intercuartílico. Use los percentiles de cola de muestras pequeñas como diagnóstico.

```sh
cargo build --locked --release -p render-core --example profile_render
python tests/table_benchmark.py --output runs/tables/table-benchmark.json
```

La muestra aislada muestra menor latencia en serie en el equipo medido. Las comparaciones de producción todavía requieren workers fríos y calientes, carga concurrente, memoria máxima del conjunto de workers y coste por PDF válido en un host Linux controlado. Amplíe la carga con texto denso, varios sistemas de escritura, medios y CSS moderno a medida que crezca la cobertura nativa. Mantenga las entradas no compatibles y los fallos visibles en el informe.

Use la referencia versionada de la API de WeasyPrint como modelo para documentar opciones de renderizado y estabilidad. La separación entre tutoriales ejecutables y cobertura CSS en Vivliostyle facilita identificar qué plantillas se pueden renderizar de forma nativa. [WeasyPrint API](https://doc.courtbouillon.org/weasyprint/stable/api_reference.html) · [Vivliostyle documentation](https://vivliostyle.org/documents/)

Use `run --audit` para guardar los PDF medidos y verificar su paginación y texto con pypdf y PDFium después de cada lote. El rendimiento del lote incluye la escritura de los PDF. Use `valid_pdf_per_s` y `modeled_usd_per_1000_valid` para los resultados auditados. Cuando una ejecución incluye `--audit` o errores de lote, `summary.md` informa `PDF/s` y `Valid PDF/s` junto con `Audit Failures` y `Batch Errors`.

Genere las cargas opcionales con `corpus --extended`. Incluyen una tabla de 10.000 filas, 50 capítulos de texto denso, un diseño Grid/Flex y varios sistemas de escritura. El informe conserva los lotes fallidos y continúa la matriz. La auditoría separa los bytes almacenados de fuentes, imágenes y contenido de página de los demás streams accesibles y del resto del PDF. El resto incluye la sintaxis y los datos de referencias cruzadas.

Añada `--real-catalog tests/corpus/real/catalog.json` al comando del corpus para incluir los documentos y recursos del catálogo con hashes verificados. Configure `--allow-asset-dir` del worker nativo con el directorio importado `real` al ejecutar esos casos. El corpus ampliado contiene `scripted-summary`, que requiere ejecutar JavaScript para producir el texto esperado.

## Cargas abiertas y comparación emparejada

El primer comando ejecuta una carga exploratoria de Poisson. En modo abierto, `--jobs` es el total de llegadas programadas por lote. Use `--arrival-pattern burst` para llegadas simultáneas o `--arrival-pattern ramp` para carga creciente, con `--arrival-rate` en llegadas/s² en la rampa. `--warmup 0` omite calentamientos adicionales después del primer PDF medido. Varíe tasas, procesos y trabajos para explorar saturación y carga sostenida. El informe conserva datos de llegada, cola y servicio, fallos, tiempos límite y trabajos aún no llegados al vencer el plazo. Los percentiles de latencia de extremo a extremo en carga abierta usan renderizados completados con éxito. La memoria del cgroup corresponde al grupo visible cuando hay métricas disponibles. Su pico puede incluir otras cargas o lotes anteriores. Las cargas cerradas conservan los trabajos observados al agotarse el plazo del lote. El recuento de intentos es un límite inferior y el lote sigue marcado como fallido.

El campo `cgroup_cpu_s` es la variación de CPU del cgroup de contabilidad visible, incluidos otros procesos en ese ámbito. La estimación muestreada del árbol de procesos del worker se informa por separado. Use un grupo de contabilidad aislado para medir la campaña.

Ejecute con `--temperature cold` para incluir el arranque de los procesos y renderizadores en el lote medido. Los trabajos en frío usan procesos nuevos y omiten los renderizados preliminares. La caché del sistema puede estar caliente.

Use `--native-stage-timings` con `--candidate "./target/release/pdf-worker --native --profile-protocol"` para conservar un `native_profile` por renderizado nativo medido. Las referencias y los renderizados fallidos o con tiempo límite carecen de perfil. La instrumentación puede cambiar el rendimiento medido. Mantenga las ejecuciones instrumentadas separadas de las comparaciones de aceptación.

Pase `--fallback-engine` (y `--fallback-candidate` al usar un worker candidato de fallback) para registrar el uso de fallback por trabajo (`fallback`, `fallback_engine`, `primary_error`) y el conteo `fallbacks` del lote sin excluir intentos ni costes de fallback de los denominadores. Las auditorías completas posteriores a la ejecución (`--audit`) registran `mode: "full"` y `sampling_rule: "100% of attempted jobs"`.

```sh
cargo build --locked --release -p ferrink-worker
python -m bench run --case invoice --engine candidate --engine weasyprint --engine chromium \
  --candidate './target/release/pdf-worker --native' --workers 1 2 --jobs 8 --repeat 2 \
  --arrival-rate 8 --audit --output runs/open-invoice
python -m bench compare ledger.json --seed 31 --resamples 10000 --confidence .95 \
  --output runs/paired-comparison
```

Para fijar una ejecución antes de medir, use `--write-plan plan.json` con las opciones previstas de `run`. Ejecute el mismo comando con `--plan plan.json` en su lugar. El plan fija la carga seleccionada, el orden de los lotes, las huellas del corpus y de las herramientas y los límites de asignación visibles. La ejecución registra el hash del plan y rechaza divergencias. Guarde el plan fuera del directorio del corpus. El plan no verifica el aislamiento del ejecutor ni sustituye las evidencias de fidelidad y costes.

Para una ejecución fijada, use `python -m bench ledger runs/open-invoice/results.json costs.json coverage.json --output ledger.json` para generar el registro, incluidos los lotes ausentes. Proporcione una lista de costes por `case`, `engine`, `workers` y `repeat`, y un mapa de cobertura por caso y motor. Proporcione los cargos explícitos para cada lote usado en una comparación.

Para vincular la cobertura a la evidencia, añada `--fidelity-contract contract.json` al fijar y ejecutar el plan. La lista JSON declara `id`, `reference`, `fixtures` (nombre a ruta relativa al corpus), `engines`, `options` (`strict`, `dpi`, `pixel_delta`, `max_displacement_pt`, `max_pixel_fraction`) y `min_word_coverage` de cada informe. Pase a `ledger` un `--fidelity-report ID=PATH` por informe en lugar del archivo de cobertura manual. La campaña vuelve a comprobar la evidencia conservada frente al plan. Los registros ausentes o que no coinciden dejan la cobertura desconocida.

Use `--cost-policy rates.json` al fijar y ejecutar el plan para declarar previamente una moneda común y seis tarifas. Cada tarifa tiene `amount` y `unit` en `rates`. Después, pase `ledger --usage` y proporcione registros por lote con entradas `usage` que indiquen `quantity` y la `unit` correspondiente para cada componente. La campaña recalcula los cargos con las cantidades conservadas. Proporcione cantidades para todos los componentes, incluidos los de tarifa cero.

Para varias cargas fijadas, pase un archivo JSON de campaña y los registros correspondientes a `python -m bench campaign campaign.json ledger-a.json ledger-b.json --output runs/campaign`. Declare `candidate`, `reference`, `seed`, `resamples`, `confidence` y `scenarios` antes de medir. Cada escenario incluye `id`, `class`, `weight` positivo, `case`, `workers` y su `plan` fijado completo. Prepare una campaña por referencia. Incluya todos los casos y números de workers previstos. El informe entrega intervalos por escenario, clase y agregado a partir de repeticiones emparejadas muestreadas en cada escenario. Aplica pesos al coste por PDF válido y a la media de los p95 de las repeticiones de cada motor en cada escenario antes de dividir. La evidencia ausente o instrumentada deja el agregado sin conclusión.

Para conservar las comparaciones de las referencias y seleccionar el menor coste ponderado observado en una población fijada, sustituya `reference` por una lista `references` en el manifiesto de campaña y use `python -m bench select-reference campaign.json ledger-a.json ledger-b.json --output runs/references`. La compatibilidad desconocida deja la selección sin conclusión. La evidencia estricta compara los inventarios de fuentes disponibles y los binarios de Poppler con el plan.

Ejecute `python -m bench readiness campaign.json ledger.json --output runs/readiness` para inventariar las dimensiones planificadas y observadas de la carga. Use `workload_classes` en el escenario para declarar poblaciones y `readiness_claims` para declarar cargas sostenidas o de saturación. Estas declaraciones requieren evidencia independiente.

Use `python -m bench archive runs/campaign --output runs/campaign-index.json` para escribir un índice SHA-256 externo de un directorio de evidencias y `python -m bench archive runs/campaign --verify runs/campaign-index.json` para verificar los bytes de los archivos y las entradas de directorio frente a cambios posteriores a la indexación.

Para el segundo comando, proporcione un registro JSON con `records` y `coverage`. Cada registro tiene `case`, `workers`, `repeat`, `engine`, `attempts`, `audited`, `valid`, `p95_ms` y `costs`. Use `batch_error` para un fallo del lote. Los costes son importes en la misma moneda y requieren `startup`, `idle`, `queue`, `processing`, `storage` y `other`. Asigne cada cargo una vez, incluidos los de intentos fallidos. Use la misma carga, política de recursos y definición de latencia en cada registro de comparación. Establezca `coverage[case][engine]` en true solo si hay evidencia de fidelidad, false para entradas incompatibles o null si se desconoce.

El informe compara cada referencia de forma independiente con intervalos percentiles bootstrap emparejados para la razón de costes agregados por PDF válido y la razón de las medias de los p95 de las repeticiones. Conserve los registros, resultados brutos, informes de fidelidad y parámetros predefinidos. La comparación no aprueba el hito. El [contrato de validación](roadmap/validation.md) exige un ejecutor dedicado, una matriz de carga fijada y evidencia de fidelidad para cada documento incluido.

### Pruebas de impresión de WPT

Ejecute las pruebas de referencia de impresión fijadas de Web Platform Tests (WPT) (`tests/wpt/manifest.json`) página por página con PDFium mediante `python -m bench wpt --manifest tests/wpt/manifest.json --engine weasyprint --engine candidate --candidate "./target/release/pdf-worker --native"`. El ejecutor clasifica cada prueba como `pass`, `visual_diff`, `unsupported` o `error` en `wpt-results.json` y `summary.md`, manteniendo las características no compatibles separadas de las regresiones visuales. [WPT print reftests](https://web-platform-tests.org/writing-tests/print-reftests.html)

El archivo versionado `tests/fixtures/dynamic/scripted-summary.html` ejercita un evento, una promesa y una modificación de texto del DOM. Genérelo con `python -m bench corpus --extended`; el texto y el número de páginas esperados figuran en el manifiesto ampliado. Chromium es una **referencia delegada**, no el motor nativo. El benchmark usa un contexto nuevo por renderización, bloquea service workers y WebSockets, dirige las solicitudes HTTP(S) solo al directorio del caso, espera la carga y las fuentes con límites de 30 segundos e informa las excepciones no capturadas de la página. Este entorno sirve para casos confiables y no es un sandbox de seguridad: no limita todas las API de red del navegador, CPU, memoria ni tiempo de generación del PDF. Los tiempos límite del proceso externo siguen vigentes. El worker nativo puede ejecutar JavaScript opt-in solo para un archivo local confiable autorizado; véase [uso](usage.md). Temporizadores, módulos, disponibilidad asíncrona, política de red, cuotas de recursos y reloj virtual siguen pendientes; este caso aislado no satisface M8 ni el gate completo de rendimiento M5.
