# Uso atual da engine

A **engine** é o motor de renderização; a **biblioteca** é a interface Rust que o incorpora; o **worker** é o executável com protocolo de entrada e saída. As funcionalidades abaixo descrevem o motor nativo M1 implementado e seus limites explícitos, não os recursos planejados para [M2–M11 no roadmap](roadmap.md).

## Biblioteca Rust

No workspace, `render-core` expõe a fachada M1 `Engine` (`RenderInput`, `InputEncoding`, `RenderOptions`, `PageOptions`, `CompatibilityMode`, `RenderLimits`, `DenyAllResolver`, `AuthorizedFileResolver`, `FontCatalog`, `coverage_matrix`), além dos auxiliares de compatibilidade `native::render_html` e `native::NativeRenderer`:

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

### Capacidades de M1 e limites explícitos

- **Pipeline:** 8 etapas separadas (`Input`, `Parsing`, `Normalization`, `Styles`, `Layout`, `Fragmentation`, `Drawing`, `Serialization`), gerando snapshots de representação intermediária (`PipelineArtifacts`) e erros tipados (`RenderError` com `ErrorCode`, `PipelineStage`, `SourceLocation` e lista de `Diagnostic`).
- **Entradas e encodings:** `RenderInput::HtmlBytes` e `RenderInput::HtmlFile` com encodings explícitos ou detectados automaticamente (`UTF-8`, `UTF-16LE`, `UTF-16BE`, `Windows-1252`, `ISO-8859-1`), detecção de BOM e leitura de `<meta charset>`. Encodings inválidos, bytes NUL e caracteres de controle não suportados falham com erro tipado.
- **Diagnósticos e modo estrito:** distingue `Supported`, `IgnoredByStandard` (propriedades CSS desconhecidas e valores CSS inválidos ignorados conforme a especificação CSS), `Unsupported` (recursos web válidos fora do escopo de M1, inclusive declarações não aplicadas cujo seletor não casa com nenhum elemento) e `Error`. `CompatibilityMode::Strict` (padrão) falha de forma fechada em qualquer diagnóstico `Error` ou `Unsupported` que afete o layout.
- **Subconjunto HTML e CSS (M1):** cobre elementos documentais e textuais (`html`, `head`, `meta`, `title`, `style`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`), seletores simples (`*`, tipo, `.class`, `#id`, listas), `style` inline, especificidade, herança, `font-family`, `font-size` (`pt`/`px`/`em`/`%`), `font-weight`, `font-style`, `line-height`, `white-space` (`normal`/`pre`/`pre-wrap`/`nowrap`), `text-align` (`left`/`center`/`right`), `color`, `margin*` e `direction: ltr`. Consulte `render_core::coverage_matrix()` para a matriz versionada de M1.
- **Fontes, shaping e PDF:** empacota 11 faces TrueType fixadas de licença aberta (`DejaVu Sans`, `DejaVu Serif`, `DejaVu Sans Mono`, `Liberation Sans`) registradas em [assets/fonts/MANIFEST.json](../assets/fonts/MANIFEST.json). Executa shaping com `rustybuzz` (kerning, ligaduras OpenType, clusters NFC/NFD, fallback por caractere), quebra de linha UAX #14 (`unicode-linebreak`), divisão de palavras maiores que a largura por fronteira de cluster sem perder ou duplicar texto, incorpora todas as fontes utilizadas comprimidas com `/FlateDecode` (`Type0` / `CIDFontType2` / `/FontFile2`) e emite mapas `/ToUnicode` (ISO 32000-2) e metadados `/Info` determinísticos a partir de `RenderOptions::clock`.
- **Segurança e limites:** recursos externos são negados por padrão (`DenyAllResolver`); `AuthorizedFileResolver` autoriza apenas arquivos canônicos listados explicitamente. Limites cooperativos (`RenderLimits`) limitam bytes de entrada (16 MiB), nós DOM (200.000), profundidade do DOM (256), CSS (2 MiB), páginas (1.000), glifos (2.000.000), PDF (128 MiB) e recursos secundários (4 MiB). Isolamento em nível de sistema operacional continua necessário para entradas não confiáveis.
- **Fora de M1 (marcos posteriores):** box model CSS (`width`, `height`, `padding`, `border`, `background`, `display: flex/grid`, `box-sizing`) e tabelas pertencem a M2–M3; imagens e SVG pertencem a M4; algoritmo bidirecional Unicode completo (`rtl`/árabe/hebraico) pertence a M8. O corpus atual do `pdfbench` (`invoice`, `table-*`) é rejeitado em modo `Strict` até M2–M3.

Para executar o gate independente de M1 com dois leitores, instale `requirements.txt` (`pypdf==7.3.1`, `pypdfium2==5.15.2`, `Pillow==13.0.0`) em ambiente isolado, compile o `pdf-worker` e execute:

```bash
cargo build --locked --release -p pdf-worker
python tests/native_pdf_validation.py
```

O gate valida estrutura, fontes incorporadas, `/ToUnicode`, extração e busca de texto, rasterização sem overflow de margens, rejeição de PDFs truncados/corrompidos pelos próprios leitores, rejeições em modo estrito e determinismo em sessão persistente usando `pypdf` e Google PDFium (`pypdfium2`), além de Poppler `pdftotext` quando instalado.

## Worker persistente

Compile com `cargo build --locked -p pdf-worker` e inicie `target/debug/pdf-worker --native`. Envie linhas JSON com caminhos absolutos e leia o tamanho decimal e os bytes PDF conforme o [protocolo](worker-protocol.md). A saída padrão é binária enquadrada, não um arquivo PDF direto. Uma falha de entrada ou renderização encerra o processo. `--delegate` oferece integração com outro processo e não é renderização nativa.

## Outras linguagens

Bindings para Python, JavaScript/TypeScript, C, Java, Go e .NET estão planejados, ainda não disponíveis. Qualquer linguagem capaz de iniciar subprocessos pode implementar o protocolo documentado; isso não constitui um SDK oficial. Os exemplos por linguagem serão acrescentados e testados junto com cada integração.
