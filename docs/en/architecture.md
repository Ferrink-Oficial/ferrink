# Engine and service architecture

The repository contains the reference benchmark and Rust workspace. `render-core` defines the persistent rendering call and PDF type. `pdf-worker` implements transport, with a delegated mode and a simple-text native prototype. The prototype does not yet support CSS or the corpus documents. The native engine should preserve the protocol and may add byte inputs and an asset resolver when it needs to work without direct filesystem access.

## First native path

1. Accept the HTML/CSS subset needed for an invoice and the 240- and 1,200-row tables. Record feature coverage, including CSS selection, computed styles, page configuration and font inheritance.
2. Use `html5ever` for HTML and `cssparser` for CSS syntax. Initially retain Pango and the fonts pinned in the reference to measure the effect of layout and pagination.
3. Separate computed styles, boxes, page fragments and drawing operations. Measure table rows with resolved widths and reuse the result during fragmentation. Preserve state for the next row, headers, cells crossing page breaks and passes required by global counters.
4. Evaluate `krilla` for PDF emission with embedded fonts, character maps and links. Evaluate Rust SVG and text libraries when coverage and profiling justify them.
5. Run the candidate through the current protocol and measure the entire PDF. Instrument HTML/CSS, text, layout, pagination and emission to locate costs.

The [initial benchmark](../../baseline/README.md) measures invoices, tables, images and mixed workloads. The invoice protects the short path and memory. Long tables check whether the new algorithm reduces pagination work. Every new feature needs a reference document and a case near a page break when fragmentation may affect it.

## Azure service

The API persists immutable HTML and assets in Blob Storage and sends jobs to a queue. The contract associates a template version with an approved engine and versions of fonts and assets. Rust, WeasyPrint and Chromium workers can share the contract and storage. The queue can separate short and long jobs when end-to-end measurements show contention.

The worker saves PDFs with conditional writes under a key for each customer and job, records the immutable specification and acknowledges the message after publication. A retry reuses an existing PDF only when the specification matches. Compatibility detection must identify unsupported features, and the contract decides whether another engine can be used. For customer HTML, workers must enforce input, CPU, memory and time limits and resolve resources only within a job-authorized set.

For approved HTML/CSS, the service can promote Rust after cost and fidelity gates. WeasyPrint covers approved paged-CSS templates. Chromium handles templates requiring JavaScript or browser printing. The execution model can scale to zero on Container Apps using managed identity for Blob Storage and queue access.

[Worker protocol](worker-protocol.md) · [Quality and release](../quality.md) (Portuguese)
