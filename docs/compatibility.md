# Matriz de compatibilidade da engine

[English](en/compatibility.md) · **Português (Brasil)** · [Español](es/compatibility.md)

Esta matriz resume os recursos suportados pelo motor nativo `render-core`, os recursos ignorados conforme os padrões CSS (`IgnoredByStandard`) e os recursos que seguem planejados para marcos posteriores (`CompatibilityMode::Strict` falha de forma fechada quando encontra recurso não suportado que afeta o layout ou recurso não autorizado). Chamadores programáticos podem consultar a lista versionada retornada por `render_core::coverage_matrix()`.

> **Nota sobre Bidi:** O motor nativo agora suporta reordenação visual UAX #9 (`unicode-bidi`), shaping RTL via `harfrust` (ligações contextuais/ligaduras árabes), HTML `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl` alinhamento à direita padrão para parágrafos RTL e `text-align: start|end` lógico, permitindo que a fixture `typography` sem modificações passe contra o WeasyPrint 70.0. A propriedade CSS `unicode-bidi` e propriedades lógicas de caixa (`margin-inline`, `padding-inline`, `border-inline`) seguem planejadas para o marco de CSS moderno estático e bidi.

> `text-align: start|end` lógico segue a direção resolvida de cada parágrafo, inclusive com herança e `dir="auto"`. Flexbox, Grid, posicionamento, propriedades CSS customizadas, `unicode-bidi` e propriedades lógicas de caixa continuam incompletos. O modo estrito informa recursos não suportados reconhecidos em regras comuns; diagnósticos de variáveis em @page e caixas de margem permanecem incompletos; isso não comprova conformidade WPT ou conclusão de M8.


A medição isolada de typography está registrada nas [evidências](../tests/evidence/typography-m8.txt); ela não encerra M8.

## Estado de suporte

