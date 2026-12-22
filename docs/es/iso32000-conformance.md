# Conformidad estructural ISO 32000

[English](../en/iso32000-conformance.md) · [Português (Brasil)](../iso32000-conformance.md) · **Español**

Esta guía describe la validación de M7: un validador estructural para la estructura de archivos PDF, sin dependencias externas, implementado en `render-core` (`pdf_structure::validate_pdf_iso32000`), expuesto por la fachada `ferrink` (`ferrink::validate_pdf_iso32000`) y por la CLI (`ferrink validate --iso32000`). Un informe positivo significa que ninguna de las comprobaciones siguientes produjo un hallazgo de severidad de error. Esto **no** establece la conformidad completa con ISO 32000 (la matriz completa cláusula a cláusula del Arlington PDF Model sigue siendo trabajo futuro), ni la conformidad PDF/A o PDF/UA, ni la corrección de los operadores de flujo de contenido y la semántica de layout.

## Uso

```bash
cargo run --locked -p ferrink-cli -- validate output.pdf --iso32000 --json
cargo build --locked --release -p ferrink-cli
python tests/iso32000_validation.py --output runs/iso32000/report.json --require-qpdf
```

La puerta macro renderiza fixtures del corpus con el motor nativo, los valida con este validador, los contrasta con `qpdf --check` (exigido con `--require-qpdf`; en caso contrario se registra como `not_executed`) y con los lectores independientes `pypdf` y PDFium (`pypdfium2`), y verifica que las copias mutadas (archivo truncado, desplazamiento xref incorrecto, `/Length` de flujo incorrecto, `/Root` colgante) se detectan con los códigos de hallazgo esperados. También se valida un documento construido manualmente con un flujo xref FlateDecode que usa predictores PNG.

## Comprobaciones

| Área | Códigos de hallazgo | Notas |
|---|---|---|
| Cabecera del archivo | `missing-header`, `invalid-version`, `missing-eof`, `missing-binary-comment` | La ausencia del comentario binario es una advertencia. |
| Tablas de referencias cruzadas | `xref-table-invalid`, `xref-offset`, `invalid-startxref`, `missing-startxref`, `xref-prev-cycle`, `trailer-size-mismatch`, `too-many-objects` | Tablas clásicas, incluidas las cadenas `/Prev` y el híbrido `/XRefStm`. |
| Flujos de referencias cruzadas | `xref-stream-invalid` | `/W`, `/Index`, longitud decodificada de las entradas; se admiten FlateDecode con predictores PNG/TIFF y ASCIIHex/ASCII85/RunLength. |
| Flujos de objetos | `object-stream-invalid` | Consistencia de `/N` y `/First`, pares de cabecera e índices de objetos comprimidos. |
| Objetos indirectos y referencias | `object-parse-error`, `dangling-reference` | Las referencias dentro de objetos que no se resuelven son advertencias (ISO 32000 trata los objetos indefinidos como null); las referencias colgantes del tráiler, como `/Root`, son errores. |
| Flujos | `stream-length-invalid`, `stream-length-mismatch`, `stream-decode-failed`, `unknown-filter`, `stream-eol-missing` | `/Length` es la autoridad para el límite de los datos; el EOL separador antes de `endstream` no es dato. La integridad de FlateDecode se verifica dentro de un límite de tamaño decodificado. Los nombres de filtro desconocidos son advertencias. |
| Tráiler y catálogo | `root-missing`, `root-not-catalog`, `trailer-size-missing`, `trailer-size-invalid`, `encrypted-unsupported` | Los documentos cifrados se informan, no se descifran. |
| Árbol de páginas | `pages-missing`, `page-tree-invalid`, `page-tree-cycle`, `pages-count-mismatch` | El `/Count` de cada nodo `/Pages` se compara con el total de hojas de su subárbol. |
| Fuentes | `font-subtype-invalid`, `descendant-font-missing`, `font-descriptor-missing`, `font-descriptor-missing-field`, `font-file-missing`, `font-field-missing`, `tounicode-missing` | Los programas incrustados ausentes son advertencias para todos los subtipos (las fuentes no incrustadas son legales en ISO 32000); la ausencia de `/ToUnicode` también es una advertencia. |
| Espacios de color | `colorspace-invalid` | Los nombres y las familias en array se contrastan con las familias de espacios de color de ISO 32000, incluidos los diccionarios de recursos. |

## ISO 32000-1:2008 / ISO 32000-2:2020

La numeración corresponde a ambas ediciones. Los enlaces llevan a correcciones de PDF 2.0. El límite de objetos y el soporte de cifrado son restricciones de implementación. Los avisos de incrustación de fuentes y mapeo Unicode son informativos.

