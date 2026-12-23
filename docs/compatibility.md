# Matriz de compatibilidade da engine

[English](en/compatibility.md) · **Português (Brasil)** · [Español](es/compatibility.md)

Esta matriz resume os recursos suportados pelo motor nativo `render-core`, os recursos ignorados conforme os padrões CSS (`IgnoredByStandard`) e os recursos que seguem planejados para marcos posteriores (`CompatibilityMode::Strict` falha de forma fechada quando encontra recurso não suportado que afeta o layout ou recurso não autorizado). Chamadores programáticos podem consultar a lista versionada retornada por `render_core::coverage_matrix()`.

> **Nota sobre Bidi:** O motor nativo agora suporta reordenação visual UAX #9 (`unicode-bidi`), shaping RTL via `harfrust` (ligações contextuais/ligaduras árabes), HTML `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl` alinhamento à direita padrão para parágrafos RTL e `text-align: start|end` lógico, permitindo que a fixture `typography` sem modificações passe contra o WeasyPrint 70.0. A propriedade CSS `unicode-bidi` e propriedades lógicas de caixa (`margin-inline`, `padding-inline`, `border-inline`) seguem planejadas para o marco de CSS moderno estático e bidi.

> `text-align: start|end` lógico segue a direção resolvida de cada parágrafo, inclusive com herança e `dir="auto"`. Flexbox, Grid, posicionamento, propriedades CSS customizadas, `unicode-bidi` e propriedades lógicas de caixa continuam incompletos. O modo estrito informa recursos não suportados reconhecidos em regras comuns; diagnósticos de variáveis em @page e caixas de margem permanecem incompletos; isso não comprova conformidade WPT ou conclusão de M8.


A medição isolada de typography está registrada nas [evidências](../tests/evidence/typography-m8.txt); ela não encerra M8.

## Flex horizontal

Use as declarações de exibição e direção na mesma regra. O contêiner de tamanho automático deve ser filho direto de body. Os itens são blocos folha com texto, largura fixa de pelo menos 1pt, content-box, sem padding, fundo ou bordas. Larguras diferentes, margens, direção LTR/RTL e gap absoluto são aceitos. wrap inicia uma linha quando o próximo item não cabe. A quebra de página move a linha inteira e descarta o intervalo entre linhas. A redução de largura, o conteúdo que excede a largura medida e as linhas maiores que a página causam erro. Crescimento, alinhamento personalizado e tamanhos intrínsecos ficam fora do recorte.

```html
<style>
.cards { display: flex; flex-direction: row; flex-wrap: wrap; gap: 10pt }
.cards div { width: 125pt }
</style>
<section class="cards"><div>Alpha</div><div>Beta</div><div>Gamma</div></section>
```

## Numeração de páginas

Em cabeçalhos e rodapés, os contadores de página e total aceitam formatos decimais, romanos e alfabéticos. A contagem é contínua. Acima de 3999, os romanos usam decimal. Páginas nomeadas, mudanças de dimensão por seção e reinício por seção continuam pendentes.

Use `@page :first { counter-reset: page 8 }` para imprimir a primeira página como 8. O valor aceito vai de 0 a 2147483647. Omitir o inteiro na declaração define zero. Sem a declaração, a numeração começa em 1. O total, os lados físicos e os destinos de links permanecem iguais.

Leitores de PDF podem usar `/PageLabels` para navegar pelo valor impresso de `counter(page)`. O Ferrink grava um rótulo literal por página quando todas têm contador e os contadores de cada página concordam. Exclui o texto ao redor e `counter(pages)`. Valores ausentes ou conflitantes e a numeração decimal comum a partir de 1 preservam a numeração padrão do leitor.

```css
@page {
  margin: 30pt;
  @bottom-center { content: counter(page, upper-roman) "/" counter(pages, decimal-leading-zero); }
}
```

`decimal`, `decimal-leading-zero`, `lower-roman`, `upper-roman`, `lower-alpha`, `upper-alpha`, `lower-latin`, `upper-latin`.

## Grid estático

O subconjunto `display: grid; grid-template-columns: 1fr 1fr` aceita de 2 a 8 trilhas literais `1fr` e `gap` em comprimento absoluto, por exemplo `gap: 10pt`. O contêiner deve ser filho direto de `body`, com itens de tamanho automático que sejam blocos folha. Itens fluem em linhas na ordem normal, com suporte a LTR e RTL. Linhas são atômicas nas quebras de página; uma linha maior que a área disponível causa erro. Cada item exige texto em linha. Fundos e bordas dos itens, posicionamento explícito e spans ficam fora do recorte. Conteúdo que excede a largura da trilha pode causar erro.

