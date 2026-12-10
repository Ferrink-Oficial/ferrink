# Protocolo del worker persistente

El ejecutor del benchmark mantiene un proceso por worker. Cada solicitud recibe una respuesta, en orden. El protocolo actual está destinado a benchmarks locales con archivos del corpus.

1. Escriba en stdin una línea JSON UTF-8 con la ruta absoluta del HTML, por ejemplo `{"path":"/corpus/invoice.html"}`. El salto de línea es obligatorio. El límite es de 16 KiB, incluido el terminador.
2. El motor resuelve los recursos relativos al archivo y genera el PDF.
3. Escriba en stdout el número decimal de bytes, un salto de línea y exactamente esos bytes PDF; vacíe el búfer. El siguiente encabezado aparece inmediatamente después del contenido. El límite del PDF es 256 MiB.
4. Envíe los logs a stderr. Una entrada inválida o un error de renderización termina el worker con error. EOF entre solicitudes termina la sesión. El ejecutor del benchmark aplica un tiempo límite.

El worker Rust valida la entrada, el tamaño de la respuesta y los delimitadores del PDF. El comando `verify` evalúa la validez estructural y la fidelidad fuera del protocolo.

## Probar la interfaz Rust

```bash
cargo build --locked --release -p ferrink-worker
python -m bench verify --engine candidate --case table-240 --strict \
  --candidate './target/release/pdf-worker --delegate python -m bench.reference_worker'
```

`--delegate` inicia un proceso persistente con el mismo protocolo. El adaptador de referencia llama a WeasyPrint con la configuración del benchmark. Las mediciones incluyen el transporte y sirven para caracterizar la integración.

Inicie el motor nativo con `pdf-worker --native`. Admite un subconjunto documentado de HTML y CSS, incluidas tablas; las funciones de diseño no admitidas se rechazan en modo estricto. Use ese comando en `--candidate` para compararlo con una referencia, conforme al contrato de validación del benchmark.

## Protocolo de perfil nativo

Inicie el worker nativo con `--native --profile-protocol` para solicitar instrumentación. Las solicitudes mantienen el mismo formato. Una respuesta correcta comienza con una línea JSON en UTF-8 (ejemplo a continuación), seguida de exactamente `pdf_bytes` bytes binarios. Use el protocolo que solo transmite la longitud con los modos nativo predeterminado y delegado. El perfil informa de la duración de las etapas y del texto en nanosegundos enteros. El tiempo de texto está incluido en el tiempo de diseño. Las solicitudes fallidas no proporcionan perfil. La cabecera JSON tiene un límite de 4096 bytes incluido el salto de línea.

```json
{"protocol":"pdfbench-profile-v1","pdf_bytes":123,"stages_ns":{"parsing":1,"normalization":2,"styles":3,"layout":4,"fragmentation":5,"drawing":6,"serialization":7},"text_ns":1,"width_requests":2,"width_cache_hits":1,"width_shapes":1}
```

## Protocolo resiliente por trabajo (`ferrink-job-v1`)

Inicie el worker nativo con `--native --job-protocol` (opcionalmente combinado con `--allow-asset-dir DIR`) para recuperación de errores por trabajo sin terminar el proceso. Cada solicitud es una línea JSON UTF-8 de hasta 16 KiB:

```json
{"id":"job-1","path":"/ruta/abs/factura.html","mode":"strict"}
```

`mode` admite `"strict"` (predeterminado) o `"compatible"`. Cada respuesta escribe una línea de encabezado JSON acotada (hasta 64 KiB) seguida de `pdf_bytes` bytes PDF sin procesar (`0` bytes cuando `"status":"error"`), manteniendo viva la sesión del worker ante tramas JSON malformadas, rutas relativas, archivos faltantes, rechazos `UnsupportedFeature` en modo estricto y límites cooperativos:

```json
{"protocol":"ferrink-job-v1","id":"job-1","status":"ok","pdf_bytes":12345,"diagnostics":[]}
{"protocol":"ferrink-job-v1","id":"job-2","status":"error","pdf_bytes":0,"diagnostics":[],"error":{"code":"unsupported_feature","stage":"styles","message":"..."}}
```

Cuando los diagnósticos superan el límite de la cabecera, la respuesta los omite todos e incluye `"diagnostics_truncated":true`; los clientes deben considerarlos incompletos. Los mensajes de entrada demasiado grandes se descartan sin mantener toda la línea en memoria.

Los mensajes de error de más de 4.096 bytes UTF-8 se acortan en un límite de carácter e incluyen `"message_truncated":true` en `error`.
