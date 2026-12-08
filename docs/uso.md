# Uso atual da engine

A **engine** é o motor de renderização; a **biblioteca** é a interface Rust que o incorpora; o **worker** é o executável com protocolo de entrada e saída. As funcionalidades abaixo descrevem somente o protótipo existente, não os recursos planejados no [roadmap](roadmap.md).

## Biblioteca Rust

No workspace, `render-core` expõe `native::render_html` e `native::NativeRenderer`. Exemplo com a dependência local `render-core`:

```rust
use render_core::native::render_html;

fn main() -> Result<(), Box<dyn std::error::Error>> {
let pdf = render_html("<p>Olá, mundo!</p>")?;
std::fs::write("saida.pdf", pdf.as_bytes())?;
Ok(())
}
```

O crate ainda não está publicado e sua API é experimental. `NativeRenderer` também implementa o trait `Renderer`, recebendo um caminho de arquivo. O protótipo não implementa CSS, atributos, tabelas, imagens ou scripts; textos fora de Windows-1252 são rejeitados. O tratamento de espaços e quebras é simplificado e a fonte Helvetica não é incorporada. Não é adequado para produção nem para o corpus atual. `NativeRenderer` lê diretamente o caminho informado: ainda não existe sandbox nem limites de entrada, CPU ou memória. Não use caminhos ou conteúdo não confiáveis sem isolamento externo adequado.

### Medição e limites do texto nativo

A largura disponível é 511 pt em uma página de 595 pt, com margens de 42 pt e Helvetica de 10 pt. A quebra soma avanços fixos da Helvetica padrão em unidades de 1/1000 em, sem kerning; palavras longas são divididas por byte Windows-1252. Espaços ASCII consecutivos são reduzidos a um, espaços nas bordas de linhas são descartados e quebras vazias não são preservadas. Espaços não ASCII não são oportunidades de quebra. A tabela usa as métricas `WX` do [AFM Helvetica 002.000 da Adobe](https://github.com/foliojs/pdfkit/blob/master/lib/font/data/Helvetica.afm), mapeadas para WinAnsiEncoding; a [especificação AFM da Adobe](https://adobe-type-tools.github.io/font-tech-notes/pdfs/5004.AFM_Spec.pdf) define essas unidades. A fonte não é incorporada: o leitor PDF pode substituí-la, com diferenças visuais, e a métrica não garante limites das formas desenhadas (ink bounds).

Não há seleção de fontes, shaping, kerning, bidi ou suporte Unicode geral. Caracteres fora de Windows-1252 e caracteres de controle não suportados são rejeitados, e caracteres especiais podem ter representação ou extração diferente entre leitores. O PDF usa WinAnsiEncoding sem mapa ToUnicode: a extração depende do leitor e não é garantida para todos os caracteres. M1 continua aberto.

Para uma verificação independente limitada, instale `pypdf==7.3.1` e `reportlab==5.1.3` em ambiente isolado, execute `cargo build --locked --release -p pdf-worker` e `python tests/native_pdf_validation.py`. O teste usa `pypdf` para estrutura e extração, e ReportLab para conferir as larguras; não é o gate visual ou de dois leitores de M1.

## Worker persistente

Compile com `cargo build --locked -p pdf-worker` e inicie `target/debug/pdf-worker --native`. Envie linhas JSON com caminhos absolutos e leia o tamanho decimal e os bytes PDF conforme o [protocolo](worker-protocol.md). A saída padrão é binária enquadrada, não um arquivo PDF direto. Uma falha de entrada ou renderização encerra o processo. `--delegate` oferece integração com outro processo e não é renderização nativa.

## Outras linguagens

Bindings para Python, JavaScript/TypeScript, C, Java, Go e .NET estão planejados, ainda não disponíveis. Qualquer linguagem capaz de iniciar subprocessos pode implementar o protocolo documentado; isso não constitui um SDK oficial. Os exemplos por linguagem serão acrescentados e testados junto com cada integração.