| Cláusulas | Diagnósticos |
|---|---|
| [7.5.2](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.2) | `missing-header`, `invalid-version`, `missing-binary-comment` |
| [7.5.5](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.5) | `missing-eof`, `missing-startxref`, `invalid-startxref`, `trailer-size-invalid`, `trailer-size-missing`, `trailer-size-mismatch`, `root-missing` |
| [7.5.4](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.4) | `xref-table-invalid`, `xref-offset` |
| [7.5.6](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.6), [7.5.8.4](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.8.4) | `xref-prev-cycle` |
| [7.5.8.2](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.8.2), [7.5.8.3](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.8.3), [7.5.8.4](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.8.4) | `xref-stream-invalid` |
| [7.5.7](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.7) | `object-stream-invalid` |
| [7.3.10](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.3.10), 7.5.3 | `object-parse-error`, `dangling-reference` |
| 7.3.8.1, [7.3.8.2](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.3.8.2) | `stream-eol-missing`, `stream-length-invalid`, `stream-length-mismatch` |
| 7.4.1–7.4.5 | `stream-decode-failed`, `unknown-filter` |
| [7.7.2](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.7.2) | `root-not-catalog`, `pages-missing` |
| [7.7.3.2](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.7.3.2), [7.7.3.3](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.7.3.3) | `page-tree-invalid`, `page-tree-cycle`, `pages-count-mismatch` |
| 9.6.2–9.6.4, 9.7.4, 9.7.6 | `font-subtype-invalid` |
| 9.7.6 | `descendant-font-missing` |
| 9.6.4 | `font-field-missing` |
| 9.6.2, 9.6.3, 9.7.4, 9.8.1 | `font-descriptor-missing`, `font-descriptor-missing-field` |
| 9.9 | `font-file-missing` |
| 9.10.3 | `tounicode-missing` |
| 8.6.2–8.6.6 | `colorspace-invalid` |
| [7.6](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.6) | `encrypted-unsupported` |
| [7.5.4](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.4), [7.5.8.3](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.8.3) | `too-many-objects` |

Los flujos xref exigen valores directos de `/Filter` y `/DecodeParms`. Los arrays se emparejan por posición y admiten `null` para parámetros predeterminados. Los parámetros indirectos generan `xref-stream-invalid` antes de decodificar (§7.5.8.2, [#246](https://github.com/pdf-association/pdf-issues/issues/246)). El validador rechaza referencias anidadas y exige enteros para `/Predictor`, `/Colors`, `/BitsPerComponent`, `/Columns`.

### [Arlington PDF Model](https://github.com/pdf-association/arlington-pdf-model/tree/0983c7dd39f2c7ac82f43c1f492b62187a241384/tsv)

La prueba aplica 32 entradas obligatorias incondicionales de ocho tablas a la salida PDF 1.7 con ambos modelos. Verifica presencia, tipos, restricciones de referencia, atributos heredados de páginas y valores seleccionados. El JSON registra recuentos de objetos por tabla. Eliminar `/MediaBox` o `/Resources` debe causar un fallo. Las claves condicionales, otras tablas, erratas no probadas y la emisión PDF 2.0 quedan fuera de esta evidencia.

## Limitaciones

- Es un validador estructural de cribado, no una implementación del Arlington PDF Model ni un validador PDF/A, PDF/UA, Factur-X/ZUGFeRD o PAdES; esos elementos del roadmap siguen abiertos.
- No se interpretan los operadores de flujo de contenido, la intención de renderización, los perfiles ICC ni la semántica de layout.
- Los filtros distintos de FlateDecode, ASCIIHexDecode, ASCII85Decode y RunLengthDecode no se decodifican (los flujos siguen comprobándose en longitud); el predictor TIFF solo se admite con 8 bits por componente.
- Los flujos decodificados están acotados (128 MiB acumulativos por flujo, en toda la cadena de filtros); superar el límite se informa como fallo de decodificación, nunca se acepta en silencio.

## Verificación independiente de perfiles

Con la CLI de veraPDF 1.30.4 en PATH, use un directorio de salida nuevo por ejecución. El ejemplo sin etiquetas es un control negativo. En 696ece8, falló en dos reglas de PDF/A-3b y cinco de PDF/UA-1. El comando devuelve un código distinto de cero ante fallos o errores de ejecución. Consulte report.json, XML y registros. Seleccione un perfil con --profile 3b o --profile ua1. Quedan pendientes la revisión especializada, las pruebas con tecnología de asistencia y la validación fiscal.

```bash
cargo run --locked -p ferrink-cli -- render tests/fixtures/profiles/basic.html -o basic.pdf --deterministic
python tests/profile_validation.py basic.pdf --output runs/profiles/basic
```
