# Ferrink

**Engine open source de documentos construída em Rust** (*Ferrum + Ink*, `Apache-2.0`). Workspace de desenvolvimento do motor Rust `HTML/CSS → PDF`, do crate público e CLI `ferrink` (`render`, `inspect`, `validate`, `coverage`) e do laboratório de avaliação **Ferrink Bench** (`pdfbench`), usando WeasyPrint e Chromium como referências para medir fidelidade, latência, vazão, CPU, memória e custo estimado. Os crates permanecem com `publish = false` antes do lançamento `v0.1`, e subcomandos de manipulação de PDFs externos como `ferrink merge` seguem planejados para o horizonte pós-consolidação.

**Estado atual:** o renderizador nativo implementa os fundamentos, fatura, paginação e recursos para documentos reais com pipeline modular de 8 etapas, encodings explícitos, fontes TrueType incorporadas além de `@font-face` e cache endereçado por conteúdo, shaping OpenType (`harfrust`), quebra de linha UAX #14, mapas `/ToUnicode`, imagens PNG/JPEG (alfa `/SMask`), SVG vetorial, cascata CSS com combinadores/seletores de atributo e estruturais, box model (`border-radius`, estilos de borda, `opacity`, `display: inline-block`), listas (`ul`/`ol`/`dl`), multicolunas, tabelas fixas (`colspan`/`rowspan`, `caption`, `border-spacing`, repetição de `thead`), `orphans`/`widows`, `@page` com caixas de margem (`counter(page)`/`counter(pages)`), links internos/externos, marcadores `/Outlines`, metadados `/Info`, triagem estrutural ISO 32000 (`ferrink validate --iso32000`), diagnósticos em modo estrito, limites explícitos e negação de recursos externos por padrão. O motor nativo renderiza as fixtures (`invoice`, tabelas longas, `images`, `svg`, `contract`, `page-breaks`, `table-spans`, `columns`, `labels`, `typography_ltr`, `typography`) e o catálogo versionado ([tests/corpus/real/catalog.json](../../tests/corpus/real/catalog.json)) com verificação em dois leitores e frente ao WeasyPrint (`tests/fidelity/invoice.py`, `tests/table_fidelity.py`, `tests/real_document_validation.py`; veja a [matriz de compatibilidade](../compatibility.md)). O bidi RTL básico UAX #9 (`unicode-bidi`, shaping RTL via `harfrust`, `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl` e alinhamento à direita padrão para RTL) está implementado para a fixture `typography` sem modificações; sobrescritas CSS `unicode-bidi`, propriedades lógicas de caixa (`margin-inline`, `padding-inline`, `border-inline`), e scripts além do subconjunto inline opcional seguem planejados para M8. Flexbox e Grid têm suporte parcial, incluindo flex em coluna e linhas com quebra e Grid estático de trilhas iguais. Propriedades customizadas e `var()` são limitadas a `color`, `font-size`, `width` e `margin-left` em regras comuns e estilos inline. `:root` permite definir tokens e transmitir cor e tamanho de fonte. Consulte as restrições na matriz de compatibilidade. O [baseline nativo intermediário](../../bench/baseline/static-native/README.md) é um diagnóstico histórico em VM compartilhada, anterior ao subsetting de fontes. Ele não demonstra vantagem de desempenho, e o gate M5 em runner dedicado permanece pendente.

Consulte a [esteira experimental de desenvolvimento](../development-pipeline.md) para execução e revisão de tarefas.

Consulte o [guia de uso atual](../usage.md) e o [roadmap](../roadmap.md) para marcos, critérios de conclusão e referências.

## Primeiro marco

Construir um caminho nativo para uma fatura e tabelas longas, com suporte explícito ao HTML e CSS necessários para esses documentos. O candidato deve passar pelo protocolo existente, preservar texto e paginação e rejeitar recursos ainda não suportados com diagnóstico. Depois, comparar fidelidade, latência, vazão e memória com as referências no mesmo ambiente. A prioridade e os critérios de promoção estão em [arquitetura](../architecture.md) e [qualidade](../quality.md).

