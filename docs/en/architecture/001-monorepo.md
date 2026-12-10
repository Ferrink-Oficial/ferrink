# ADR 001 · Repository organization

**English** · [Português (Brasil)](../../pt-BR/architecture/001-monorepo.md) · [Español](../../es/architecture/001-monorepo.md)

**Status:** architecture decision. Add new directories as their components are implemented.

## Background and decision

Implementation, contracts, corpus and documentation evolve together. A **monorepo** lets reviewers assess changes end to end in the same PR. Distribute artifacts separately. Keep the Cargo workspace and its lockfile for Rust code. Each ecosystem maintains its applicable tools, manifests and lockfiles.

| Area | Location | Responsibility |
|---|---|---|
| Rust core and executables | `crates/` | Engine, public facade, C ABI, CLI, protocol and service Rust components as they grow |
| Local Integrations | `bindings/<language>/` | Idiomatic adaptation, native packaging and examples |
| Remote Integrations | `sdks/<language>/` | HTTP clients, packaging and examples |
| Transport | `contracts/` | OpenAPI and planned protocol schemas, contract fixtures and compatibility rules |
| Infrastructure | `infra/` | Reference local deployment, Azure deployment and operational configuration |
| Validation | `bench/`, `tests/`, `bench/baseline/` | Corpus, references, comparison tools and historical evidence |
| Documentation | `docs/` | Guides, decisions, policies and roadmap |

The core depends on parsing libraries, text, layout and emission. The Rust facade depends on the core. The CLI depends on the facade; the worker currently depends on the internal engine. Planned bindings may depend on the facade or ABI. SDKs depend only on the HTTP contract. Service and infrastructure may depend on the contracts and the worker. The benchmark treats engines as systems under test. Use internal modules to separate engine steps and create crates when a public boundary, dependency policy, or separate distribution requires one.

When an area gains maintainers, assign reviewers by path. Changes in contract require review of those responsible for the interface and the affected consumers. CI can select tasks by area, with engine changes, contracts or packaging invalidating all relevant consumers.

The current Rust workspace places the `ferrink` facade in `crates/core`, its existing internal `render-core` implementation in `crates/core/engine`, the `ferrink-cli` package in `crates/cli`, and `ferrink-worker` in `crates/worker` (retaining the `pdf-worker` executable). Filesystem aliases preserve the previous benchmark, corpus, WPT, automation, baseline, and site paths; `python -m pdfbench` remains available alongside `python -m bench`. These legacy aliases are symbolic links and require checkout support for symlinks; canonical paths work without them.

## Alternatives and consequences

Separate repositories would give autonomy of access and publication from the beginning, with the cost of synchronizing PRs, fixtures and versions between teams. Reevaluate the division when there are independent maintainers, permissions or launch cycles and the contract between the parties can be tested from published artifacts. Any new repository shall consume versioned contracts and execute the same compatibility matrix.

Reference: [Workspaces in the Cargo Book](https://doc.rust-lang.org/stable/cargo/reference/workspaces.html).
