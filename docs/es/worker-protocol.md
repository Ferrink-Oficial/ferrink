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
