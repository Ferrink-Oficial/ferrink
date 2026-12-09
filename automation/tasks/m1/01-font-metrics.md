# M1.1 — Real text width measurement

Objective: replace the fixed-byte-count wrapping in the existing native path with reproducible measurements of actual font glyph advances, preserving the documented limitations. Do not use the experimental 50-character limit as a final solution.

Acceptance: text uses the available width and reproducible font metrics; oversized words and sequences make progress without losing or duplicating content; add boundary tests for wide and narrow glyphs, spaces and accented text; independently validate the output PDF; document font, extraction and Unicode limitations. Do not declare M1 complete or claim full Unicode and shaping support. Preserve the worker protocol. Consult docs/en/roadmap/foundations-invoice-pagination.md and docs/en/roadmap/validation.md.
