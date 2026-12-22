# ISO 32000 structural conformance

**English** · [Português (Brasil)](../iso32000-conformance.md) · [Español](../es/iso32000-conformance.md)

This guide describes the M7 validator: a dependency-free structural validator for PDF file structure, implemented in `render-core` (`pdf_structure::validate_pdf_iso32000`), exposed through the `ferrink` facade (`ferrink::validate_pdf_iso32000`) and the CLI (`ferrink validate --iso32000`). A passing report means no error-severity findings were detected by the checks below. It does **not** establish full ISO 32000 conformance (the complete clause-by-clause Arlington PDF Model matrix remains future work), PDF/A or PDF/UA conformance, or correctness of content-stream operators and layout semantics.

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

## ISO 32000-1:2008 / ISO 32000-2:2020

Numbers refer to both editions. Links point to PDF 2.0 corrections. The object cap and encryption support are implementation limits. Font embedding and Unicode mapping warnings are advisory.

| Clauses | Findings |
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

Xref streams require direct `/Filter` and `/DecodeParms` values. Arrays pair by position and accept `null` for default parameters. Indirect parameters trigger `xref-stream-invalid` before decoding (§7.5.8.2, [#246](https://github.com/pdf-association/pdf-issues/issues/246)). The validator rejects nested references and requires integers for `/Predictor`, `/Colors`, `/BitsPerComponent`, `/Columns`.

### [Arlington PDF Model](https://github.com/pdf-association/arlington-pdf-model/tree/0983c7dd39f2c7ac82f43c1f492b62187a241384/tsv)

The gate applies 32 unconditional required rows from eight tables to PDF 1.7 output under both models. It checks presence, types, reference constraints, inherited page attributes and selected values. The JSON records object counts per table. Removing `/MediaBox` or `/Resources` must fail. Conditional keys, other tables, untested errata and PDF 2.0 emission remain outside this evidence.

## Limitations

- This is a structural screening validator, not an Arlington PDF Model implementation and not a PDF/A, PDF/UA, Factur-X/ZUGFeRD, or PAdES validator; those roadmap items remain open.
- Content-stream operators, rendering intent, ICC profiles, and layout semantics are not interpreted.
- Filters other than FlateDecode, ASCIIHexDecode, ASCII85Decode, and RunLengthDecode are not decoded (streams are still length-checked); the TIFF predictor is supported only at 8 bits per component.
- Decoded streams are bounded (128 MiB cumulative per stream, across the whole filter chain); exceeding the bound is reported as a decode failure, not silently accepted.

## Independent profile checks

With veraPDF CLI 1.30.4 on PATH, use a new output directory per run. The untagged fixture is a negative control. On 696ece8 it failed two PDF/A-3b rules and five PDF/UA-1 rules. The command returns nonzero on any failure or execution error. Inspect report.json, XML and logs. Select a single profile with --profile 3b or --profile ua1. Automated checks leave expert review, assistive technology and fiscal validation pending.

```bash
cargo run --locked -p ferrink-cli -- render tests/fixtures/profiles/basic.html -o basic.pdf --deterministic
python tests/profile_validation.py basic.pdf --output runs/profiles/basic
```
