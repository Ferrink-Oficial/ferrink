# Conformidad estructural ISO 32000

[English](../en/iso32000-conformance.md) · [Português (Brasil)](../iso32000-conformance.md) · **Español**

Esta guía describe la primera etapa de M7: un validador estructural para la estructura de archivos PDF, sin dependencias externas, implementado en `render-core` (`pdf_structure::validate_pdf_iso32000`), expuesto por la fachada `ferrink` (`ferrink::validate_pdf_iso32000`) y por la CLI (`ferrink validate --iso32000`). Un informe positivo significa que ninguna de las comprobaciones siguientes produjo un hallazgo de severidad de error. Esto **no** establece la conformidad completa con ISO 32000 (la matriz completa cláusula a cláusula del Arlington PDF Model sigue siendo trabajo futuro), ni la conformidad PDF/A o PDF/UA, ni la corrección de los operadores de flujo de contenido y la semántica de layout.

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

## Limitaciones

- Es un validador estructural de cribado, no una implementación del Arlington PDF Model ni un validador PDF/A, PDF/UA, Factur-X/ZUGFeRD o PAdES; esos elementos del roadmap siguen abiertos.
- No se interpretan los operadores de flujo de contenido, la intención de renderización, los perfiles ICC ni la semántica de layout.
- Los filtros distintos de FlateDecode, ASCIIHexDecode, ASCII85Decode y RunLengthDecode no se decodifican (los flujos siguen comprobándose en longitud); el predictor TIFF solo se admite con 8 bits por componente.
- Las referencias `/DecodeParms` dentro de diccionarios de flujos xref no se resuelven (se admiten diccionarios directos); las referencias `/Length` de flujos se resuelven mediante los objetos materializados.
- Los flujos decodificados están acotados (128 MiB acumulativos por flujo, en toda la cadena de filtros); superar el límite se informa como fallo de decodificación, nunca se acepta en silencio.
