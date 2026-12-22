# Perfil estático de fatura (`ferrink-static-invoice-v1`)

[English](en/invoice-profile.md) · **Português (Brasil)** · [Español](es/invoice-profile.md)

Esta página documenta o perfil estático verificável de faturas definido em [tests/invoice_profile.json](../tests/invoice_profile.json) e exercitado pelo corpus versionado ampliado em [tests/corpus/real/catalog.json](../tests/corpus/real/catalog.json). Este perfil torna a renderização estática de faturas reproduzível dentro do M4 sem reduzir o gate integral do M4 nem declarar concluídos os marcos de CSS/bidi/JavaScript do M8.

## Escopo e entradas fixadas

- **ID do perfil:** `ferrink-static-invoice-v1` (versão `1.0.0`, licença `Apache-2.0`, origem `ferrink-synthetic-corpus`).
- **Modo:** `CompatibilityMode::Strict` (falha fechada em recursos não suportados que afetem o layout ou recursos não autorizados).
- **Fontes fixadas:** [assets/fonts/MANIFEST.json](../assets/fonts/MANIFEST.json) (`sha256: 5131858e55f68229c37e1a638994d9cb848fe031aea1fcc9466070c0798946e3`): `DejaVu Sans` (400/700), `DejaVu Serif` (400/700), `DejaVu Sans Mono` (400/700/oblique) e `Liberation Sans` (400/700/italic).
- **Matriz do subconjunto:** declarada em [tests/invoice_profile.json](../tests/invoice_profile.json), cobrindo elementos HTML de documento/tabela, cascata/seletores/box model/paginação CSS, caixas de margem `@page` com `counter(page)` e `counter(pages)`, primitivas SVG (`rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`) e tabelas de layout fixo (`border-collapse: collapse|separate`, `border-spacing`, `caption`, repetição de `thead`, `colspan`/`rowspan`, divisão de linhas altas).

## Contratos por estágio do pipeline

| Estágio | Módulo | Saída | Invariantes principais |
|---|---|---|---|
| `parse` | [parse.rs](../crates/core/engine/src/parse.rs) | `ParsedDom` | Encodings explícitos/detectados, `max_input_bytes`, `max_dom_nodes`, `max_dom_depth`; `CancelToken` é verificado entre estágios em [lib.rs](../crates/core/engine/src/lib.rs). |
| `normalize` | [normalize.rs](../crates/core/engine/src/normalize.rs) | `NormalizedDocument` | `DenyAllResolver` por padrão; `AuthorizedFileResolver::with_directory` para assets relativos; bloqueia traversal e symlinks fora do diretório; extrai metadados, links e imagens; delega rejeição DTD/`ENTITY` em SVG e `max_svg_nodes` a [svg.rs](../crates/core/engine/src/svg.rs). |
| `styles` | [styles.rs](../crates/core/engine/src/styles.rs) | `StyledDocument` | Política de `@import`, carregamento de `@font-face` (`max_fonts`), especificidade em cascata, `!important`, estilo inline e herança; `IgnoredByStandard` para CSS desconhecido (`--*`) e valores inválidos (`var()`/`calc()` atualmente); `Strict` rejeita `display: flex|grid|contents`, `flex*`, `grid*` e `position`. |
| `layout` | [layout.rs](../crates/core/engine/src/layout.rs) | `LayoutDocument` | Shaping com `harfrust`, bidi UAX #9 (`bidi.rs`), quebra de linha UAX #14, tabelas fixas limitadas por `max_table_cells` (`200_000`), caixas exatas em pontos, preservação de IDs do DOM, `max_glyphs`. |
| `fragment` | [fragment.rs](../crates/core/engine/src/fragment.rs) | `PaginatedDocument` | Tamanho/margens `@page`, `break-before`/`after`/`inside`, `orphans`/`widows`, repetição de `thead`, divisão de linhas altas, `counter(page)`/`counter(pages)`, `max_pages`. |
| `draw` | [draw.rs](../crates/core/engine/src/draw.rs) | `DisplayList` | Caminhos vetoriais, recortes, gradientes, imagens (alfa `/SMask`), runs de texto, links e outlines; alimenta o sidecar JSON `LayoutReport` e prévias SVG sem reparsear bytes PDF. |
| `pdf` | [pdf.rs](../crates/core/engine/src/pdf.rs) | `Pdf` | PDF 1.7, fontes Type0/CIDFontType2 + CMaps `/ToUnicode`, FlateDecode, `/Annots` (`/URI`, `/Dest`), `/Outlines`, `/Info`, modo determinístico opcional (`font_subset.rs`), `max_pdf_bytes`. |

Chamadores programáticos podem consultar o suporte em tempo de execução via `render_core::coverage_matrix()`.

## Corpus versionado ampliado

Todos os templates e assets em [tests/corpus/real/](../tests/corpus/real/) declaram `license: "Apache-2.0"`, `origin: "ferrink-synthetic-corpus"` e digests SHA-256 fixados em [catalog.json](../tests/corpus/real/catalog.json) e [real_document_thresholds.json](../tests/real_document_thresholds.json):

| Template | Páginas | Recursos exercitados | Limite visual (150 DPI, delta=16) |
|---|---:|---|---:|
| `multipage-invoice` | 3 | Logo PNG com alfa `/SMask`, selo SVG vetorial externo, repetição de `thead`, linhas de seção/subtotal com `colspan`, grupos fiscais com `rowspan`, totais com `break-inside: avoid`, 36 IDs `SKU-*` ordenados, links internos/externos, `/Outlines`, `/Info` | `<= 0.11` (máximo medido `0.097561`, razão de palavras `1.000000`) |
| `enterprise-statement` | 4 | Banner JPEG, gráfico SVG inline (`linearGradient` + `clipPath`), `border-collapse: separate` + `border-spacing`, razão com `thead` repetido e 48 IDs `INV-*` ordenados, `orphans`/`widows`, links internos/externos, `/Outlines`, `/Info` | `<= 0.10` (máximo medido `0.086298`, razão de palavras `1.000000`) |

A fixture base de página única `invoice` segue validada por `tests/fidelity/invoice.py`.

## Comandos de verificação

```bash
cargo build --locked --release -p ferrink-worker -p ferrink-cli
python3 tests/real_document_validation.py --output runs/m4-pr1/real-documents.json
python3 tests/iso32000_validation.py --output runs/m4-pr1/iso32000.json --require-qpdf
python3 -m unittest tests/test_real_document_evidence.py -v
```

As evidências reproduzíveis (versões das ferramentas, hashes, resultados estruturais, textuais e visuais por template, triagem ISO 32000 e verificações negativas) ficam registradas em [tests/evidence/m4-invoice-profile-evidence.json](../tests/evidence/m4-invoice-profile-evidence.json).

## Limitações e dependências de M8

- **Limitações:** sem execução de JavaScript (`<script>` rejeitado em modo `Strict`), sem garantia para `table-layout: auto`, oblíquo sintético (`-12 deg`) quando a fonte itálica nativa não está presente, sem emissão PDF/A/PDF/UA/Factur-X/PAdES (acompanhado no M7) e sem exportação de prévia raster PNG da display list ainda.
- **Dependências CSS/bidi de M8 (`#35`):** sobrescritas CSS `unicode-bidi`, propriedades lógicas de caixa (`margin-inline`, `padding-inline`, `border-inline`, `text-align: start|end`), `display: flex`, `display: grid`, `var(--*)`, `calc()` e `position: relative|absolute|fixed`.
- **Dependência JavaScript de M8 (`#36`):** execução dinâmica de DOM/JavaScript (`scripted-summary`).
