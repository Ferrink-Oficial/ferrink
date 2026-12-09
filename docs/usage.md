# Uso atual da engine

A **engine** é o motor de renderização; a **biblioteca** é a interface Rust que o incorpora; o **worker** é o executável com protocolo de entrada e saída. Este guia descreve o motor nativo e seus limites atuais. Os recursos planejados estão no [roadmap](roadmap.md).

## Biblioteca Rust

No workspace, `render-core` expõe a fachada `Engine` (`RenderInput`, `InputEncoding`, `RenderOptions`, `PageOptions`, `CompatibilityMode`, `RenderLimits`, `DenyAllResolver`, `AuthorizedFileResolver`, `FontCatalog`, `coverage_matrix`), além dos auxiliares de compatibilidade `native::render_html` e `native::NativeRenderer`:

```rust
use render_core::{Engine, RenderInput, RenderOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let engine = Engine::default();
    let input = RenderInput::from_bytes("<p>Olá, mundo!</p>".as_bytes());
    let output = engine.render(&input, &RenderOptions::default())?;
    std::fs::write("output.pdf", output.pdf.as_bytes())?;
    Ok(())
}
```

O auxiliar de compatibilidade para texto simples continua disponível para strings HTML UTF-8:

```rust
use render_core::native::render_html;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pdf = render_html("<p>Olá, mundo!</p>")?;
    std::fs::write("saida.pdf", pdf.as_bytes())?;
    Ok(())
}
```

O crate ainda não está publicado e sua API é pré-1.0. `NativeRenderer` implementa o trait `Renderer` para um caminho de arquivo explicitamente autorizado e reutiliza um `FontCatalog` imutável entre jobs sem estado mutável compartilhado.

### Capacidades de nativo e limites explícitos

