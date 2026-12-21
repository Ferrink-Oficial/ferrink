# ISO 32000 structural conformance

**English** · [Português (Brasil)](../iso32000-conformance.md) · [Español](../es/iso32000-conformance.md)

This guide describes the first M7 slice: a dependency-free structural validator for PDF file structure, implemented in `render-core` (`pdf_structure::validate_pdf_iso32000`), exposed through the `ferrink` facade (`ferrink::validate_pdf_iso32000`) and the CLI (`ferrink validate --iso32000`). A passing report means no error-severity findings were detected by the checks below. It does **not** establish full ISO 32000 conformance (the complete clause-by-clause Arlington PDF Model matrix remains future work), PDF/A or PDF/UA conformance, or correctness of content-stream operators and layout semantics.

## Usage

```bash
cargo run --locked -p ferrink-cli -- validate output.pdf --iso32000 --json
cargo build --locked --release -p ferrink-cli
python tests/iso32000_validation.py --output runs/iso32000/report.json --require-qpdf
```

The macro gate renders corpus fixtures with the native engine, validates them with this validator, cross-checks them with `qpdf --check` (required with `--require-qpdf`, otherwise recorded as `not_executed`) and the independent readers `pypdf` and PDFium (`pypdfium2`), and verifies that mutated copies (truncated file, wrong xref offset, wrong stream `/Length`, dangling `/Root`) are detected with the expected finding codes. A hand-built document with a FlateDecode xref stream that uses PNG predictors is validated as well.

## Checks

| Area | Finding codes | Notes |
|---|---|---|
| File header | `missing-header`, `invalid-version`, `missing-eof`, `missing-binary-comment` | Binary comment absence is a warning. |
| Cross-reference tables | `xref-table-invalid`, `xref-offset`, `invalid-startxref`, `missing-startxref`, `xref-prev-cycle`, `trailer-size-mismatch`, `too-many-objects` | Classic tables, including `/Prev` chains and hybrid `/XRefStm`. |
| Cross-reference streams | `xref-stream-invalid` | `/W`, `/Index`, decoded entry length; FlateDecode with PNG/TIFF predictors, ASCIIHex/ASCII85/RunLength supported. |
| Object streams | `object-stream-invalid` | `/N` and `/First` consistency, header pairs, compressed-object indexes. |
| Indirect objects and references | `object-parse-error`, `dangling-reference` | References inside objects that do not resolve are warnings (ISO 32000 treats undefined objects as null); dangling trailer references such as `/Root` are errors. |
| Streams | `stream-length-invalid`, `stream-length-mismatch`, `stream-decode-failed`, `unknown-filter`, `stream-eol-missing` | `/Length` is authoritative for the data boundary; the separator EOL before `endstream` is not data. FlateDecode integrity is verified within a decoded-size bound. Unknown filter names are warnings. |
| Trailer and catalog | `root-missing`, `root-not-catalog`, `trailer-size-missing`, `trailer-size-invalid`, `encrypted-unsupported` | Encrypted documents are reported, not decrypted. |
| Page tree | `pages-missing`, `page-tree-invalid`, `page-tree-cycle`, `pages-count-mismatch` | Every `/Pages` node's `/Count` is compared with its subtree leaf total. |
| Fonts | `font-subtype-invalid`, `descendant-font-missing`, `font-descriptor-missing`, `font-descriptor-missing-field`, `font-file-missing`, `font-field-missing`, `tounicode-missing` | Missing embedded programs are warnings for every subtype (non-embedded fonts are legal ISO 32000); missing `/ToUnicode` is also a warning. |
| Color spaces | `colorspace-invalid` | Names and array families are checked against the ISO 32000 color-space families, including resource dictionaries. |

## Limitations

- This is a structural screening validator, not an Arlington PDF Model implementation and not a PDF/A, PDF/UA, Factur-X/ZUGFeRD, or PAdES validator; those roadmap items remain open.
- Content-stream operators, rendering intent, ICC profiles, and layout semantics are not interpreted.
- Filters other than FlateDecode, ASCIIHexDecode, ASCII85Decode, and RunLengthDecode are not decoded (streams are still length-checked); the TIFF predictor is supported only at 8 bits per component.
- `/DecodeParms` references inside xref stream dictionaries are not resolved (direct dictionaries are supported); stream `/Length` references are resolved through materialised objects.
- Decoded streams are bounded (128 MiB cumulative per stream, across the whole filter chain); exceeding the bound is reported as a decode failure, not silently accepted.