## Candidato PDF/UA-1

Use `ferrink render input.html -o output.pdf --pdfua1-candidate` ou defina `RenderOptions::pdfua1_candidate = true`. Este recorte aceita apenas `h1`–`h6` e `p` filhos diretos de `body`, com texto simples ou um único link. Exige título e `lang` em `html`, considera o idioma de cada bloco e rejeita sequências de texto incompatíveis ou não suportadas, imagens, tabelas, listas e outros conteúdos gerados. Emite uma árvore marcada `Document` e identificação PDF/UA-1 para validação. Isso não estabelece conformidade; a revisão técnica humana permanece pendente.

O único filho de um parágrafo ou título pode ser um `a` com texto visível em uma única linha e um único trecho de texto renderizado. Use um destino interno `#id` inequívoco ou uma URL HTTPS simples. Texto misto, elementos aninhados e vários links por bloco ficam fora do recorte. Confira manualmente o sentido do rótulo, idioma, foco e destino com leitor de tela e teclado. Defina `color:black` no link, pois o azul padrão é recusado. Use IDs únicos no documento e URLs com prefixo `https://`, host ASCII simples, sem credenciais e com escapes percentuais válidos. O sublinhado decorativo do link é marcado como artefato.

```html
<p><a style="color:black" href="https://example.com/trains">Train schedules</a></p>
```

Texto simples e contadores nas caixas de cabeçalho e rodapé suportadas de `@page` são marcados como artefatos de paginação fora da ordem de leitura. Mantenha as informações essenciais no corpo. Os rótulos do leitor acompanham a numeração impressa inequívoca. Valide cada PDF externamente e revise a ordem de leitura, o conteúdo repetido e a navegação com leitor de tela e teclado.

## Identificação candidata PDF/A-3b

Use `ferrink render input.html -o output.pdf --pdfa3b-candidate RGB.icc` para ativar explicitamente o candidato. A opção configura `RenderOptions::pdfa3b_rgb_icc` e `RenderOptions::pdfa3b_identification = true`. O XMP espelha os metadados `/Info` e inclui `pdfaid:part` 3 e `pdfaid:conformance` B somente com identificação explícita. ICC isolado não adiciona identificação. Isso não garante conformidade; validação e revisão especializada permanecem pendentes.

## JavaScript confiável no worker

Compile com `cargo build --locked -p ferrink-worker --features javascript` e inicie `pdf-worker --native --trusted-javascript /caminho/absoluto/arquivo.html`. A opção autoriza apenas o caminho absoluto exato aprovado pelo operador, com bytes fixados na inicialização; bytes alterados são recusados. Outros caminhos continuam estáticos. A opção não admite assets, perfil, sessão ou delegação. Funciona nos protocolos clássico e `--job-protocol`. Use apenas arquivos locais confiáveis; use um supervisor de processo para cancelamento.

## Estado de suporte