- **Pipeline:** 8 etapas separadas (`Input`, `Parsing`, `Normalization`, `Styles`, `Layout`, `Fragmentation`, `Drawing`, `Serialization`), gerando snapshots de representação intermediária (`PipelineArtifacts`) e erros tipados (`RenderError` com `ErrorCode`, `PipelineStage`, `SourceLocation` e lista de `Diagnostic`).
- **Entradas e encodings:** `RenderInput::HtmlBytes` e `RenderInput::HtmlFile` com encodings explícitos ou detectados automaticamente (`UTF-8`, `UTF-16LE`, `UTF-16BE`, `Windows-1252`, `ISO-8859-1`), detecção de BOM e leitura de `<meta charset>`. Encodings inválidos, bytes NUL e caracteres de controle não suportados falham com erro tipado.
- **Diagnósticos e modo estrito:** distingue `Supported`, `IgnoredByStandard` (propriedades CSS desconhecidas e valores CSS inválidos ignorados conforme a especificação CSS), `Unsupported` (recursos web válidos fora do escopo suportado, inclusive declarações não aplicadas cujo seletor não casa com nenhum elemento) e `Error`. `CompatibilityMode::Strict` (padrão) falha de forma fechada em qualquer diagnóstico `Error` ou `Unsupported` que afete o layout.
- **Subconjunto HTML e CSS (nativo):** cobre elementos documentais, textuais e tabulares (`html`, `head`, `meta`, `title`, `style`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `table`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` com `colspan="1"`/`rowspan="1"`), seletores simples (`*`, tipo, `.class`, `#id`, listas), `style` inline, especificidade, `!important`, herança, shorthand `font`, `font-family`, `font-size` (`pt`/`px`/`mm`/`cm`/`in`/`em`/`%`), `font-weight`, `font-style`, `line-height`, `white-space`, `text-align`, `color`, `display`, `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background`/`background-color`, `border*` sólido, `border-collapse`, `table-layout`, `vertical-align`, `break-after`/`break-inside: auto|avoid`, `@page` (`size`, `margin`, `@top-*`/`@bottom-*` com `counter(page)` e `counter(pages)`) e `direction: ltr`. Consulte `render_core::coverage_matrix()` para a matriz versionada de nativo.
- **Fontes, shaping e PDF:** empacota 11 faces TrueType fixadas de licença aberta (`DejaVu Sans`, `DejaVu Serif`, `DejaVu Sans Mono`, `Liberation Sans`) registradas em [assets/fonts/MANIFEST.json](../assets/fonts/MANIFEST.json). Executa shaping com `harfrust` (kerning, ligaduras OpenType, clusters NFC/NFD, fallback por caractere), quebra de linha UAX #14 (`unicode-linebreak`), divisão de palavras maiores que a largura por fronteira de cluster sem perder ou duplicar texto, emite preenchimentos (`re f`) e traços de borda (`m l S`), incorpora todas as fontes utilizadas comprimidas com `/FlateDecode` (`Type0` / `CIDFontType2` / `/FontFile2`) e emite mapas `/ToUnicode` (ISO 32000-2) e metadados `/Info` determinísticos a partir de `RenderOptions::clock`.
- **Segurança e limites:** recursos externos são negados por padrão (`DenyAllResolver`); `AuthorizedFileResolver` autoriza apenas arquivos canônicos listados explicitamente. Limites cooperativos (`RenderLimits`) limitam bytes de entrada (16 MiB), nós DOM (200.000), profundidade do DOM (256), CSS (2 MiB), páginas (1.000), glifos (2.000.000), PDF (128 MiB) e recursos secundários (4 MiB). Isolamento em nível de sistema operacional continua necessário para entradas não confiáveis.

O paginador repete cabeçalhos de tabela e divide linhas altas do corpo entre linhas de texto das células. A paginação retorna erro de recurso não suportado se o cabeçalho repetido não deixar espaço para o corpo ou se uma linha de texto não couber abaixo dele. O gate de fidelidade do CI verifica as duas tabelas longas frente ao WeasyPrint em dois leitores. Outros recursos posteriores incluem `orphans`, `widows`, flex/grid, colunas, mesclagem de células, imagens, SVG e bidi Unicode completo.

Blocos e limites entre linhas do corpo aceitam `break-before` e `break-after` com `page`, `avoid` ou `avoid-page`. Blocos e tabelas aceitam `break-inside: avoid`. Também são aceitos os aliases legados `page-break-*` e um único combinador de irmãos adjacentes (`A + B`).

Para executar o gate independente de PDF e o gate diferencial de `invoice` contra o WeasyPrint, instale `requirements.txt` (`pypdf==7.3.1`, `pypdfium2==5.15.2`, `Pillow==13.0.0`, `weasyprint==70.0`) em ambiente isolado, compile o `pdf-worker` e execute:

```bash
cargo build --locked --release -p pdf-worker
python tests/native_pdf_validation.py
python tests/invoice_validation.py --output runs/invoice-report.json
```

O gate valida estrutura, fontes incorporadas, `/ToUnicode`, extração e busca de texto, rasterização sem overflow de margens, rejeição de PDFs truncados/corrompidos pelos próprios leitores, rejeições em modo estrito e determinismo em sessão persistente usando `pypdf` e Google PDFium (`pypdfium2`), além de Poppler `pdftotext` quando instalado.

## Worker persistente

Compile com `cargo build --locked -p pdf-worker` e inicie `target/debug/pdf-worker --native`. Envie linhas JSON com caminhos absolutos e leia o tamanho decimal e os bytes PDF conforme o [protocolo](worker-protocol.md). A saída padrão é binária enquadrada, não um arquivo PDF direto. Uma falha de entrada ou renderização encerra o processo. `--delegate` oferece integração com outro processo e não é renderização nativa.

## Outras linguagens

Bindings para Python, JavaScript/TypeScript, C, Java, Go e .NET estão planejados, ainda não disponíveis. Qualquer linguagem capaz de iniciar subprocessos pode implementar o protocolo documentado; isso não constitui um SDK oficial. Os exemplos por linguagem serão acrescentados e testados junto com cada integração.

A biblioteca Rust oferece `Engine::render_profiled` para medir as etapas e o processamento de texto do documento. O argumento `measurement_cache` ativa ou desativa, para comparação, o cache de largura limitado a cada renderização. Renderizações normais usam o cache.

O texto nas margens de página precisa caber na margem superior ou inferior e no espaço horizontal. O renderizador retorna erro de fragmentação se o texto ultrapassar esse espaço ou sobrepor outra caixa na mesma margem.
