# Uso atual da engine

A **engine** é o motor de renderização; a **biblioteca** é a interface Rust que o incorpora; o **worker** é o executável com protocolo de entrada e saída. Este guia descreve o motor nativo e seus limites atuais. Os recursos planejados estão no [roadmap](roadmap.md).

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

Use `ferrink render input.html -o output.pdf --pdfua1-candidate` ou defina `RenderOptions::pdfua1_candidate = true`. Este recorte aceita apenas `h1`–`h6` e `p` filhos diretos de `body`, com texto simples ou um único link. Exige título e `lang` em `html`, considera o idioma de cada bloco e rejeita sequências de texto incompatíveis ou não suportadas, imagens, tabelas, listas e outros conteúdos gerados. Emite uma árvore marcada `Document` e identificação PDF/UA-1 para validação. Isso não estabelece conformidade; a revisão técnica humana permanece pendente. Apenas texto preto sobre página branca sem pintura é aceito. Cada documento requer validação externa e revisão humana com leitor de tela e teclado. Essa restrição não verifica contraste geral nem significado. O tamanho mínimo deste recorte é 6 pt. A checagem de avanços e faixas de linha recusa sobreposição e saída da página, mas não mede os contornos dos glifos nem garante legibilidade. Cada bloco deve conter pelo menos um glifo com caixa de contorno não vazia associado a conteúdo que não seja controle ou caractere ignorável. Isso não prova tinta rasterizada ou extração integral.

O único filho de um parágrafo ou título pode ser um `a` com texto visível em uma única linha e um único trecho de texto renderizado. Use um destino interno `#id` inequívoco ou uma URL HTTPS simples. Texto misto, elementos aninhados e vários links por bloco ficam fora do recorte. Confira manualmente o sentido do rótulo, idioma, foco e destino com leitor de tela e teclado. Defina `color:black` no link, pois o azul padrão é recusado. Use IDs únicos no documento e URLs com prefixo `https://`, host ASCII simples, sem credenciais e com escapes percentuais válidos. O sublinhado decorativo do link é marcado como artefato.

```html
<p><a style="color:black" href="https://example.com/trains">Train schedules</a></p>
```

Texto simples e contadores nas caixas de cabeçalho e rodapé suportadas de `@page` são marcados como artefatos de paginação fora da ordem de leitura. Mantenha as informações essenciais no corpo. Os rótulos do leitor acompanham a numeração impressa inequívoca. Valide cada PDF externamente e revise a ordem de leitura, o conteúdo repetido e a navegação com leitor de tela e teclado.

## Identificação candidata PDF/A-3b

Use `ferrink render input.html -o output.pdf --pdfa3b-candidate RGB.icc` para ativar explicitamente o candidato. A opção configura `RenderOptions::pdfa3b_rgb_icc` e `RenderOptions::pdfa3b_identification = true`. O XMP espelha os metadados `/Info` e inclui `pdfaid:part` 3 e `pdfaid:conformance` B somente com identificação explícita. ICC isolado não adiciona identificação. Isso não garante conformidade; validação e revisão especializada permanecem pendentes.

## JavaScript confiável no worker

Compile com `cargo build --locked -p ferrink-worker --features javascript` e inicie `pdf-worker --native --trusted-javascript /caminho/absoluto/arquivo.html`. A opção autoriza apenas o caminho absoluto exato aprovado pelo operador, com bytes fixados na inicialização; bytes alterados são recusados. Outros caminhos continuam estáticos. A opção não admite assets, perfil, sessão ou delegação. Funciona nos protocolos clássico e `--job-protocol`. Use apenas arquivos locais confiáveis; use um supervisor de processo para cancelamento.

## Carimbo de texto fixo

Repita um carimbo de texto simples em cada página sem reservar espaço no fluxo. Use um bloco `div` filho direto de `body` com `left` e `top` explícitos em medidas absolutas não negativas a partir da área útil de cada página, respeitando margens alternadas. A linha única alinhada à esquerda deve caber. Use tamanho automático, margens e preenchimento zero, sem decoração, ID, elementos filhos, colunas, quebras ou deslocamentos opostos. O modo estrito rejeita geometria de carimbo incompatível. O modo compatível registra o diagnóstico e mantém o bloco no fluxo. O texto se repete na extração e pode sobrepor conteúdo. Sem empilhamento geral, transparência ou rotação. Mantenha o restante do conteúdo de `body` em blocos. Use um `body` sem ID, margens, preenchimento ou fundo.