| Área | Recurso | Estado | Notas |
|---|---|---|---|
| Entrada e encodings | `RenderInput::HtmlBytes`, `HtmlFile` | Suportado | UTF-8, UTF-16LE/BE, Windows-1252, ISO-8859-1, BOM, `<meta charset>` |
| Estrutura HTML e texto | `html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `a` | Suportado | Metadados extraídos de `<meta name="author|subject|description|keywords">` |
| Tabelas HTML | `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` | Suportado | `colspan`, `rowspan`, `border-collapse: collapse\|separate`, `border-spacing`, repetição de `thead`, divisão de linhas altas do corpo |
| Imagens e assets | `<img>` (PNG, JPEG, SVG), `@font-face`, caminhos relativos, URIs `data:` | Suportado | Canal alfa PNG (`/SMask`), preservação de proporção, cache endereçado por conteúdo (`AssetCache`) |
| SVG vetorial | `<svg>` inline e arquivos SVG externos | Suportado | `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path` (`M/L/H/V/C/S/Q/T/A/Z`), transformações, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`; `<script>` e DTD/`ENTITY` são rejeitados |
| Seletores CSS | `*`, tipo, `.class`, `#id`, listas, combinadores (` `, `>`, `+`, `~`), atributos (`=`, `~=`, `|=`, `^=`, `$=`, `*=`), `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty` | Suportado | Especificidade em cascata, `!important`, `style` inline, herança |
| Tipografia e decoração CSS | Shorthand `font`, `font-family`, `font-size`, `font-weight`, `font-style`, `line-height`, `white-space`, `text-align` (`left\|center\|right\|justify\|start\|end`), `color`, `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align: sub\|super`, `opacity` | Suportado | Fontes empacotadas (`assets/fonts/MANIFEST.json`) + `@font-face`; oblíquo sintético (`-12 deg`) quando a fonte itálica nativa não está presente |
| Layout e paginação CSS | `display` (`block\|inline\|inline-block\|list-item\|table\|none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background-color`, `border*` (`solid\|dashed\|dotted\|double`), `border-radius`, `orphans`, `widows`, `column-count`, `column-width`, `column-gap`, `column-rule`, `break-before/after/inside` (`auto\|avoid\|page`), caixas de margem `@page` | Suportado | `@page size`, margens, `@top-*`/`@bottom-*` com `counter(page)` e `counter(pages)`; aliases legados `page-break-*` |
| Recursos CSS ignorados | Propriedades CSS desconhecidas e valores inválidos | IgnoredByStandard | Registrados como diagnósticos sem falhar no modo `Strict` |
| Navegação e saída PDF | Links, marcadores, metadados, fontes | Suportado | Anotações internas `#id` (`/Dest`) e externas `https://`, `http://`, `mailto:` (`/URI`); `/Outlines` hierárquico a partir de `h1`–`h6`; metadados `/Info`; fontes Type0/CIDFontType2 + `/ToUnicode`; `javascript:` e `#id` quebrado falham em modo `Strict` |
| Segurança e limites | Política de recursos e limites cooperativos | Suportado | `DenyAllResolver` por padrão; `AuthorizedFileResolver::with_directory` com confinamento canônico de diretório; bloqueio de traversal, limites para imagens descomprimidas, recursão SVG, `max_table_cells` (200.000), DOM, CSS, glifos e páginas; 5 alvos `cargo-fuzz` com corpus, regressões em Rust estável e config OSS-Fuzz em `fuzz/` |
| Modo determinístico e privacidade por design | `RenderOptions::deterministic`, `ferrink render --deterministic`, `sanitize_for_log` | Parcial | Subsetting TrueType determinístico em Rust puro, ordenação canônica `BTreeMap`, remoção de timestamps voláteis, `/ID` via SHA-256, execução offline por padrão e redação LGPD/GDPR verificados localmente no Linux; paridade byte a byte no CI Windows/macOS/`wasm32-wasip1` (`determinism.yml`) pendente de execução |
| Páginas espelhadas | `@page :left`, `@page :right` | Parcial | Par explícito de margens horizontais absolutas não negativas por regra; soma igual à base. Ímpares à direita e pares à esquerda na progressão LTR; sem sobrescritas verticais ou de tamanho, caixas aninhadas ou páginas nomeadas. [CLI](usage.md) |
| Posicionamento relativo | `position: relative` | Parcial | Cada fragmento se desloca sem alterar as quebras ou a posição dos irmãos. Use `top`, `right`, `bottom` e `left` com `auto`, zero ou medidas absolutas com sinal. Blocos aninhados, colunas, percentuais, empilhamento, Flex, Grid e posições absoluta e fixa ficam fora deste recorte. Pode haver sobreposição ou corte na borda da página. [CLI](usage.md) |
| CSS Flexbox, Grid e CSS moderno estático | `display: flex`, `display: grid`, `var(--*)`, `calc()`, `position: absolute\|fixed` | Planejado | Incompleto; propriedades não suportadas reconhecidas e propriedades customizadas em regras comuns são diagnosticadas em modo `Strict`; diagnósticos de variáveis em @page e caixas de margem permanecem incompletos; funções matemáticas CSS e outros construtos não reconhecidos não são diagnosticados de forma abrangente |
| Bidi / RTL | `dir="ltr\|rtl\|auto"`, CSS `direction: ltr\|rtl`, reordenação UAX #9 árabe/hebraico | Parcial | Reordenação visual (`unicode-bidi`), shaping RTL via `harfrust` e alinhamento à direita padrão passam a fixture `typography` sem modificações contra o WeasyPrint 70.0; CSS `unicode-bidi` e propriedades lógicas de caixa (`margin-inline`, `padding-inline`, `border-inline`) seguem planejadas |
| Modos de compatibilidade e sidecar de layout | `CompatibilityMode::Strict`, `CompatibilityMode::Compatible`, sidecar JSON estruturado `LayoutReport`, prévia `SVG` aproximada por página da display list | Parcial | Disponíveis na fachada e CLI `ferrink` (`render`, `inspect`); exportação raster `PNG` segue planejada |
| Fachada Rust pública, CLI e recuperação do worker | Crate `ferrink` (`render_html`, `Engine::builder`), CLI `ferrink` (`render`, `inspect`, `validate`, `coverage`), `pdf-worker --job-protocol` | Suportado | Crates mantêm `publish = false` antes da `v0.1`; `ferrink merge` para PDFs externos segue planejado pós-consolidação |
| Scripts e mídia interativa | `<script>`, `<canvas>`, `<video>`, `<audio>`, `<form>`, `<input>`, `<iframe>` | Planejado | Diagnosticado como `Unsupported`; falha de forma fechada em modo `Strict` |
| Triagem estrutural ISO 32000 | `validate_pdf_iso32000`, `ferrink validate --iso32000` | Parcial | Tabelas e fluxos xref clássicos, fluxos de objetos, cadeias `/Prev`, comprimentos de fluxos, referências, `/Size` do trailer, contagens da árvore de páginas, descritores de fontes e espaços de cor; veja o [guia de conformidade ISO 32000](iso32000-conformance.md). A conformidade completa por cláusula segue planejada. A matriz de cláusulas cobre os diagnósticos nativos. O gate macro verifica entradas obrigatórias selecionadas do Arlington nas duas edições. |
| Perfis PDF especializados e fiscais | PDF/A (1–4), Factur-X/ZUGFeRD XML, PDF/UA (1–2 / EAA), assinaturas PAdES | Planejado | Arquivamento, acessibilidade regulatória, XML fiscal híbrido e assinaturas digitais seguem planejados |
| WebAssembly e bindings de linguagens | `wasm32` / WASI, ABI C, Ferrink SDK (Python, JS/TS, Java, Go, .NET) | Planejado | `ferrink`, `render-core` e `pdf-worker` em Rust rodam hoje; WASM, ABI C e bindings seguem planejados |

## Evidências de validação

As capacidades nativas são verificadas por dois leitores PDF independentes (`pypdf` 7.3.1 em modo estrito e `pypdfium2` 5.15.2) e calibradas contra o WeasyPrint 70.0:

- `python tests/native_pdf_validation.py`
- `python tests/fidelity/invoice.py --output runs/invoice/report.json`
- `python tests/fidelity/table.py --output runs/tables`
- `python tests/table_fidelity.py --output runs/table-fidelity`
- `python tests/real_document_validation.py --output runs/real-documents/report.json`

O catálogo versionado de documentos reais fica em [tests/corpus/real/catalog.json](../tests/corpus/real/catalog.json) com os limites diferenciais e verificações negativas congelados em [tests/real_document_thresholds.json](../tests/real_document_thresholds.json) e a matriz do perfil estático de fatura em [tests/invoice_profile.json](../tests/invoice_profile.json) (veja o [perfil estático de fatura](invoice-profile.md)).

## Páginas espelhadas

O subconjunto de `@page :left` e `@page :right` permite definir `margin-left` e `margin-right` explicitamente em cada regra, com comprimentos absolutos não negativos. A soma horizontal de cada regra deve ser igual à da margem base. Na progressão LTR, páginas ímpares são `:right` e pares são `:left`. Os contadores e caixas de margem da regra base continuam em uso. Sobrescritas de margem vertical ou tamanho, caixas de margem aninhadas nas regras laterais e páginas nomeadas não são suportadas. Isso não conclui o M9 (#9).

## Tamanho da página

O `@page size` nativo aceita `auto`, `portrait` ou `landscape` usando o tamanho configurado; um comprimento positivo produz um quadrado e dois definem largura e altura. Os tamanhos nomeados são `A3`, `A4`, `A5`, `B4`, `B5`, `JIS-B4`, `JIS-B5`, `letter`, `legal` e `ledger`; a orientação pode vir antes ou depois do nome. Valores inválidos são ignorados com diagnóstico. Seletores de página nomeada continuam não suportados. Veja o [exemplo executável](https://github.com/Ferrink-Oficial/ferrink/blob/main/crates/core/engine/examples/publishing/page-size.html).

## Geometria de impressão (API Rust)

Configure `options.page.print` com `PrintOptions { bleed_pt: 9.0, crop_marks: true }` (importe `ferrink::options::PrintOptions`). O tamanho da página é o tamanho de corte. Uma sangria uniforme de 0–144 pt amplia `/BleedBox`; as marcas de corte adicionam 18,125 pt fora da sangria, com linhas pretas de 12 pt separadas 6 pt da borda da sangria. Aplica-se a todas as páginas sem alterar a paginação nem as coordenadas dos links. Sangria inválida ou não finita causa erro. O motor não estende a arte além da borda de corte; não se deve supor que isso crie sangria imprimível. CSS `bleed` e `marks`, conversão por ICC, conversão CMYK, separações e preflight profissional continuam sem suporte. Isso não declara conformidade com PDF/X ou produção gráfica.

Defina `RenderOptions::xml_attachment` como um `XmlAttachment` com nome ASCII simples terminado em `.xml`, bytes não vazios e um `XmlRelationship` (`Source`, `Data`, `Alternative` ou `Supplement`). O nome deve conter apenas letras ASCII, dígitos, `.`, `_` ou `-` e ter no máximo 255 bytes. Os bytes são limitados por `max_resource_bytes` e `max_pdf_bytes`. O emissor preserva os bytes, adiciona uma árvore de nomes de arquivos incorporados e `/AF` no catálogo, e mantém os destinos nomeados. O chamador deve validar XML, esquema, semântica fiscal e a relação exigida. Isto não implementa um perfil Factur-X/ZUGFeRD. Ainda faltam verificações de perfil e evidências independentes com veraPDF e validador fiscal. Não há alegação de conformidade.

Para um candidato experimental PDF/A-3b, defina `RenderOptions::pdfa3b_rgb_icc` com bytes ICC RGB fornecidos pelo chamador. Isso emite XMP básico e uma intenção de saída ICC, mas omite deliberadamente a identificação PDF/A. Apenas o cabeçalho ICC é verificado; valide o perfil e cada documento independentemente. O documento não declara conformidade PDF/A. Exemplo executável: `cargo run -p render-core --example pdfa3b_candidate -- RGB.icc invoice.xml output.pdf`.