| Área | Recurso | Estado | Notas |
|---|---|---|---|
| Entrada e encodings | `RenderInput::HtmlBytes`, `HtmlFile` | Suportado | UTF-8, UTF-16LE/BE, Windows-1252, ISO-8859-1, BOM, `<meta charset>` |
| Estrutura HTML e texto | `html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `a` | Suportado | Metadados extraídos de `<meta name="author|subject|description|keywords">` |
| Tabelas HTML | `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` | Suportado | `colspan`, `rowspan`, `border-collapse: collapse\|separate`, `border-spacing`, repetição de `thead`, divisão de linhas altas do corpo |
| Imagens e assets | `<img>` (PNG, JPEG, SVG), `@font-face`, caminhos relativos, URIs `data:` | Suportado | Canal alfa PNG (`/SMask`), preservação de proporção, cache endereçado por conteúdo (`AssetCache`) |
| SVG vetorial | `<svg>` inline e arquivos SVG externos | Suportado | `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path` (`M/L/H/V/C/S/Q/T/A/Z`), transformações, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`; `<script>` e DTD/`ENTITY` são rejeitados |
| JavaScript inline opt-in | `<script>` | Parcial | Compile com `cargo build --locked -p ferrink-cli --features javascript` e use `render` ou `inspect` com `--javascript`; na biblioteca, compile com a feature e defina `RenderOptions.javascript = true`. Use apenas entradas confiáveis. Após o parse, QuickJS embutido executa scripts clássicos inline na ordem do documento e drena microtarefas após cada script. `document.getElementById` permite alterar `textContent` somente em elementos existentes `div`, `span` ou `p` vazios ou com um nó de texto. Eventos locais usam `new Event(tipo)`, `addEventListener(tipo, função)` e `dispatchEvent`, sem propagação. Scripts externos são rejeitados. Rede, arquivos, timers, módulos, `Date` e `Math.random` ficam indisponíveis. Uma rejeição de promessa sem tratamento imediato interrompe o trabalho. Cada documento recebe um runtime novo, com interrupção cooperativa de 250 ms, heap JS de 16 MiB e stack de 256 KiB. Isso não é uma sandbox de produção; o worker exige autorização explícita para JavaScript. [CLI](usage.md) |
| Seletores CSS | `*`, tipo, `.class`, `#id`, listas, combinadores (` `, `>`, `+`, `~`), atributos (`=`, `~=`, `|=`, `^=`, `$=`, `*=`), `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty` | Suportado | Especificidade em cascata, `!important`, `style` inline, herança |
| Tipografia e decoração CSS | Shorthand `font`, `font-family`, `font-size`, `font-weight`, `font-style`, `line-height`, `white-space`, `text-align` (`left\|center\|right\|justify\|start\|end`), `color`, `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align: sub\|super`, `opacity` | Suportado | Fontes empacotadas (`assets/fonts/MANIFEST.json`) + `@font-face`; oblíquo sintético (`-12 deg`) quando a fonte itálica nativa não está presente |
| Layout e paginação CSS | `display` (`block\|inline\|inline-block\|list-item\|table\|none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background-color`, `border*` (`solid\|dashed\|dotted\|double`), `border-radius`, `orphans`, `widows`, `column-count`, `column-width`, `column-gap`, `column-rule`, `break-before/after/inside` (`auto\|avoid\|page`), caixas de margem `@page` | Suportado | `@page size`, margens, `@top-*`/`@bottom-*` com `counter(page)` e `counter(pages)`; aliases legados `page-break-*` |
| Recursos CSS ignorados | Propriedades CSS desconhecidas e valores inválidos | IgnoredByStandard | Registrados como diagnósticos sem falhar no modo `Strict` |
| Navegação e saída PDF | Links, marcadores, metadados, fontes | Suportado | Anotações internas `#id` (`/Dest`) e externas `https://`, `http://`, `mailto:` (`/URI`); `/Outlines` hierárquico a partir de `h1`–`h6`; metadados `/Info`; fontes Type0/CIDFontType2 (com subsetting por padrão via `RenderOptions::subset_fonts`) + `/ToUnicode`; `javascript:` e `#id` quebrado falham em modo `Strict` |
| Segurança e limites | Política de recursos e limites cooperativos | Suportado | `DenyAllResolver` por padrão; `AuthorizedFileResolver::with_directory` com confinamento canônico de diretório; bloqueio de traversal, limites para imagens descomprimidas, recursão SVG, `max_table_cells` (200.000), DOM, CSS, glifos e páginas; 5 alvos `cargo-fuzz` com corpus, regressões em Rust estável e config OSS-Fuzz em `fuzz/` |
| Modo determinístico e privacidade por design | `RenderOptions::deterministic`, `ferrink render --deterministic`, `sanitize_for_log` | Suportado | Subsetting TrueType determinístico em Rust puro, ordenação canônica `BTreeMap`, remoção de timestamps voláteis, `/ID` via SHA-256, execução offline por padrão e redação LGPD/GDPR verificados localmente no Linux e idênticos byte a byte entre Linux, Windows, macOS e `wasm32-wasip1` na execução CI `51025106528`; fidelidade textual/estrutural/visual auditada separadamente em `tests/evidence/pilot-report.json` |
| Páginas espelhadas | `@page :left`, `@page :right` | Parcial | Par explícito de margens horizontais absolutas não negativas por regra; soma igual à base. Ímpares à direita e pares à esquerda na progressão LTR; sem sobrescritas verticais ou de tamanho, outros estilos nas caixas laterais ou páginas nomeadas. [CLI](usage.md) |
| Carimbo de texto fixo | `position: fixed` | Parcial | Repita um carimbo de texto simples em cada página sem reservar espaço no fluxo. `body > div`, `left` + `top`. [CLI](usage.md) |
| Posicionamento relativo | `position: relative` | Parcial | Cada fragmento se desloca sem alterar as quebras ou a posição dos irmãos. Use `top`, `right`, `bottom` e `left` com `auto`, zero ou medidas absolutas com sinal. Blocos aninhados, colunas, percentuais, empilhamento, Flex, Grid e posições absoluta e fixa ficam fora deste recorte. Pode haver sobreposição ou corte na borda da página. [CLI](usage.md) |
| Flex em coluna | `display: flex; flex-direction: column` | Parcial | O subconjunto de `display: flex; flex-direction: column` exige ambas as declarações no mesmo bloco. O contêiner deve ser filho direto de `body`, com filhos diretos que sejam blocos folha com conteúdo em linha e tamanhos automáticos. `gap` aceita comprimentos absolutos. Crescimento, encolhimento, quebra de linha, direção em linha, alinhamento e Grid ficam fora deste subconjunto de flex em coluna (o flex horizontal com quebra e o Grid de trilhas iguais têm seus próprios subconjuntos documentados acima; `#35`). [CLI](usage.md) |
| CSS Flexbox, Grid e CSS moderno estático | `display: grid`, `var(--*)`, `calc()`, `position: absolute\|fixed` | Parcial | Variáveis com um valor simples em quatro propriedades. Consulte [uso](usage.md). Funções matemáticas e diagnósticos em regras de página permanecem incompletos. `:root` A raiz aceita tokens e transmite `color` e `font-size` calculados. |
| Bidi / RTL | `dir="ltr\|rtl\|auto"`, CSS `direction: ltr\|rtl`, reordenação UAX #9 árabe/hebraico | Parcial | Reordenação visual (`unicode-bidi`), shaping RTL via `harfrust` e alinhamento à direita padrão passam a fixture `typography` sem modificações contra o WeasyPrint 70.0; CSS `unicode-bidi` e propriedades lógicas de caixa (`margin-inline`, `padding-inline`, `border-inline`) seguem planejadas |
| Modos de compatibilidade e sidecar de layout | `CompatibilityMode::Strict`, `CompatibilityMode::Compatible`, sidecar JSON estruturado `LayoutReport`, prévia `SVG` aproximada por página da display list | Parcial | Disponíveis na fachada e CLI `ferrink` (`render`, `inspect`); exportação raster `PNG` segue planejada |
| Fachada Rust pública, CLI e recuperação do worker | Crate `ferrink` (`render_html`, `Engine::builder`), CLI `ferrink` (`render`, `inspect`, `validate`, `coverage`), `pdf-worker --job-protocol` | Suportado | Crates mantêm `publish = false` antes da `v0.1`; `ferrink merge` para PDFs externos segue planejado pós-consolidação |
| Scripts e mídia interativa | `<canvas>`, `<video>`, `<audio>`, `<form>`, `<input>`, `<iframe>` | Planejado | Diagnosticado como `Unsupported`; falha de forma fechada em modo `Strict` |
| Triagem estrutural ISO 32000 | `validate_pdf_iso32000`, `ferrink validate --iso32000` | Parcial | Tabelas e fluxos xref clássicos, fluxos de objetos, cadeias `/Prev`, comprimentos de fluxos, referências, `/Size` do trailer, contagens da árvore de páginas, descritores de fontes e espaços de cor; veja o [guia de conformidade ISO 32000](iso32000-conformance.md). A conformidade completa por cláusula segue planejada. A matriz de cláusulas cobre os diagnósticos nativos. O gate macro verifica entradas obrigatórias selecionadas do Arlington nas duas edições. |
| Perfis PDF especializados e fiscais | PDF/A (1–4), Factur-X/ZUGFeRD XML, PDF/UA (1–2 / EAA), assinaturas PAdES | Planejado | Arquivamento, acessibilidade regulatória, XML fiscal híbrido e assinaturas digitais seguem planejados |
| WebAssembly e bindings de linguagens | `wasm32` / WASI, ABI C, Ferrink SDK (Python, JS/TS, Java, Go, .NET) | Planejado | `ferrink`, `render-core` e `pdf-worker` em Rust rodam hoje; WASM, ABI C e bindings seguem planejados |

## Conteúdo de caixas por página

Regras `@page :first`, `@page :left` e `@page :right` permitem sobrescrever somente `content` nas seis caixas `@top-left`, `@top-center`, `@top-right`, `@bottom-left`, `@bottom-center` e `@bottom-right`: literais e `counter(page)`/`counter(pages)` são aceitos; `none` e `normal` suprimem a caixa. O estilo vem da caixa base. A precedência é `:first` > lado > base; dentro do mesmo seletor prevalece a última regra. Use regras separadas das regras de margens espelhadas. Os lados exigem raiz LTR (#49); `!important` nos overrides não é suportado.

## Evidências de validação

As capacidades nativas são verificadas por dois leitores PDF independentes (`pypdf` 7.3.1 em modo estrito e `pypdfium2` 5.15.2) e calibradas contra o WeasyPrint 70.0:

- `python tests/native_pdf_validation.py`
- `python tests/fidelity/invoice.py --output runs/invoice/report.json`
- `python tests/fidelity/table.py --output runs/tables`
- `python tests/table_fidelity.py --output runs/table-fidelity`
- `python tests/real_document_validation.py --output runs/real-documents/report.json`

O catálogo versionado de documentos reais fica em [tests/corpus/real/catalog.json](../tests/corpus/real/catalog.json) com os limites diferenciais e verificações negativas congelados em [tests/real_document_thresholds.json](../tests/real_document_thresholds.json) e a matriz do perfil estático de fatura em [tests/invoice_profile.json](../tests/invoice_profile.json) (veja o [perfil estático de fatura](invoice-profile.md)).

## Páginas espelhadas

O subconjunto de `@page :left` e `@page :right` permite definir `margin-left` e `margin-right` explicitamente em cada regra, com comprimentos absolutos não negativos. A soma horizontal de cada regra deve ser igual à da margem base. Na progressão LTR, páginas ímpares são `:right` e pares são `:left`. Os contadores e caixas de margem da regra base continuam em uso. Sobrescritas de margem vertical ou tamanho, outros estilos nas caixas de margem das regras laterais e páginas nomeadas não são suportadas. Isso não conclui o M9 (#9).

## Tamanho da página

O `@page size` nativo aceita `auto`, `portrait` ou `landscape` usando o tamanho configurado; um comprimento positivo produz um quadrado e dois definem largura e altura. Os tamanhos nomeados são `A3`, `A4`, `A5`, `B4`, `B5`, `JIS-B4`, `JIS-B5`, `letter`, `legal` e `ledger`; a orientação pode vir antes ou depois do nome. Valores inválidos são ignorados com diagnóstico. Seletores de página nomeada continuam não suportados. Veja o [exemplo executável](https://github.com/Ferrink-Oficial/ferrink/blob/main/crates/core/engine/examples/publishing/page-size.html).

## Geometria de impressão (API Rust)

Configure `options.page.print` com `PrintOptions { bleed_pt: 9.0, crop_marks: true }` (importe `ferrink::options::PrintOptions`). O tamanho da página é o tamanho de corte. Uma sangria uniforme de 0–144 pt amplia `/BleedBox`; as marcas de corte adicionam 18,125 pt fora da sangria, com linhas pretas de 12 pt separadas 6 pt da borda da sangria. Aplica-se a todas as páginas sem alterar a paginação nem as coordenadas dos links. Sangria inválida ou não finita causa erro. O motor não estende a arte além da borda de corte; não se deve supor que isso crie sangria imprimível. CSS `bleed` e `marks`, conversão por ICC, conversão CMYK, separações e preflight profissional continuam sem suporte. Isso não declara conformidade com PDF/X ou produção gráfica.

Defina `RenderOptions::xml_attachment` como um `XmlAttachment` com nome ASCII simples terminado em `.xml`, bytes não vazios e um `XmlRelationship` (`Source`, `Data`, `Alternative` ou `Supplement`). O nome deve conter apenas letras ASCII, dígitos, `.`, `_` ou `-` e ter no máximo 255 bytes. Os bytes são limitados por `max_resource_bytes` e `max_pdf_bytes`. O emissor preserva os bytes, adiciona uma árvore de nomes de arquivos incorporados e `/AF` no catálogo, e mantém os destinos nomeados. O chamador deve validar XML, esquema, semântica fiscal e a relação exigida. Isto não implementa um perfil Factur-X/ZUGFeRD. Ainda faltam verificações de perfil e evidências independentes com veraPDF e validador fiscal. Não há alegação de conformidade.

Para um candidato experimental PDF/A-3b, defina `RenderOptions::pdfa3b_rgb_icc` com bytes ICC RGB fornecidos pelo chamador. Isso emite XMP e uma intenção de saída ICC; ICC isolado omite a identificação PDF/A. Apenas o cabeçalho ICC é verificado; valide o perfil e cada documento independentemente. Isso não comprova conformidade PDF/A. Exemplo executável: `cargo run -p render-core --example pdfa3b_candidate -- RGB.icc invoice.xml output.pdf`.
