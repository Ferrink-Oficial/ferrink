# PDF/UA-1 text candidate

ISO 14289-1:2014 was selected because the existing source inventory and pinned ua1 validator provide a reproducible starting point. No jurisdiction or legal determination is implied.

```sh
cargo build --locked -p ferrink-cli
python tests/ua_candidate.py target/debug/ferrink
python tests/ua_reports.py target/debug/ferrink /tmp/ua1-new
```

Use the project Python requirements, Poppler and veraPDF 1.30.4 on PATH. Fixture SHA-256 is 358a4c08e4312d9c2c3c432e9613269f2724d146c69860bd1b1eb643cae6f381. Each directory contains original XML and a summary with the PDF hash. The two-page English/French example passed 106 automated rules. Removing Marked failed 6.2 test 1. Removing DisplayDocTitle failed 7.1 test 10. Poppler word boxes matched normal output within 0.01 pt and PDFium RGB pixels matched at 72 dpi. The test checks source roles and both directions of the marked-content mapping.

The strict text subset checks non-whitespace glyph text in source order. It rejects heading skips, non-text paint, generated margin content, ARIA and role overrides. Language syntax checks are limited to two or three ASCII letters followed by optional alphanumeric subtags, up to 63 bytes overall. They do not verify the language of the prose. Neither visual placement nor actual assistive reading order can be established by these checks alone.

Human review remains open for screen-reader order, language switching, keyboard navigation, heading meaning, visible content and accessibility. Figures and alternatives, links, lists, table associations, artifacts, full Matterhorn review and PDF/UA-2 remain outside this candidate.

Visibility restriction after review: only black text on an unpainted white page is accepted. The reference baseline must be on the page. This is a conservative check, not proof of visibility, contrast, reading order or meaning. Each output needs independent validation and human review with a screen reader and keyboard. The candidate fixture still hashes to 2abb3914b35ece36a6edeb252b0548fe5294bde3f3343fd3f426edf1a3d9bc3f, with the same 106 passing veraPDF rules and both negative controls failing as recorded.

This candidate now requires at least 6 pt, a conservative implementation boundary rather than a PDF/UA requirement. It bounds logical advances and line bands and rejects their overlap. It does not measure glyph outlines, prove visible raster coverage or replace human review.

Each block must have a glyph with a nonempty font bounding box associated with non-control, non-default-ignorable content. A font box does not establish actual raster coverage, complete extraction or legibility. Manual review remains necessary.
