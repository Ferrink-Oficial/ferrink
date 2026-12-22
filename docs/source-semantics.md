# Inventário semântico da fonte

A função interna `render_core::semantics::source_semantics` recebe um `ParsedDom` limitado produzido por `parse::parse_input`. Ela retorna uma árvore na ordem da fonte HTML com papéis PDF candidatos, `lang` herdado, texto e `alt` de imagens. Alternativas ausentes e vazias permanecem distintas. O inventário exclui conteúdo de head, script, style e template e ignora nós de texto que contêm somente espaços.

Esta é uma base para o [M7](roadmap/documents-performance-production-pdf.md#pdf-especializado), não um recurso de PDF marcado ou validador PDF/UA. Não calcula visibilidade CSS, semântica ARIA, conteúdo gerado, associações de tabela, paginação ou ordem final de leitura. Não altera o PDF e não demonstra acessibilidade ou conformidade. O mapeamento é provisório e não emite `/StructTreeRoot`, conteúdo marcado ou anotações. PDF/UA-1 e PDF/UA-2, validação automatizada e revisão humana com tecnologia assistiva continuam pendentes.

Os exemplos executáveis e testes de regressão estão em `crates/core/engine/tests/source_semantics.rs`; execute `cargo test -p render-core --test source_semantics`.
