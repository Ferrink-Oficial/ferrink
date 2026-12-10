# Protocolo del worker persistente

El ejecutor del benchmark mantiene un proceso por worker. Cada solicitud recibe una respuesta, en orden. El protocolo actual está destinado a benchmarks locales con archivos del corpus.

1. Escriba en stdin una línea JSON UTF-8 con la ruta absoluta del HTML, por ejemplo `{"path":"/corpus/invoice.html"}`. El salto de línea es obligatorio. El límite es de 16 KiB, incluido el terminador.
2. El motor resuelve los recursos relativos al archivo y genera el PDF.
3. Escriba en stdout el número decimal de bytes, un salto de línea y exactamente esos bytes PDF; vacíe el búfer. El siguiente encabezado aparece inmediatamente después del contenido. El límite del PDF es 256 MiB.
4. Envíe los logs a stderr. Una entrada inválida o un error de renderización termina el worker con error. EOF entre solicitudes termina la sesión. El ejecutor del benchmark aplica un tiempo límite.

El worker Rust valida la entrada, el tamaño de la respuesta y los delimitadores del PDF. El comando `verify` evalúa la validez estructural y la fidelidad fuera del protocolo.

## Probar la interfaz Rust

```bash
cargo build --locked --release -p pdf-worker
python -m pdfbench verify --engine candidate --case table-240 --strict \
  --candidate './target/release/pdf-worker --delegate python -m pdfbench.reference_worker'
```

`--delegate` inicia un proceso persistente con el mismo protocolo. El adaptador de referencia llama a WeasyPrint con la configuración del benchmark. Las mediciones incluyen el transporte y sirven para caracterizar la integración.

Inicie el prototipo nativo con `pdf-worker --native`. Solo admite texto sencillo, como explica el README; rechaza el corpus actual porque contiene CSS y tablas. Cuando la cobertura sea suficiente, pase ese comando a `--candidate` para compararlo con una referencia en la misma ejecución.

## Protocolo de perfil nativo

Inicie el worker nativo con `--native --profile-protocol` para solicitar instrumentación. Las solicitudes mantienen el mismo formato. Una respuesta correcta comienza con una línea JSON en UTF-8 (ejemplo a continuación), seguida de exactamente `pdf_bytes` bytes binarios. Use el protocolo que solo transmite la longitud con los modos nativo predeterminado y delegado. El perfil informa de la duración de las etapas y del texto en nanosegundos enteros. El tiempo de texto está incluido en el tiempo de diseño. Las solicitudes fallidas no proporcionan perfil. La cabecera JSON tiene un límite de 4096 bytes incluido el salto de línea.

```json
{"protocol":"pdfbench-profile-v1","pdf_bytes":123,"stages_ns":{"parsing":1,"normalization":2,"styles":3,"layout":4,"fragmentation":5,"drawing":6,"serialization":7},"text_ns":1,"width_requests":2,"width_cache_hits":1,"width_shapes":1}
```

## Protocolo v2 (`--protocol v2`)

El Protocolo v1 (`--protocol v1`, por defecto) permanece sin cambios para los consumidores actuales de benchmark. Inicie el Protocolo v2 con:

```bash
pdf-worker --protocol v2 --native [--allow-asset-dir DIR] [--max-in-flight N] [--max-request-bytes N] [--max-pdf-bytes N] [--deadline-ms N] [--log-json] [--metrics-file PATH] [--ops-store DIR]
pdf-worker --protocol v2 [opciones v2] --delegate PROGRAM [ARG ...]
```

(Al usar `--delegate`, coloque las opciones v2 antes de `--delegate`, ya que `--delegate` reenvía todos los argumentos siguientes al proceso hijo.)

1. **Solicitudes (líneas JSON UTF-8 en stdin):**
   - `{"type":"hello","version":2,"client":"..."}` -> `{"type":"hello_ack","version":2,...}`
   - `{"type":"ping","id":"..."}` -> `{"type":"pong","id":"..."}`
   - `{"type":"render","job_id":"...","path":"/abs/file.html"}` (o `"html_base64":"..."`, opcionales `deadline_ms`, `tenant_id`, `idempotency_key` usado cuando `--ops-store DIR` está activo, y `limits`: `max_pages`, `max_glyphs`, `max_input_bytes`, `max_pdf_bytes`, `deadline_ms`)
   - `{"type":"cancel","job_id":"..."}`
   - `{"type":"shutdown"}` (o EOF limpio entre solicitudes drena los trabajos en curso y sale con `0`)
2. **Respuestas (línea JSON UTF-8 en stdout, seguida inmediatamente por `pdf_bytes` bytes binarios cuando `status == "ok"`):**
   - `status`: `"ok"`, `"error"`, `"cancelled"` o `"rejected"` (backpressure cuando `in_flight >= --max-in-flight`).
   - Los errores por trabajo devuelven `{ "code", "stage", "message", "retryable" }` estructurados sin terminar el worker; los fallos del delegado reinician un nuevo proceso delegado para los siguientes trabajos.
   - Los errores fatales de framing (JSON inválido, solicitud que supera el límite, versión no soportada) emiten `{"type":"protocol_error",...}` y terminan con error.
