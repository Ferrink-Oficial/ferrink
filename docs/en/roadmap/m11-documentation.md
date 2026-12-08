# M11 — Documentation, examples and developer experience

**Goal:** enable users and contributors to understand, install, integrate, evaluate and operate the engine safely. Documentation is delivered alongside each feature, not only at the end of the project. The [validation contract](validation.md) also applies to this milestone.

## Terminology

**Engine** is the component that performs parsing, layout, pagination and PDF generation. **Library** is the reusable interface that exposes that engine to programs; **worker** is the process that receives jobs over the protocol. **CLI** and **SDK/binding** are usage interfaces. The project contains one engine exposed as a library and executable; one interface does not imply that the others are ready.

## Work and validation

- [ ] **Quick start:** installation, requirements and minimal usage example for the Rust library and worker; state what exists today, what is experimental and limits. **Micro:** verify commands and links; **macro:** run from scratch in a clean environment, produce a PDF and validate text/structure. A user must be able to repeat it without hidden variables.
- [ ] **Complete reference:** document functions, types, errors, options, lifecycle, thread safety, memory, formats, attributes and limits for each version. **Micro:** doctests and public item lints; **macro:** automated cross-validation between exported APIs and published references, with human review for semantics and examples.
- [ ] **Feature guides:** HTML/CSS, fonts, internationalization, tables, pagination, images, SVG, JavaScript, security, accessibility, PDF/A, output profiles and compatibility. Explain configuration, input, output, errors, constraints and relation to the reference. **Micro:** positive and negative cases associated with each feature; **macro:** runnable examples with PDF verification, linked to the coverage matrix. Do not document a future feature as implemented.
- [ ] **Languages:** for Rust, C, Python, JavaScript/TypeScript, Java, Go and .NET, maintain installation, minimal example, resource management, errors, concurrency and versions; add other integrations to the same standard. **Micro:** compile and test snippets and bindings; **macro:** run the same rendering and error tests in each clean environment of the CI matrix. Pages for integrations not yet delivered must clearly indicate planned status and not present fictional code as functional.
- [ ] **Operations and architecture:** worker contract, isolation, limits, diagnostics, fallback, monitoring, benchmarks, migration and release; diagrams and versioned decisions. **Micro:** validate schemas and examples; **macro:** run tutorials and simulate failure, migration and recovery in a test environment.
- [ ] **Documentation quality and accessibility:** search, navigation, clear language, copyable examples, links, versioning and font/fixture licenses; specify human languages actually offered. **Micro:** lint, links and build; **macro:** automated accessibility evaluation and human review of complete tasks.
- [ ] **Lifecycle:** every functional change updates documentation, examples, changelog and compatibility matrix in the same change set; CI fails on broken examples and unbuildable documentation. **Eval:** seed breakage in an example and reference to demonstrate the gate detects it; human review covers discrepancies automation does not detect.

**Completion:** all listed public features and languages have documentation and examples actually implemented, tested in CI, with traceable coverage; human review confirms guides and reference accurately describe behavior. Continuous updating remains mandatory after completion.
