# ADR 002 · Engine e interfaces locales

[English](../../en/architecture/002-engine-and-local-interfaces.md) · [Português (Brasil)](../../pt-BR/architecture/002-engine-and-local-interfaces.md) · **Español**

**Estado:** arquitectura objetivo. Para lo que se puede ejecutar hoy, consulte [guía de uso](../usage.md).

## Contexto y decisión

La misma renderización debe ser utilizable en código Rust, en otros lenguajes y en procesos aislados. La engine trabaja con tipos internos por etapa. La fachada pública expone entradas, salidas y diagnósticos con ciclo de vida propio.

- El parser construye el DOM. La cascada calcula estilos y el árbol de cajas resuelve geometría y mide texto. El diseño mide líneas de tablas con ancho resuelto y reaprovecha el resultado en la fragmentación. El estado de fragmentación acompaña la siguiente línea, encabezados, células que cruzan la ruptura y pasajes exigidos por contadores globales.
- Los fragmentos de página generan operaciones de diseño y cargan la información lógica necesaria a enlaces, texto de búsqueda y, en los perfiles pertinentes, estructura de accesibilidad. Una interfaz de emisión consume esta representación para generar PDF. Perfiles PDF /A y PDF/UA, color ICC/CMYK, cajas de producción, formularios, anexos y procesamiento de firmas y cifrado son criterios para evolucionar o sustituir al emisor conforme perfiles PDF y publicación avanzada. El camino inicial utiliza `html5ever` para parsing HTML, prevé `cssparser` para sintaxis CSS, mantiene Pango y fuentes fijadas como referencia tipográfica y evalúa `krilla` para emisión con fuentes incorporadas y mapas de caracteres. Pango es un adaptador de referencia para el camino inicial, aislado del núcleo. Evaluar backends en Rust para texto y SVG conforme cobertura y perfil. Para homologar paquetes en escala distribuida y evolución, fijar el backend y el catálogo de fuentes y exigir evidencia visual y semántica por objetivo. La validación decide la promoción de cada etapa.
- Cada llamada tiene un contexto propio con política de recursos, fuentes, límites, cancelación, diagnósticos e instrumentación por etapa. El resuelvedor recibe recursos autorizados por el llamador. Los archivos y la red arbitraria se deshabiliten por defecto. El runtime previsto en compatibilidad web interactúa con DOM y recursos por la misma sesión. Mutaciones invalidan el estilo y el diseño de DOM. Consultas síncronas de CSSOM y geometría actualizan los resultados necesarios antes de responder. La condición de disposición y el plazo determinan cuando el diseño de impresión consume el estado del documento. Reloj, fuentes, locale y assets pueden fijarse en las pruebas.
- La fachada Rust recibe HTML en bytes, opciones y un conjunto o resuelvedor de recursos. Devolve PDF y diagnósticos o un fallo con código, etapa y contexto seguro. Recursos incompatibles producen diagnóstico conforme al modo requerido por el roadmap. Cada ejecución ha estado independiente. Las preferencias y cachés reutilizables necesitan ser limitadas y tener garantías de concurrencia documentadas. La biblioteca ofrece límites cooperativos. Encerramiento forzado, contención de memoria del proceso y aislamiento de entradas no confiables caben al supervisor.
- CLI realiza una conversión por invocación, acepta un archivo o stdin y escribe PDF en el destino elegido, con diagnósticos en stderr. El trabajo mantiene una sesión persistente. Preservar [Protocolo de benchmark por caminos](../worker-protocol.md), incluso sus límites y semántica de falla. Tratar el protocolo de benchmark como interfaz para entradas confiables. Seleccione el transporte nuevo por opción explícita en la invocación del proceso. Usar marcos por longitud para bytes y metadatos, con límites propios y respuestas estructuradas correlacionadas.
- ABI C utiliza convenio C, tipos de anchura definida cuando sea aplicable, handles opacos y códigos estables. ABI expone una consulta de versión verificable por el cargador antes de usar el resto de la API. Las entradas de prestados solo se leerán durante la llamada. La primera interfaz C recibe una colección cerrada de recursos, sin callbacks extranjeros. Cancelación usa un hadle señalizable de otra thread, con vida útil hasta el retorno de la llamada y el término de toda señalización concurrente. Buffers de salida y handles son liberados por las funciones de la biblioteca que los creó. Documentar nulabilidad, tamaños, propiedad y uso concurrente por función. Fallos recuperables vuelven error y se convierten panics capturables en la frontera. El contrato local documenta la posibilidad de término del proceso en fallas fatales. Aplicar límites también la profundidad y cantidad de nosotros, páginas, fuentes, dimensiones decodificadas y memoria. Mantener `unsafe` prohibido en el código del núcleo y revisar los crates propios que cruzan fronteras nativas, incluyendo ABI C, bindings y adaptadores externos.

## Bindings y distribución local

| Lenguaje | Integración | Artefato planeado |
|---|---|---|
| Rust | Fachada Rust idiomática | Crate |
| C | ABI C y header | Biblioteca compartida y header de la misma versión |
| Python | PyO3 | Wheels nativos |
| JavaScript/TypeScript | Addon Node-API y tipos TypeScript | Paquete npm con dependencias opcionales por sistema, arquitectura y libc, conforme al objetivo |
| Java | JNI sobre ABI C | Artefato Maven y bibliotecas nativas por objetivo, con carga a partir de camino configurable |
| Go | cgo sobre ABI C | Módulo Go con cgo y compilador C habilitados. Instalación separada del paquete C al objeto, descubierto vía `pkg-config` |
| .NET | P/Invoke sobre ABI C | Paquete NuGet con activos nativos por plataforma |

Adaptadores pueden llamar la fachada Rust directamente cuando la herramienta integra Rust. El binding traduce tipos, errores y concurrencia según los convenios del lenguaje. Llamadas de renderización en APIs asíncronas deben salir de la thread del event loop. Pruebas cubren la liberación, conversiones, uso concurrente soportado, cancelación y la misma matriz de documentos. Node-API se refiere a Node.js. Cualquier binding en el navegador requiere decisión y validación propias.

## Alternativas y consecuencias

Reimplementar la engine por lenguaje multiplicaría diferencias de comportamiento. Usar un subproceso en todos los bindings simplificaría la frontera de memoria, con costo de serialización y inicialización. La implementación nativa compartida requiere matriz de builds, validación de dependencias y pruebas de la frontera de memoria. Los procesos siguen siendo la frontera para la ejecución aislada.

Referencias: [Node-API](https://nodejs.org/learn/modules/abi-stability), [Empaquetado Python](https://packaging.python.org/en/latest/guides/packaging-binary-extensions/), [cgo](https://pkg.go.dev/cmd/cgo), [FFI en Rustonomicon](https://doc.rust-lang.org/nomicon/ffi.html).
