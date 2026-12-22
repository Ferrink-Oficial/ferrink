# PDF/A-3b candidate evidence

ISO 19005-3:2012 level B was selected because the project already has an RGB output intent, a hybrid XML example and a pinned 3b validator. No jurisdiction or fiscal approval is inferred. These results cover the three-page text and link fixture only. XML attachments, other PDF/A variants, PDF/UA, fiscal schema checks and specialist review remain open.

Run from the repository root with veraPDF CLI 1.30.4 on PATH and the Python test requirements installed. The Debian icc-profiles-free sRGB.icc SHA-256 is `2a92d4bae450b76d8b0aa42193df974d75f62738ecebf74f01c5e75b12a95796`. The profile is supplied externally.

```sh
cargo build --locked -p ferrink-cli
python tests/archive_candidate.py target/debug/ferrink /usr/share/color/icc/sRGB.icc
python tests/archive_reports.py target/debug/ferrink /usr/share/color/icc/sRGB.icc /tmp/new-archive-reports
```

Both dated and deterministic outputs passed 146 rules. Changing only the identification part failed 6.6.4 test 2. Clearing the link print flag failed 6.3.2 test 2. Each directory contains original validator XML and a summary with the PDF hash. Temporary input paths and report timings vary. Poppler and PDFium agreed on extracted words. Word boxes differed by less than 0.01 pt from ordinary output and PDFium RGB pixels matched at 72 dpi.
