# ADR 001 · Organização do código

[English](../../en/architecture/001-monorepo.md) · **Português (Brasil)** · [Español](../../es/architecture/001-monorepo.md)

**Estado:** decisão de arquitetura. Os diretórios novos entram conforme os componentes forem implementados.

## Contexto e decisão

Implementação, contratos, corpus e documentação evoluem juntos. Um **monorepo** permite revisar uma mudança de ponta a ponta no mesmo PR, com artefatos distribuídos separadamente. Conservar o workspace Cargo e seu lockfile para o código Rust. Cada ecossistema mantém suas ferramentas, manifestos e lockfiles aplicáveis.

| Área | Localização | Responsabilidade |
|---|---|---|
| Núcleo Rust e executáveis | `crates/` | Engine, fachada pública, ABI C, CLI, protocolo e componentes Rust do serviço conforme crescerem |
| Integrações locais | `bindings/<linguagem>/` | Adaptação idiomática, empacotamento nativo e exemplos |
| Integrações remotas | `sdks/<linguagem>/` | Clientes HTTP, empacotamento e exemplos |
| Transporte | `contracts/` | OpenAPI e esquemas de protocolo planejados, fixtures de contrato e regras de compatibilidade |
| Infraestrutura | `infra/` | Execução local de referência, implantação Azure e configuração operacional |
| Validação | `bench/`, `tests/`, `bench/baseline/` | Corpus, referências, ferramentas de comparação e evidências históricas |
| Documentação | `docs/` | Guias, decisões, políticas e roadmap |

O núcleo depende de bibliotecas de parsing, texto, layout e emissão. A fachada Rust depende do núcleo. A CLI depende da fachada; o worker depende atualmente da engine interna. Bindings planejados podem depender da fachada ou da ABI. Os SDKs dependem apenas do contrato HTTP. Serviço e infraestrutura podem depender dos contratos e do worker. O benchmark trata motores como sistemas sob teste. Usar módulos internos para separar as etapas da engine e criar crates quando houver fronteira pública, política de dependências ou necessidade de distribuição própria.

Quando uma área ganhar mantenedores, atribuir revisão pelo caminho. Mudanças de contrato exigem revisão dos responsáveis pela interface e dos consumidores afetados. CI pode selecionar tarefas por área, com mudanças de engine, contratos ou empacotamento invalidando todos os consumidores pertinentes.

O workspace Rust atual coloca a fachada `ferrink` em `crates/core`, a implementação interna existente `render-core` em `crates/core/engine`, o pacote `ferrink-cli` em `crates/cli` e `ferrink-worker` em `crates/worker` (mantendo o executável `pdf-worker`). Aliases de arquivos preservam os caminhos anteriores de benchmark, corpus, WPT, automação, baseline e site; `python -m pdfbench` continua disponível junto a `python -m bench`. Esses aliases legados são links simbólicos e exigem suporte a symlinks no checkout; os caminhos canônicos funcionam sem eles.

## Alternativas e consequências

Repositórios separados dariam autonomia de acesso e publicação desde o início, com custo de sincronizar PRs, fixtures e versões entre equipes. Reavaliar a divisão quando houver mantenedores, permissões ou ciclos de lançamento independentes e o contrato entre as partes puder ser testado a partir de artefatos publicados. Um eventual repositório novo deverá consumir contratos versionados e executar a mesma matriz de compatibilidade.

Referência: [workspaces no Cargo Book](https://doc.rust-lang.org/stable/cargo/reference/workspaces.html).
