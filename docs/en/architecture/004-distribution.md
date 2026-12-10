# ADR 004 · Distribution and lifecycle

**English** · [Português (Brasil)](../../pt-BR/architecture/004-distribution.md) · [Español](../../es/architecture/004-distribution.md)

**Status:** target release policy for **Ferrink** (*Ferrum + Ink* — *"The open-source document engine, built in Rust"*). The project is intended to be open source under the **`Apache-2.0`** license, targeting the `github.com/ferrink` organization, the `ferrink` crate and CLI namespaces, and the `ferrink.dev` / `ferrink.rs` domains.

## Decision

Publish by surface, from identifiable commits and immutable artifacts. Expose the engine version and the features compiled into the build. Use surface tags in `<surface>/v<version>` format and changelog by artifact family. Apply SemVer to the declared public APIs and explicitly mark experimental stability before 1.0. Version the ABI and protocols as separate contracts and publish a compatibility matrix.

| Area | Release policy |
|---|---|
| Engine, Rust facade, and ABI | Published public Rust facade crate `ferrink` (backed internally by `render-core`) with an identifiable engine version by build. An incompatible ABI change requires a new ABI major version, identified in the header and at load time. |
| Local Bindings (`Ferrink SDK`) | Coordinate release with the embedded or supported engine version. Identify the binding and engine version in diagnostic output. Check ABI before using libraries loaded separately. |
| CLI (`ferrink`), worker and images | Distribute `ferrink` CLI (`render`, `validate`, `inspect`, and post-consolidation `merge`), `pdf-worker` binary, checksums and images by digest. Document engine and protocols included. The current local protocol has separate contract from the HTTP API. |
| Service (`Ferrink Cloud`) and HTTP SDKs | Version clients separately, with tested API version range. Use new major version of the API for incompatible changes. During migration, publish the migration window and criteria for retiring the earlier version. |
| Benchmarks, QA and Ecosystem | Maintain **Ferrink Bench** (`pdfbench`) and **Ferrink QA** conformance reports tied to exact engine hashes; commercial/visual extensions (**Ferrink Studio**, **Ferrink Enterprise**) remain separate planned product surfaces outside the `Apache-2.0` core contract. |
| Documentation | Associate manual and reference to published versions on `ferrink.dev` / `ferrink.rs`. Visible identification of development content. |

Prior to open publication, maintainers ship the root `Apache-2.0` `LICENSE`, `NOTICE` (covering bundled fonts, WPT fixtures, and third-party attributions), owners, contribution policy (`CONTRIBUTING.md`), and private security channel (`SECURITY.md`). Before packing native or WebAssembly binaries, review the compatibility of licenses and distribution obligations for bundled libraries, fonts, and fixtures against `Apache-2.0`. Before launching each pack family, integration maintainers verify package names and registries, least-privilege credentials, versions of toolchain and runtimes, and matrix of platforms and architectures. Linux, Windows, macOS, and WebAssembly (`wasm32` / WASI) are roadmap targets. The published matrix lists only reproduced combinations. Crates, WASM packages, wheels, npm, Maven, Go, NuGet modules, C files and images follow the native distribution described in the corresponding ADRs.

Build in CI with versioned fonts, assets, and dependencies. Validate installation from packaged artifacts, including native loading, minimal example and error test. For each release artifact, record hash, SBOM and provenance. Sign binaries, libraries and release images. Identify images by published digest. The publication depends on the pipeline and the identities enabled. Maintain artifacts of the latest approved version. For service, test update and rollback while keeping reading existing jobs, and promote engine by template in shadow and canary mode as [quality](../quality.md).

## Alternatives and consequences

A unique version for all packages would facilitate the identification of a batch, with unnecessary relaunches of remote clients. Surface versions require matrix and cross-testing, but allow local corrections. Reference: [Semantic Versioning 2.0.0](https://semver.org/).
