# Arquitectura del motor y del servicio

El repositorio contiene el benchmark de referencia y el workspace Rust. `render-core` define la llamada persistente de renderización y el tipo PDF. `pdf-worker` implementa el transporte, con un modo delegado y un prototipo nativo de texto sencillo. El prototipo todavía no admite CSS ni los documentos del corpus. El motor nativo debe preservar el protocolo y puede añadir entradas por bytes y un resolvedor de recursos cuando necesite funcionar sin acceso directo al sistema de archivos.

## Primera ruta nativa

1. Aceptar el subconjunto HTML/CSS necesario para una factura y tablas de 240 y 1.200 filas. Registrar la cobertura de funciones, incluida la selección CSS, estilos calculados, configuración de página y herencia de fuentes.
2. Usar `html5ever` para HTML y `cssparser` para la sintaxis CSS. Mantener inicialmente Pango y las fuentes fijadas en la referencia para medir el efecto del layout y la paginación.
3. Separar estilos calculados, cajas, fragmentos de página y operaciones de dibujo. Medir las filas de tablas con anchos resueltos y reutilizar el resultado durante la fragmentación. Preservar el estado de la siguiente fila, encabezados, celdas que cruzan saltos y pasadas necesarias para contadores globales.
4. Evaluar `krilla` para emitir PDF con fuentes incrustadas, mapas de caracteres y enlaces. Evaluar bibliotecas Rust de SVG y texto cuando la cobertura y el perfilado lo justifiquen.
5. Ejecutar el candidato mediante el protocolo actual y medir el PDF completo. Instrumentar HTML/CSS, texto, layout, paginación y emisión para localizar costos.

El [benchmark inicial](../../baseline/README.md) mide facturas, tablas, imágenes y cargas mixtas. La factura protege la ruta corta y la memoria. Las tablas largas verifican si el nuevo algoritmo reduce el trabajo de paginación. Cada función nueva necesita un documento de referencia y un caso junto a un salto de página cuando la fragmentación pueda afectarla.

## Servicio en Azure

La API almacena HTML y recursos inmutables en Blob Storage y envía el trabajo a una cola. El contrato asocia una versión de plantilla con un motor homologado y versiones de fuentes y recursos. Workers Rust, WeasyPrint y Chromium pueden compartir contrato y almacenamiento. La cola puede separar trabajos cortos y largos si la medición de extremo a extremo muestra contención.

El worker guarda el PDF con escritura condicional en una clave por cliente y trabajo, registra la especificación inmutable y confirma el mensaje después de publicar. Un reintento reutiliza un PDF existente solo cuando la especificación coincide. La detección de compatibilidad debe identificar funciones no admitidas y el contrato decide si se permite otro motor. Para HTML de clientes, el worker debe imponer límites de entrada, CPU, memoria y tiempo, y resolver recursos únicamente dentro del conjunto autorizado para el trabajo.

Para HTML/CSS homologado, el servicio puede promover Rust después de los gates de costo y fidelidad. WeasyPrint cubre las plantillas aprobadas para CSS paginado. Chromium atiende plantillas que requieren JavaScript o impresión de navegador. El modelo de ejecución puede escalar a cero en Container Apps usando identidad administrada para acceder a Blob Storage y a la cola.

[Protocolo del worker](worker-protocol.md) · [Calidad y publicación](../quality.md) (portugués)
