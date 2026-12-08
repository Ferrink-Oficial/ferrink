# ADR 004 · Distribution and lifecycle

**English** · [Português (Brasil)](../../pt-BR/architecture/004-distribution.md) · [Español](../../es/architecture/004-distribution.md)

**Status:** target release policy. The project is intended to be open source. The license remains to be selected.

## Decision

Publish by surface, from identifiable commits and immutable artifacts. Expose the engine version and the features compiled into the build. Use surface tags in `<surface>/v<version>` format and changelog by artifact family. Apply SemVer to the declared public APIs and explicitly mark experimental stability before 1.0. Version the ABI and protocols as separate contracts and publish a compatibility matrix.

| Area | Release policy |
|---|---|
| Engine, Rust facade, and ABI | An identifiable version of the engine by build. An incompatible ABI change requires a new ABI major version, identified in the header and at load time. |
| Local Bindings | Coordinate release with the embedded or supported engine version. Identify the binding and engine version in diagnostic output. Check ABI before using libraries loaded separately. |
| CLI, worker and images | Distribute binary, checksums and images by digest. Document engine and protocols included. The current local protocol has separate contract from the HTTP API. |
| Service and HTTP SDKs | Version clients separately, with tested API version range. Use new major version of the API for incompatible changes. During migration, publish the migration window and criteria for retiring the earlier version. |
| Documentation | Associate manual and reference to published versions. Visible identification of development content. |

Prior to open publication, maintainers define license, third party notices, owners, contribution policy and private security channel. Before packing native binaries, review the compatibility of licenses and distribution obligations for bundled libraries, fonts, and fixtures. Before launching each pack family, integration maintainers verify package names and registries, least-privilege credentials, versions of toolchain and runtimes, and matrix of platforms and architectures. Linux, Windows and macOS are roadmap targets. The published matrix lists only reproduced combinations. Crates, wheels, npm, Maven, Go, NuGet modules, C files and images follow the native distribution described in the corresponding ADRs.

Build in CI with versioned fonts, assets, and dependencies. Validate installation from packaged artifacts, including native loading, minimal example and error test. For each release artifact, record hash, SBOM and provenance. Sign binaries, libraries and release images. Identify images by published digest. The publication depends on the pipeline and the identities enabled. Maintain artifacts of the latest approved version. For service, test update and rollback while keeping reading existing jobs, and promote engine by template in shadow and canary mode as [quality](../quality.md).

## Alternatives and consequences

A unique version for all packages would facilitate the identification of a batch, with unnecessary relaunches of remote clients. Surface versions require matrix and cross-testing, but allow local corrections. Reference: [Semantic Versioning 2.0.0](https://semver.org/).