| Caminho | Conteúdo |
|---|---|
| [`crates/core`](../../crates/core) | Fachada pública enxuta em Rust |
| [`crates/cli`](../../crates/cli) | CLI autônoma `ferrink` (`render`, `inspect`, `validate`, `coverage`) |
| [`crates/core/engine`](../../crates/core/engine) | Pipeline interno de layout, paginação, inspeção e emissão PDF |
| [`crates/worker`](../../crates/worker) | Worker persistente (`--native`, `--job-protocol`, `--profile-protocol` e `--delegate`) |
| [`fuzz`](../../fuzz) | Alvos `cargo-fuzz` para HTML, CSS, SVG e paginação de tabelas |
| [`bench`](../../bench) | **Ferrink Bench**: corpus e benchmark diferencial em Python |
| [`baseline`](baseline.md) | Medições históricas por documento e carga mista |
| [`docs`](..) | Arquitetura, protocolo e critérios de qualidade e publicação |

## Executar localmente

Siga a [instalação do benchmark](../benchmark.md#instalação) para configurar Python, Chromium e Poppler. O workspace Rust usa o toolchain fixado em [rust-toolchain.toml](../../rust-toolchain.toml).

```bash
cargo test --locked --workspace
cargo run --locked -p ferrink-cli -- render tests/corpus/real/business-letter.html \
  --allow-asset-dir tests/corpus/real -o runs/quick/business-letter.pdf \
  --layout-json runs/quick/business-letter.layout.json
cargo run --locked -p ferrink-cli -- validate runs/quick/business-letter.pdf
python -m bench corpus
python -m bench verify --tag quick
python -m bench run --tag quick --cpus 1 --workers 1 --jobs 10 --repeat 1
```

Se `tests/corpus/manifest.json` já existir, reaproveite-o ou gere um novo diretório com `python -m bench corpus --output outro-corpus`. Os relatórios ficam em `runs/`. Consulte o [guia do benchmark](../benchmark.md) para carga mista, perfis e relatórios.

## Validar a integração Rust

```bash
cargo test --locked --workspace
cargo build --locked --release -p ferrink-worker
python -m bench verify --engine candidate --strict --tag quick \
  --candidate './target/release/pdf-worker --delegate python -m bench.reference_worker'
```

O teste envia os documentos pelo executável Rust e usa WeasyPrint para renderizar. Ele valida a integração e a fidelidade em trânsito. A evolução do layout nativo está descrita na [arquitetura](../architecture.md).

O caminho `pdf-worker --native` usa o mesmo protocolo e executa o pipeline nativo com imagens PNG/JPEG (`/SMask`), SVG vetorial, `@font-face` (com `--allow-asset-dir DIR`), links e `/Outlines`, validado por dois leitores independentes (`pypdf` e `pypdfium2`) e comparação contra o WeasyPrint (`tests/fidelity/invoice.py`, `tests/table_fidelity.py`, `tests/real_document_validation.py`). Ele ainda rejeita recursos fora dos subconjuntos suportados, incluindo scripts além do subconjunto inline opcional e propriedades CSS `unicode-bidi`/lógicas de caixa ainda planejadas para M8 em modo estrito; não é adequado para produção. Consulte o [protocolo](../worker-protocol.md), o [guia de uso](../usage.md) e a [matriz de compatibilidade](../compatibility.md).

Os workflows de [PR e push](../../.github/workflows/checks.yml) e de [corpus completo](../../.github/workflows/benchmark.yml) implementam os gates locais de integração. O [plano de qualidade e publicação](../quality.md) define os critérios para promover um motor quando houver uma versão nativa. Licenciado sob [Apache-2.0](../../LICENSE) (veja [avisos de terceiros](../../NOTICE), [política de segurança](../../SECURITY.md) e [guia de contribuição](../../CONTRIBUTING.md)).
