# Arquitetura do Ferrink

[English](en/architecture.md) · **Português (Brasil)** · [Español](es/architecture.md)

## Estado atual

| Componente | Estado |
|---|---|
| Engine Rust | Pipeline Fundamentos, fatura, paginação e documentos reais (`parse`, `normalize`, `styles`, `layout`, `fragment`, `draw`, `pdf`) com encodings explícitos, fontes TrueType fixadas mais `@font-face` e cache por conteúdo, shaping com `harfrust`, mapas `/ToUnicode`, imagens PNG/JPEG (`/SMask`), SVG vetorial, cascata CSS com combinadores e seletores estruturais/de atributo, box model (`border-radius`, estilos de borda, `opacity`, `inline-block`), listas, multicolunas, tabelas fixas (`colspan`/`rowspan`, `caption`, `border-spacing`, repetição de `thead` e divisão de linhas altas), `orphans`/`widows`, `@page` A4/caixas de margem (`counter(page)`/`counter(pages)`), links internos/externos, `/Outlines`, `/Info`, diagnósticos em modo estrito e limites. O bidi RTL UAX #9 (`unicode-bidi`, shaping RTL via `harfrust`, `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl` e alinhamento à direita padrão para RTL) está implementado para a fixture `typography` sem modificações (PR `#31`). Sobrescritas CSS `unicode-bidi`, propriedades lógicas de caixa, flexbox/grid e scripts além do subconjunto inline opcional seguem planejados para M8. |
| Biblioteca, CLI e worker | `ferrink` expõe a fachada pública enxuta em Rust (`render_html`, `Engine::builder`, `CompatibilityMode::{Strict, Compatible}`, `LayoutReport`, `validate_pdf`, `coverage_matrix`) e a CLI `ferrink` (`render`, `inspect`, `validate`, `coverage`). `render-core` executa o pipeline interno (liberando representações intermediárias entre etapas em `Engine::render` e retendo-as apenas em `Engine::render_debug`). `pdf-worker` suporta `--native`, `--job-protocol` (recuperação por job sem queda), `--profile-protocol` e `--delegate`. Os crates mantêm `publish = false` antes da `v0.1`. |
| Qualidade e documentação | Benchmark Python, catálogo real versionado ([tests/corpus/real/catalog.json](../tests/corpus/real/catalog.json)), CI, gate nativo em dois leitores (`pypdf` + `pypdfium2`), gates diferenciais contra WeasyPrint (`tests/fidelity/invoice.py`, `tests/table_fidelity.py`, `tests/real_document_validation.py`), [matriz de compatibilidade](compatibility.md) e guias estão no repositório. A comparação de desempenho com carga controlada segue em aberto. |
| Integrações públicas | Publicação em registros (`crates.io` sob `Apache-2.0`), alvo WebAssembly, ABI C, bindings e clientes HTTP do Ferrink SDK, serviço Ferrink Cloud e site versionado (`ferrink.dev` / `ferrink.rs`) estão planejados. |

O worker também oferece o protocolo de sessão (`--session`), cancelamento cooperativo, isolamento por tenant, métricas operacionais, modo determinístico (subsetting TrueType em Rust puro e ordenação canônica de PDF), redação de logs LGPD/GDPR e sandbox do sistema; veja o [guia de resiliência](resilience-production.md) e `tests/resilience_validation.py`.

Consulte o [guia de uso](usage.md), o [protocolo atual](worker-protocol.md), o [benchmark](benchmark.md) e os [gates configurados](quality.md) para reproduzir o que existe hoje.

## Arquitetura alvo

A engine é compartilhada pela biblioteca local e pelo serviço. O benchmark permanece um consumidor independente. As fronteiras e os fluxos abaixo são decisões de projeto, com implementação e homologação regidas pelo [roadmap](roadmap.md).

```mermaid
flowchart LR
    Entrada["HTML, CSS e recursos"] --> DOM["Parsing e DOM"]
    DOM --> Estilos["Cascata e estilos computados"]
    Estilos --> Caixas["Árvore de caixas e medição de texto"]
    Caixas --> Paginacao["Fragmentos de página"]
    Paginacao --> Desenho["Operações de desenho e estrutura lógica"]
    Desenho --> PDF["Emissão PDF"]
    Sessao["Contexto de renderização"] -.-> DOM
    Sessao -.-> Estilos
    Sessao -.-> Caixas
    Sessao -.-> Paginacao
    Sessao -.-> PDF
```

```mermaid
flowchart LR
    Rust["Aplicativo Rust"] --> Fachada["Biblioteca Rust"]
    Local["Aplicativos C, Python, Node, Java, Go e .NET"] --> FFI["ABI C ou adaptador nativo"]
    FFI --> Fachada
    CLI["CLI local"] --> Fachada
    Bench["Benchmark"] --> Worker["Worker de processo"]
    Worker --> Fachada
    SDK["SDK HTTP ou integração direta"] --> API["API de jobs"]
    API --> Estado["PostgreSQL e outbox"]
    API --> Objetos["Objetos imutáveis"]
    Estado --> Fila["Fila por referência"]
    Fila --> Supervisor["Executor e supervisor"]
    Supervisor --> Isolado["Ambiente efêmero de renderização sem credenciais"]
    Isolado --> Fachada
    Supervisor --> Objetos
    Supervisor --> Estado
    Fachada --> Engine["Engine Rust"]
```

## Primeiro caminho nativo

Aceitar o HTML e o CSS necessários para a fatura, a tabela de 240 linhas e a tabela de 1.200 linhas. Registrar seleção, cascata, herança de fontes e configuração de página na matriz de cobertura. A fatura protege o caminho curto e o uso de memória. As tabelas exercitam medição e fragmentação de documentos longos. Executar o candidato pelo protocolo atual e comparar PDFs completos com as referências sob as mesmas condições. Instrumentar parsing e estilos, texto, layout, paginação e emissão. O [benchmark inicial](../bench/baseline/README.md) registra as medições das referências.

## Decisões

| Registro | Decisão |
|---|---|
| [ADR 001](pt-BR/architecture/001-monorepo.md) | Monorepo, fronteiras de dependência e responsáveis |
| [ADR 002](pt-BR/architecture/002-engine-and-local-interfaces.md) | Pipeline, biblioteca Rust, CLI, worker, ABI e bindings |
| [ADR 003](pt-BR/architecture/003-service-and-sdks.md) | Serviço, SDKs HTTP, execução distribuída e Azure |
| [ADR 004](pt-BR/architecture/004-distribution.md) | Pacotes, compatibilidade, releases e governança |
| [ADR 005](pt-BR/architecture/005-documentation-and-evidence.md) | Documentação, validação e sequência por marco |
