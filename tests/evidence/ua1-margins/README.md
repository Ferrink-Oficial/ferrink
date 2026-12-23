# Pagination artifact controls

Run from the repository root with veraPDF 1.30.4 on PATH, Poppler 25.03.0,
pypdf 7.3.1, pypdfium2 5.15.2 and Pillow 13.0.0. Use a fresh report directory.

```sh
cargo build --locked -p ferrink-cli
python tests/ua_margins.py target/debug/ferrink
python tests/ua_margin_reports.py target/debug/ferrink "$(mktemp -d)"
```

The three-page fixture repeats the first heading in a header. The tests distinguish
body text by source, check both directions of the structure mapping, language,
destinations and labels VIII–X, and compare Poppler word boxes and PDFium
144 dpi grayscale pixels with the ordinary PDF. The ordinary PDF SHA-256 was
`16cb312036e03c3713a96bf6172132ee9178024eb510e0e28b1a9aa4f202c8d4`
on both this branch and 4be91db8.

Each report records the PDF hash and veraPDF command. Temporary paths and
timings vary. Both the original candidate and the pypdf rewrite passed 106
rules (677 checks). Removing only the first header's marked-content delimiters
in the same rewrite failed ISO 14289-1:2014 clause 7.1 test 3.

These controls do not establish that a particular header is redundant.
Review each document with a screen reader and keyboard and validate it
externally. No human approval or certification is recorded here.
