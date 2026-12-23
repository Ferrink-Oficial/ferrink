# PDF/UA-1 candidate with three links

Run from the repository root with veraPDF 1.30.4, Poppler 25.03.0,
pypdf 7.3.1, pypdfium2 5.15.2 and Pillow 13.0.0.

```sh
cargo build --locked -p ferrink-cli
cargo test --locked -p ferrink-cli --test pdfua
python tests/ua_links.py target/debug/ferrink
python tests/ua_link_reports.py target/debug/ferrink "$(mktemp -d)"
target/debug/ferrink render tests/fixtures/profiles/ua-links.html --strict --deterministic --pdfa3b-candidate /usr/share/color/icc/ghostscript/srgb.icc -o /tmp/links-3b.pdf
python tests/profile_validation.py /tmp/links-3b.pdf --profile 3b --output "$(mktemp -d)/archive"
```

Fixture SHA-256 `6b70b92d332a41cee3d393c0ccc04094965c331bba0c7a2f76e2c6574a0e3078`.
The ordinary PDF (`d9e5aaf87f128c2fc920d9ee42134a4c90f4578ec682fe2c1a810b665951aedc`)
and separate PDF/A-3b control matched the base 728bafe0 byte for byte.
The archived 3b report covers those identical bytes with the Ghostscript
sRGB profile (SHA-256 `eddaf344b5edea13269e0d20055f335610e5e0b6e33e6e536f2701bc18c5f7d5`).

The UA candidate preserves Poppler word boxes, link rectangles and PDFium
pixels at 144 dpi. The checker follows reading order, language, MCIDs and
annotation references in both directions, verifies page labels VIII and IX,
and checks the forward and return destinations and the French HTTPS link.
The header, footer and decorative underline strokes remain outside body MCIDs.

The original and a pypdf rewrite passed 106 automated rules (429 checks).
Changing only the first Link role to Span in the same rewrite failed
ISO 14289-1:2014 clause 7.18.5 test 1. Reports record hashes and commands.
Temporary paths and timings vary.

Human review is open. Check the purpose and language of each label,
reading order, keyboard focus, activation and navigation with a screen
reader and keyboard for each document. Automated results cannot establish
those properties or certify accessibility.
