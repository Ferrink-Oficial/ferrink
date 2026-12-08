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

O crate ainda não está publicado e sua API é experimental. `NativeRenderer` também implementa o trait `Renderer`, recebendo um caminho de arquivo. O protótipo não implementa CSS, atributos, tabelas, imagens ou scripts; textos fora de Windows-1252 são rejeitados. O tratamento de espaços e quebras é simplificado, a fonte Helvetica não é incorporada e as larguras são aproximadas. Não é adequado para produção nem para o corpus atual. `NativeRenderer` lê diretamente o caminho informado: ainda não existe sandbox nem limites de entrada, CPU ou memória. Não use caminhos ou conteúdo não confiáveis sem isolamento externo adequado.

## Worker persistente

Compile com `cargo build --locked -p pdf-worker` e inicie `target/debug/pdf-worker --native`. Envie linhas JSON com caminhos absolutos e leia o tamanho decimal e os bytes PDF conforme o [protocolo](worker-protocol.md). A saída padrão é binária enquadrada, não um arquivo PDF direto. Uma falha de entrada ou renderização encerra o processo. `--delegate` oferece integração com outro processo e não é renderização nativa.

## Outras linguagens

Bindings para Python, JavaScript/TypeScript, C, Java, Go e .NET estão planejados, ainda não disponíveis. Qualquer linguagem capaz de iniciar subprocessos pode implementar o protocolo documentado; isso não constitui um SDK oficial. Os exemplos por linguagem serão acrescentados e testados junto com cada integração.
