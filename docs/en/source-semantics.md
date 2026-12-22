# Source semantics inventory

The internal `render_core::semantics::source_semantics` function accepts a bounded `ParsedDom` produced by `parse::parse_input`. It returns an HTML source-order tree with candidate PDF roles, inherited `lang`, text and image `alt`. Missing and empty image alternatives remain distinct. The inventory excludes head, script, style and template content and ignores whitespace-only text nodes.

This is groundwork for [M7](roadmap/documents-performance-production-pdf.md#specialized-pdf), not a tagged PDF feature or a PDF/UA validator. It does not compute CSS visibility, ARIA semantics, generated content, table associations, pagination or the final reading order. It does not modify PDF output; it cannot establish accessibility or conformance. The mapping is provisional and does not itself emit `/StructTreeRoot`, marked content, or annotations. PDF/UA-1 and PDF/UA-2, automated validation and human assistive-technology review remain open.

The executable examples and regression cases are in `crates/core/engine/tests/source_semantics.rs`; run `cargo test -p render-core --test source_semantics`.
