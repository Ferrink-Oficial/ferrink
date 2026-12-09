# ADR 005 · Documentation, evidence, and delivery order

**English** · [Português (Brasil)](../../pt-BR/architecture/005-documentation-and-evidence.md) · [Español](../../es/architecture/005-documentation-and-evidence.md)

**Status:** target process, introduced alongside each feature.

## Decision

Keep Markdown in the monorepo. Use English as the editorial source and default language for code, tooling, and contributor materials. Publish documentation in English, Brazilian Portuguese, and Spanish. Update all affected editions in the same PR. Preserve the original language of test fixtures and historical benchmark artifacts.

Build the static documentation portal with Docusaurus in the monorepo. Use its locale switcher, navigation, and versioned documentation. Start with development docs and keep one snapshot for each supported release line after the first publication. Build all three locales in GitHub Actions and deploy the static output to GitHub Pages once the public repository and deployment environment are configured. The rendering service deploys independently.

Keep the GitHub-readable source layout in `docs/en/`, `docs/` (and `docs/pt-BR/`), and `docs/es/`, tracked in `docs/TRANSLATIONS.md`. The website build stages pages with matching document IDs into Docusaurus's default content directory and `i18n/<locale>/docusaurus-plugin-content-docs/current/`. Strip the repository language-link rows from staged pages and use the locale switcher. Preserve each locale's internal links and let Docusaurus resolve them within each release snapshot.

Generate the Rust reference with `rustdoc` and the HTTP reference from the release's OpenAPI specification. Publish both alongside the matching manual. Each release publishes the reference bundle and checksums with its release artifacts. Every Pages deployment assembles all supported versions from those bundles and fails if a manifest entry is missing or its hash differs. SDK guides use examples from their packages and run them in CI. Search must distinguish locales and versions. Select and verify the search index when building the portal.

| Section | Content |
|---|---|
| Getting started | Installation by interface, minimal PDF example, requirements, and version limits |
| Guides | Paginated documents, fonts, resources, diagnostics, profiles, and runnable examples |
| Reference | Types, formats, errors, memory ownership, concurrency, versions, and platform support |
| Operations and contribution | Protocol, configuration, migration, security, observability, architecture, roadmap, and evidence reproduction |

Each change to public behavior updates affected reference pages, guides, examples, changelog entries, and coverage in the same PR. Mark future interfaces as planned. Run published examples in clean environments and verify the PDF output. CI checks links, site builds, reference generation, and examples. Verify the gates can fail on deliberately broken input and assess accessibility as required by [documentation and experience](../roadmap/documentation-experience.md).

## Implementation and acceptance by milestone

| Milestone | Deliverables and evidence |
|---|---|
| [Foundations, invoice and pagination](../roadmap/foundations-invoice-pagination.md) | Build the native path for text, layout, invoices, and long tables. Cover positive, negative, boundary, and pagination regression cases. Verify structure, text, and raster output with independent readers. |
| [documents and performance](../roadmap/documents-performance-production-pdf.md) | Expand document support and benchmark candidates with demonstrated fidelity. Keep failures in the denominator and use dedicated infrastructure for the cost and latency gate. |
| [resilience and production](../roadmap/documents-performance-production-pdf.md#resilience-and-production) | Apply limits from the foundations. Validate isolation, blocked resources, protocol, operations, job state, and recovery under failure. |
| [PDF profiles–advanced publishing](../roadmap.md#milestones-and-detailed-specifications) | Validate PDF profiles, web platform features, and advanced publishing against their matrices. Cover print readiness in web compatibility and interactions with fragmentation and PDF semantics. |
| [distributed scale and evolution](../roadmap/web-publishing-ecosystem.md#distributed-scale-and-evolution) | Verify portability, ABI, bindings, SDKs, and upgrades. Run shared fixtures after installation in clean environments and cover errors, concurrency, and ownership. Exercise open-loop load, duplicates, lost leases, cancellation races, and recovery. |
| [documentation and experience](../roadmap/documentation-experience.md) | Deliver documentation alongside each interface. distributed scale and evolution closes after documentation and experience. |

The table groups work by technical dependency. real-document capabilities's full typography fixture depends on bidirectional layout from web compatibility. performance and scale's JavaScript population depends on web compatibility's runtime. PDF profiles through documentation can run in parallel when their prerequisites are ready.

Each matrix defines versions, configuration, cases, and evidence. The [roadmap criteria](../roadmap/validation.md) govern fidelity, performance, and completion. The [benchmark](../benchmark.md) and [quality gates](../quality.md) describe the current tooling.

## Alternatives and consequences

Playwright uses Docusaurus to organize documentation for its Node.js, Python, Java, and .NET SDKs. React Native uses it to maintain release snapshots. Kubernetes uses Hugo and Docsy for localized documentation, with its own tooling for generated reference. Starlight provides localization and offers versioning through integrations. Docusaurus covers both needs in one generator. Translators still maintain three editions, and every supported release line adds a snapshot to build and test.

Keeping the portal in the monorepo lets reviewers check code, examples, and docs from one revision. GitHub Pages hosts the static build. Hosting does not define the source format or place dependencies on the rendering infrastructure.

References: [Docusaurus localization](https://docusaurus.io/docs/i18n/introduction), [versioning](https://docusaurus.io/docs/versioning), [GitHub Pages with Actions](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages), [Playwright](https://github.com/microsoft/playwright.dev/blob/main/README.md), [React Native](https://github.com/react/react-native-website/blob/main/README.md), [Kubernetes](https://github.com/kubernetes/website), [Starlight](https://starlight.astro.build/resources/plugins/).