```sh
echo '<div style="position:fixed;left:120pt;top:5pt;color:red">DRAFT</div><p>A</p><p style="break-before:page">B</p>' | ferrink render - -o stamp.pdf --strict
python tests/fixed_stamp.py target/debug/ferrink
```

## Posicionamento relativo

Adiciona `position: relative` em blocos filhos diretos de `body` com conteúdo em linha (#35). Cada fragmento se desloca sem alterar as quebras ou a posição dos irmãos. Use `top`, `right`, `bottom` e `left` com `auto`, zero ou medidas absolutas com sinal. Blocos aninhados, colunas, percentuais, empilhamento, Flex, Grid e posições absoluta e fixa ficam fora deste recorte. Pode haver sobreposição ou corte na borda da página.

```sh
echo '<div style="position:relative;left:16px;top:6pt">A</div><div>B</div>' | ferrink inspect - --strict
```

## Conteúdo de caixas por página

Regras `@page :first`, `@page :left` e `@page :right` permitem sobrescrever somente `content` nas seis caixas `@top-left`, `@top-center`, `@top-right`, `@bottom-left`, `@bottom-center` e `@bottom-right`: literais e `counter(page)`/`counter(pages)` são aceitos; `none` e `normal` suprimem a caixa. O estilo vem da caixa base. A precedência é `:first` > lado > base; dentro do mesmo seletor prevalece a última regra. Use regras separadas das regras de margens espelhadas. Os lados exigem raiz LTR (#49); `!important` nos overrides não é suportado. Declarações de estilo com !important em caixas de margem base não são suportadas e são diagnosticadas.

```sh
echo '<style>@page {margin:30pt; @bottom-center {content:counter(page)}} @page :first {@bottom-center {content:none}} @page :left {@top-left {content:"Book"}} @page :right {@top-right {content:"Chapter"}} p {break-before:page}</style><p>A</p><p>B</p><p>C</p>' | ferrink render - -o book.pdf --strict --deterministic

```

## JavaScript inline opt-in

Compile com `cargo build --locked -p ferrink-cli --features javascript` e use `render` ou `inspect` com `--javascript`; na biblioteca, compile com a feature e defina `RenderOptions.javascript = true`. Use apenas entradas confiáveis. Após o parse, QuickJS embutido executa scripts clássicos inline na ordem do documento e drena microtarefas após cada script. `document.getElementById` permite alterar `textContent` somente em elementos existentes `div`, `span` ou `p` vazios ou com um nó de texto. Eventos locais usam `new Event(tipo)`, `addEventListener(tipo, função)` e `dispatchEvent`, sem propagação. Scripts externos são rejeitados. Rede, arquivos, timers, módulos, `Date` e `Math.random` ficam indisponíveis. Uma rejeição de promessa sem tratamento imediato interrompe o trabalho. Cada documento recebe um runtime novo, com interrupção cooperativa de 250 ms, heap JS de 16 MiB e stack de 256 KiB. Isso não é uma sandbox de produção; o worker exige autorização explícita para JavaScript.

```sh
cargo build --locked -p ferrink-cli --features javascript
printf '%s' '<p id="name">Before</p><script>document.getElementById("name").textContent = "After";</script>' > inline.html
target/debug/ferrink render inline.html -o inline.pdf --javascript
```

## Flex em coluna

O subconjunto de `display: flex; flex-direction: column` exige ambas as declarações no mesmo bloco. O contêiner deve ser filho direto de `body`, com filhos diretos que sejam blocos folha com conteúdo em linha e tamanhos automáticos. `gap` aceita comprimentos absolutos. Crescimento, encolhimento, quebra de linha, direção em linha, alinhamento e Grid não são suportados neste recorte (#35).

```sh
cat > flex.html <<'HTML'
<style>.stack { display: flex; flex-direction: column; gap: 10pt; } .stack > div { margin: 0; }</style>
<div class="stack"><div>First</div><div>Second</div></div>
HTML
ferrink render flex.html -o flex.pdf --strict
```

## Biblioteca Rust e CLI `ferrink`

O crate `ferrink` expõe a fachada pública enxuta em Rust (`render_html`, `Engine`, `EngineBuilder`, `RenderInput`, `RenderOptions`, `CompatibilityMode::{Strict, Compatible}`, `LayoutReport`, `validate_pdf`, `coverage_matrix`) sem expor representações internas das etapas do pipeline:

```rust
use ferrink::{Engine, RenderInput, RenderOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pdf = ferrink::render_html("<h1>Olá, Ferrink!</h1>")?;
    std::fs::write("hello.pdf", pdf.as_bytes())?;

    let engine = Engine::builder().build();
    let input = RenderInput::from_bytes("<p>Renderização configurada</p>".as_bytes());
    let output = engine.render(&input, &RenderOptions::default())?;
    std::fs::write("output.pdf", output.pdf.as_bytes())?;
    Ok(())
}
```

A fachada pública expõe `CancelToken`, `Engine::render_isolated` e políticas em `security`. A inspeção respeita cancelamento, deadlines e isolamento de cache por tenant.

A CLI autônoma `ferrink` oferece subcomandos para conversão de documentos, inspeção do sidecar JSON de layout, triagem básica de PDF e consulta da matriz de cobertura:

```bash
cargo run --locked -p ferrink-cli -- render input.html -o output.pdf --strict \
  --diagnostics-json diag.json --layout-json layout.json --preview-svg-dir previews/
cargo run --locked -p ferrink-cli -- inspect input.html -o layout.json --compatible
cargo run --locked -p ferrink-cli -- validate output.pdf --json
cargo run --locked -p ferrink-cli -- validate output.pdf --iso32000 --json
cargo run --locked -p ferrink-cli -- coverage --json
```

As prévias SVG são aproximadas: recortes são omitidos, imagens que não são JPEG usam marcadores, gradientes são aproximados e o texto usa fontes do visualizador. Os diagnósticos de prévia informam as três primeiras limitações; o PDF não é afetado.

`validate` verifica apenas o enquadramento e offsets de referências cruzadas clássicas. Um resultado positivo não comprova validade estrutural nem conformidade; fluxos xref são rejeitados. Use leitores PDF independentes para validação. Adicione `--iso32000` para analisar estruturalmente a cadeia de referências cruzadas (tabelas e fluxos), fluxos de objetos, comprimentos de fluxos, referências, a árvore de páginas e descritores de fontes; veja o [guia de conformidade ISO 32000](iso32000-conformance.md).

Para renderização e inspeção pela CLI, a entrada padrão respeita o limite padrão de 16 MiB para HTML. O comando de triagem de PDF lê no máximo 256 MiB de arquivo ou entrada padrão.

No workspace, `render-core` permanece como o crate interno de implementação (`Engine::render` descarta representações intermediárias entre etapas; `Engine::render_debug` retém `PipelineArtifacts` para testes micro/macro). Os crates seguem com `publish = false` e API pré-1.0 até a tag de lançamento `v0.1`. `NativeRenderer` implementa o trait `Renderer` para um caminho de arquivo explicitamente autorizado e reutiliza um `FontCatalog` imutável e um cache mutável limitado e endereçado por conteúdo entre jobs comuns; renderizações isoladas ou com tenant usam cache novo.

### Capacidades de nativo e limites explícitos

- **Pipeline:** 8 etapas separadas (`Input`, `Parsing`, `Normalization`, `Styles`, `Layout`, `Fragmentation`, `Drawing`, `Serialization`), gerando snapshots de representação intermediária (`PipelineArtifacts`) e erros tipados (`RenderError` com `ErrorCode`, `PipelineStage`, `SourceLocation` e lista de `Diagnostic`).
- **Entradas e encodings:** `RenderInput::HtmlBytes` e `RenderInput::HtmlFile` com encodings explícitos ou detectados automaticamente (`UTF-8`, `UTF-16LE`, `UTF-16BE`, `Windows-1252`, `ISO-8859-1`), detecção de BOM e leitura de `<meta charset>`. Encodings inválidos, bytes NUL e caracteres de controle não suportados falham com erro tipado.
- **Diagnósticos e modo estrito:** distingue `Supported`, `IgnoredByStandard` (propriedades CSS desconhecidas e valores CSS inválidos ignorados conforme a especificação CSS), `Unsupported` (recursos web válidos fora do escopo suportado, inclusive declarações não aplicadas cujo seletor não casa com nenhum elemento) e `Error`. `CompatibilityMode::Strict` (padrão) falha de forma fechada em qualquer diagnóstico `Error` ou `Unsupported` que afete o layout.
- **Subconjunto HTML e CSS (nativo):** cobre elementos documentais, textuais, de listas e tabulares (`html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `img`, `svg`, `a`, `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` com `colspan`/`rowspan`), seletores (`*`, tipo, `.class`, `#id`, combinadores ` `, `>`, `+`, `~`, atributos, `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty`), `style` inline, especificidade, `!important`, herança, shorthand `font`, `font-family`, `font-size` (`pt`/`px`/`mm`/`cm`/`in`/`em`/`%`), `font-weight`, `font-style` (mais oblíquo sintético `-12 deg`), `line-height`, `white-space`, `text-align` (`left`/`center`/`right`/`justify`), `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align` (inclusive `sub`/`super`), `color`, `opacity`, `display` (`block`/`inline`/`inline-block`/`list-item`/`table`/`none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background`/`background-color`, `border*` (`solid`/`dashed`/`dotted`/`double`), `border-radius`, `border-collapse`, `border-spacing`, `orphans`, `widows`, `column-count`/`column-width`/`column-gap`/`column-rule`, `table-layout`, `break-before`/`break-after`/`break-inside: auto|avoid|page`, `@page` (`size`, `margin`, `@top-*`/`@bottom-*` com `counter(page)` e `counter(pages)`), `@font-face` e `direction: ltr`. Consulte `render_core::coverage_matrix()` ou a [matriz de compatibilidade](compatibility.md).
- **Fontes, mídia, navegação e PDF:** empacota 11 faces TrueType fixadas de licença aberta (`DejaVu Sans`, `DejaVu Serif`, `DejaVu Sans Mono`, `Liberation Sans`) registradas em [assets/fonts/MANIFEST.json](../assets/fonts/MANIFEST.json) além de `@font-face`. Executa shaping com `harfrust`, quebra de linha UAX #14 (`unicode-linebreak`), incorpora imagens PNG (inclusive transparência `/SMask`) e JPEG, emite SVG em vetor puro (`rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, transformações, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`), incorpora todas as fontes utilizadas comprimidas com `/FlateDecode` (`Type0` / `CIDFontType2` / `/FontFile2`) e emite mapas `/ToUnicode`, anotações de links internos (`#id`) e externos (`https://`, `http://`, `mailto:`), marcadores `/Outlines` hierárquicos (`PageOptions::generate_bookmarks`) e metadados `/Info` (`author`, `subject`, `keywords`) a partir de `RenderOptions::clock`.
- **Segurança e limites:** recursos externos são negados por padrão (`DenyAllResolver`); `AuthorizedFileResolver` autoriza apenas arquivos canônicos listados explicitamente ou diretórios via `AuthorizedFileResolver::with_directory`. Limites cooperativos (`RenderLimits`) limitam bytes de entrada (16 MiB), nós DOM (200.000), profundidade do DOM (256), CSS (2 MiB), páginas (1.000), glifos (2.000.000), nós/profundidade SVG, imagens descomprimidas, PDF (128 MiB) e recursos secundários (4 MiB). Isolamento em nível de sistema operacional continua necessário para entradas não confiáveis.

O paginador repete cabeçalhos de tabela e divide linhas altas do corpo entre linhas de texto das células, respeitando `orphans`/`widows`, balanceamento em multicolunas e fluxos `display: inline-block`. A paginação retorna erro de recurso não suportado se o cabeçalho repetido não deixar espaço para o corpo ou se uma linha de texto não couber abaixo dele. Recursos restantes incluem Flex além do subconjunto em coluna, Grid além deste subconjunto, scripts além do subconjunto inline/formulários/canvas, perfis PDF/A e PDF/UA e bidi Unicode completo.

Blocos e limites entre linhas do corpo aceitam `break-before` e `break-after` com `page`, `avoid` ou `avoid-page`. Blocos e tabelas aceitam `break-inside: avoid`. Também são aceitos os aliases legados `page-break-*` e um único combinador de irmãos adjacentes (`A + B`).

Para executar o gate independente de PDF e o gate diferencial de `invoice` contra o WeasyPrint, instale `requirements.txt` (`pypdf==7.3.1`, `pypdfium2==5.15.2`, `Pillow==13.0.0`, `weasyprint==70.0`) em ambiente isolado, compile o `pdf-worker` e execute:

```bash
cargo build --locked --release -p ferrink-worker
python tests/native_pdf_validation.py
python tests/fidelity/invoice.py --output runs/invoice-report.json
python tests/fidelity/table.py --output runs/tables
python tests/table_fidelity.py --output runs/table-fidelity
python tests/real_document_validation.py --output runs/real-documents-report.json
```

Os gates validam estrutura, fontes incorporadas, `/ToUnicode`, imagens (`/SMask`), operadores SVG vetoriais, links (`/Annots`), marcadores (`/Outlines`), metadados `/Info`, extração e busca de texto, paridade visual, rejeição de PDFs truncados/corrompidos, rejeições em modo estrito e determinismo em sessão persistente usando `pypdf` e Google PDFium (`pypdfium2`), além de Poppler `pdftotext` quando instalado.

## Worker persistente

Compile com `cargo build --locked -p ferrink-worker` e inicie `target/debug/pdf-worker --native` (passe `--allow-asset-dir DIR` apenas quando folhas de estilo relativas, imagens ou fontes `@font-face` dentro de `DIR` forem explicitamente confiáveis). No modo padrão de benchmark, envie linhas JSON com caminhos absolutos e leia o tamanho decimal e os bytes PDF conforme o [protocolo](worker-protocol.md); uma falha de entrada ou renderização encerra o processo. Passe `--job-protocol` (`target/debug/pdf-worker --native --job-protocol`) para usar o enquadramento resiliente por trabalho (`ferrink-job-v1`), que retorna cabeçalhos estruturados de erro e diagnósticos sem encerrar a sessão do worker. `--delegate` oferece integração com outro processo e não é renderização nativa.

## Outras linguagens

Bindings para Python, JavaScript/TypeScript, C, Java, Go e .NET estão planejados, ainda não disponíveis. Qualquer linguagem capaz de iniciar subprocessos pode implementar o protocolo documentado; isso não constitui um SDK oficial. Os exemplos por linguagem serão acrescentados e testados junto com cada integração.

A biblioteca Rust oferece `Engine::render_profiled` para medir as etapas e o processamento de texto do documento. O argumento `measurement_cache` ativa ou desativa, para comparação, o cache de largura limitado a cada renderização. Renderizações normais usam o cache.

O texto nas margens de página precisa caber na margem superior ou inferior e no espaço horizontal. O renderizador retorna erro de fragmentação se o texto ultrapassar esse espaço ou sobrepor outra caixa na mesma margem.

## Worker de produção, sandbox e ferramentas de release

Para integração persistente em produção com recuperação de erro por job, backpressure, cancelamento, saída determinística, retentativas, métricas Prometheus/JSON e logs JSON sanitizados, use o protocolo de sessão (`--session`) ou execute dentro do sandbox de SO (`--sandbox`):

```bash
target/release/ferrink render input.html -o output.pdf --deterministic
target/release/pdf-worker --session --native --max-in-flight 4 --log-json --deterministic \
  --ops-max-attempts 2 --metrics-file runs/metrics.json --metrics-prometheus-file runs/metrics.prom
target/release/pdf-worker --sandbox --job-dir /tmp/job1 --require-net-ns -- target/release/pdf-worker --native
python -m bench.release generate-sbom --output runs/sbom.cdx.json
python -m bench.release rollout --binary target/release/pdf-worker --output runs/rollout-audit.json
```

Em Rust, `RenderOptions::subset_fonts` é `true` por padrão, incorporando subconjuntos TrueType determinísticos contendo apenas glifos usados e dependências compostas (fontes não-TrueType ou malformadas voltam para incorporação completa; defina `subset_fonts = false` para incorporar fontes completas quando `deterministic` for `false`). Defina `RenderOptions::deterministic = true` para saída reproduzível bit a bit (ordenação canônica de recursos via `BTreeMap`, remoção de timestamps voláteis, `/Producer` e `/Creator` normalizados, `/ID` determinístico via SHA-256 e subsetting TrueType determinístico obrigatório). Use `ferrink::security::sanitize_for_log` para redigir credenciais, tokens, URIs, e-mails, CPFs, SSNs e cartões válidos por Luhn antes de emitir logs operacionais.

Consulte [Resiliência e Integração de Produção](resilience-production.md) para políticas de segurança, limites e SLOs.

## Páginas espelhadas

O subconjunto de `@page :left` e `@page :right` permite definir `margin-left` e `margin-right` explicitamente em cada regra, com comprimentos absolutos não negativos. A soma horizontal de cada regra deve ser igual à da margem base. Na progressão LTR, páginas ímpares são `:right` e pares são `:left`. Os contadores e caixas de margem da regra base continuam em uso. Sobrescritas de margem vertical ou tamanho, outros estilos nas caixas de margem das regras laterais e páginas nomeadas não são suportadas. Isso não conclui o M9 (#9).

Regras laterais com `!important` são diagnosticadas como não suportadas. Com direção raiz RTL, `dir="auto"` ou cascata indeterminada, o modo estrito falha e o compatível usa as margens base com diagnóstico.

```sh
cat > facing.html <<'HTML'
<style>
@page { margin: 20pt; }
@page :left { margin-left: 30pt; margin-right: 10pt; }
@page :right { margin-left: 10pt; margin-right: 30pt; }
</style>
<p>Page 1</p><p style="break-before: page">Page 2</p>
HTML
ferrink render facing.html -o facing.pdf --strict
```

## Tamanho da página

O `@page size` nativo aceita `auto`, `portrait` ou `landscape` usando o tamanho configurado; um comprimento positivo produz um quadrado e dois definem largura e altura. Os tamanhos nomeados são `A3`, `A4`, `A5`, `B4`, `B5`, `JIS-B4`, `JIS-B5`, `letter`, `legal` e `ledger`; a orientação pode vir antes ou depois do nome. Valores inválidos são ignorados com diagnóstico. Seletores de página nomeada continuam não suportados. Veja o [exemplo executável](https://github.com/Ferrink-Oficial/ferrink/blob/main/crates/core/engine/examples/publishing/page-size.html).

```sh
ferrink render crates/core/engine/examples/publishing/page-size.html -o page-size.pdf
```

## Geometria de impressão (API Rust)

Configure `options.page.print` com `PrintOptions { bleed_pt: 9.0, crop_marks: true }` (importe `ferrink::options::PrintOptions`). O tamanho da página é o tamanho de corte. Uma sangria uniforme de 0–144 pt amplia `/BleedBox`; as marcas de corte adicionam 18,125 pt fora da sangria, com linhas pretas de 12 pt separadas 6 pt da borda da sangria. Aplica-se a todas as páginas sem alterar a paginação nem as coordenadas dos links. Sangria inválida ou não finita causa erro. O motor não estende a arte além da borda de corte; não se deve supor que isso crie sangria imprimível. CSS `bleed` e `marks`, conversão por ICC, conversão CMYK, separações e preflight profissional continuam sem suporte. Isso não declara conformidade com PDF/X ou produção gráfica.

```rust
use ferrink::options::{PrintOptions, RenderOptions};

let mut options = RenderOptions::default();
options.page.print = PrintOptions { bleed_pt: 9.0, crop_marks: true };
```

## Anexo XML opcional em Rust

Defina `RenderOptions::xml_attachment` como um `XmlAttachment` com nome ASCII simples terminado em `.xml`, bytes não vazios e um `XmlRelationship` (`Source`, `Data`, `Alternative` ou `Supplement`). O nome deve conter apenas letras ASCII, dígitos, `.`, `_` ou `-` e ter no máximo 255 bytes. Os bytes são limitados por `max_resource_bytes` e `max_pdf_bytes`. O emissor preserva os bytes, adiciona uma árvore de nomes de arquivos incorporados e `/AF` no catálogo, e mantém os destinos nomeados. O chamador deve validar XML, esquema, semântica fiscal e a relação exigida. Isto não implementa um perfil Factur-X/ZUGFeRD. Ainda faltam verificações de perfil e evidências independentes com veraPDF e validador fiscal. Não há alegação de conformidade.

Para um candidato experimental PDF/A-3b, defina `RenderOptions::pdfa3b_rgb_icc` com bytes ICC RGB fornecidos pelo chamador. Isso emite XMP e uma intenção de saída ICC; ICC isolado omite a identificação PDF/A. Apenas o cabeçalho ICC é verificado; valide o perfil e cada documento independentemente. Isso não comprova conformidade PDF/A. Exemplo executável: `cargo run -p render-core --example pdfa3b_candidate -- RGB.icc invoice.xml output.pdf`.

No Linux, verifique 2.000 páginas numeradas em paisagem com dois leitores e registre o tempo e o pico de memória em um diretório novo.

```bash
cargo build --locked -p render-core --example long_document
python tests/long_document_validation.py target/debug/examples/long_document runs/book
```

`text-align: start|end` lógico segue a direção resolvida de cada parágrafo, inclusive com herança e `dir="auto"`. Flexbox, Grid, posicionamento, propriedades CSS customizadas, `unicode-bidi` e propriedades lógicas de caixa continuam incompletos. O modo estrito informa recursos não suportados reconhecidos em regras comuns; diagnósticos de variáveis em @page e caixas de margem permanecem incompletos; isso não comprova conformidade WPT ou conclusão de M8.

```html
<p dir="rtl" style="text-align: start">שלום Hello</p>
```

## Variáveis CSS

Use propriedades personalizadas em regras comuns e estilos inline. `color`, `font-size`, `width`, `margin-left`.

Declare tokens globais em `:root`, `html:root` ou `html`. A pseudoclasse só seleciona o elemento raiz e tem a especificidade de uma classe. A raiz transmite aos descendentes as variáveis, a cor e o tamanho da fonte calculados. O motor não cria uma caixa para a raiz. Combinações de `:root` com combinadores e dimensões da raiz via `var()` recebem diagnóstico. O modo estrito rejeita usos diagnosticados como não suportados. O modo compatível registra o diagnóstico e continua.

`font-size: ...rem` ainda não é suportado. Quando a declaração vence a cascata, o modo estrito rejeita e o compatível registra diagnóstico e herda o tamanho do pai. Uma declaração substituída não gera esse diagnóstico.

```css
:root { --brand: #004488; --size: 12pt; color: var(--brand); font-size: var(--size) }
p { color: var(--accent, var(--brand)); font-size: var(--size) }
```

Os nomes diferenciam maiúsculas e minúsculas. A cascata considera especificidade, ordem e `!important`. Cada elemento herda os valores já calculados no pai. Uma referência em um fallback também participa da detecção de ciclos. Um ciclo invalida seus membros. Uma variável ausente ou cíclica usa o fallback disponível. Um valor definido, mas inválido para a propriedade de destino, não usa o fallback. Se a declaração vencedora for inválida no cálculo, cor e tamanho da fonte voltam ao valor herdado, largura a `auto` e margem esquerda a zero.

Use um único valor simples ou uma chamada completa de `var()`. Limites por elemento de 64 nomes, 128 bytes por nome ASCII, 1.024 bytes por valor e 16 chamadas aninhadas por expressão. A integração não cobre concatenação, listas, `calc()`, direção, `@page` ou caixas de margem. Mantenha essas declarações literais.

Compare duas páginas com o Chromium, incluindo carimbo fixo, links e cores.

```sh
python tests/design_tokens.py target/debug/ferrink
python tests/design_tokens.py target/debug/ferrink --root
```
