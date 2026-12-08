# Benchmark de HTML a PDF

Suite en Linux para comparar WeasyPrint, Chromium y un motor candidato. El objetivo es medir el costo de generar PDFs paginados y seguir la fidelidad de un futuro porte a Rust.

## Instalación

Requiere Python 3.11+, Chromium, Poppler y las bibliotecas nativas de WeasyPrint. Ejemplo para Debian 13:

```bash
sudo apt-get install python3-venv chromium poppler-utils fonts-dejavu-core \
  libpango-1.0-0 libpangoft2-1.0-0 libharfbuzz-subset0
python3 -m venv .venv
. .venv/bin/activate
python -m pip install -r requirements.txt
python -m pdfbench corpus
```

Chromium proviene del sistema. Para comparar máquinas o commits, fije su versión, las bibliotecas del sistema, las fuentes y las dependencias Python transitivas en el entorno de ejecución. Use `--chromium /ruta/al/binario` para seleccionar otra instalación.

## Ejecución

```bash
# Verificaciones de contenido, paginación, posición y diferencias visuales.
python -m pdfbench verify --output runs/fidelidad

# Ejecución rápida en un núcleo.
python -m pdfbench run --tag quick --cpus 1 --workers 1 --jobs 10 --repeat 1

# Matriz completa, con documentos individuales y una carga mixta.
python -m pdfbench run --cpus 2 --workers 1 2 4 --jobs 20 --repeat 3 --mixed

# Carga mixta sostenida. El límite de tiempo por fase debe acomodar el lote.
python -m pdfbench run --tag quick --mixed-only --seconds 30 --workers 1 2 4 --timeout 180

# Perfilado de la ruta Python, fuera de la medición de rendimiento.
python -m pdfbench profile --case table-240 --case table-1200 --jobs 3

python -m unittest discover -s tests -v
```

`--case`, `--tag` y `--engine` pueden repetirse. La selección por nombre y por etiqueta es acumulativa entre ambos filtros. Cada comando escribe sus resultados en un nuevo directorio bajo `runs/` por defecto. Consulte `python -m pdfbench run --help` para ver los parámetros disponibles.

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
- Chromium recibe el HTML desde una ruta interceptada localmente vía Playwright. WeasyPrint recibe el HTML ya leído y usa la ubicación original como base para los recursos. La medición incluye las llamadas de integración de cada motor. Durante la carga, los PDFs permanecen en memoria. La verificación escribe PDFs y se ejecuta fuera del temporizador.
- `results.json` contiene resultados por repetición, versiones, afinidad, cuotas visibles y hashes de los HTML. `results.csv` permite análisis externo y `summary.md` resume medianas. Para estimar p99 con pocas muestras, amplíe el lote. El perfil `.prof` incluye el costo de instrumentación y sirve para localizar cuellos de botella dentro de WeasyPrint.

### Costo

`USD/1.000 = 1.000 × (vCPU asignada × tarifa CPU/s + GiB asignado × tarifa RAM/s) ÷ PDFs/s`

Las tarifas por defecto son ilustrativas. Use `--cpu-rate`, `--memory-rate`, `--vcpus` y `--memory-gib` para reflejar el proveedor y el tamaño de instancia. Para comparar configuraciones con distinta RAM asignada, ejecute cada motor con sus propios parámetros. Compare primero con asignaciones iguales para aislar el efecto del rendimiento. La proyección cubre procesamiento activo. Sume costos de inactividad, arranque, cola y almacenamiento en una proyección operativa.

## Fidelidad

`verify` guarda el PDF de cada motor y genera `fidelity.json`. Verifica presencia de texto, orden de IDs, encabezados repetidos y conteo de páginas según el manifiesto. La comparación usa WeasyPrint como referencia por defecto. El informe muestra igualdad de texto por página, tamaño de página, cobertura y desplazamiento p95 de coordenadas de palabras, así como la mayor fracción de píxeles alterados en una página. Las imágenes se comparan a 72 DPI por defecto. `--pixel-delta` define la diferencia de color ignorada por píxel.

Para Chromium, las diferencias respecto a la referencia sirven como diagnóstico. Para validar el porte, use `--strict` con tolerancias explícitas de posición e imagen. `--dpi 0` omite la etapa raster. El resultado también incluye los errores semánticos, que hacen que el comando devuelva un código distinto de cero.

## Conectar un candidato

El [protocolo del worker](worker-protocol.md) documenta el formato aceptado por `--candidate` y los comandos para probar contra el WeasyPrint de referencia.

## Resultados iniciales

La [línea base](baseline.md) registra la ejecución completa en el entorno de desarrollo, con CSV y JSON de medición.
