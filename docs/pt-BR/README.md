# PDF Render Bench

Base de desenvolvimento para um motor Rust de HTML para PDF, com WeasyPrint e Chromium como referências. O benchmark mede fidelidade, latência, vazão, CPU, memória e custo estimado.

**Estado atual:** o renderizador nativo implementa os fundamentos, fatura e paginação com pipeline modular de 8 etapas, encodings explícitos, fontes TrueType incorporadas (`DejaVu` e `Liberation Sans` em `assets/fonts`), shaping OpenType (`harfrust`), quebra de linha UAX #14, mapas `/ToUnicode`, cascata CSS (incluindo shorthand `font`), box model (`box-sizing`, larguras, padding, margens, bordas sólidas e fundos), tabelas com `table-layout: fixed` e `border-collapse`, `@page` com caixas de margem (`counter(page)`/`counter(pages)`), diagnósticos em modo estrito, limites explícitos e negação de recursos externos por padrão. O motor nativo já renderiza a fixture `invoice` do corpus com fidelidade validada frente ao WeasyPrint (`tests/invoice_validation.py`), e renderiza as tabelas longas de paginação com verificações em dois leitores e comparação de cada página com o WeasyPrint (`tests/table_fidelity.py`). Imagens/SVG de recursos para documentos reais e scripts/bidi de compatibilidade web seguem incompletos. Cabeçalhos se repetem nas páginas seguintes, e linhas altas do corpo são divididas entre linhas de texto das células. As medições existentes comparam os motores de referência e não demonstram vantagem de desempenho do motor Rust.

Consulte a [esteira experimental de desenvolvimento](../development-pipeline.md) para execução e revisão de tarefas.

Consulte o [guia de uso atual](../usage.md) e o [roadmap](../roadmap.md) para marcos, critérios de conclusão e referências.

## Primeiro marco

Construir um caminho nativo para uma fatura e tabelas longas, com suporte explícito ao HTML e CSS necessários para esses documentos. O candidato deve passar pelo protocolo existente, preservar texto e paginação e rejeitar recursos ainda não suportados com diagnóstico. Depois, comparar fidelidade, latência, vazão e memória com as referências no mesmo ambiente. A prioridade e os critérios de promoção estão em [arquitetura](../architecture.md) e [qualidade](../quality.md).

| Caminho | Conteúdo |
|---|---|
| [`crates/render-core`](../../crates/render-core) | Contrato Rust para motores e validação básica da resposta PDF |
| [`crates/pdf-worker`](../../crates/pdf-worker) | Worker persistente que valida o protocolo e chama um renderizador externo |
| [`pdfbench`](../../pdfbench) | Corpus e benchmark Python, com adaptadores de referência |
| [`baseline`](baseline.md) | Medições históricas por documento e carga mista |
| [`docs`](..) | Arquitetura, protocolo e critérios de qualidade e publicação |

## Executar localmente

Siga a [instalação do benchmark](../benchmark.md#instalação) para configurar Python, Chromium e Poppler. O workspace Rust usa o toolchain fixado em [rust-toolchain.toml](../../rust-toolchain.toml).

```bash
python -m pdfbench corpus
python -m pdfbench verify --tag quick
python -m pdfbench run --tag quick --cpus 1 --workers 1 --jobs 10 --repeat 1
```

Se `corpus/` já existir, reaproveite-o ou gere um novo diretório com `python -m pdfbench corpus --output outro-corpus`. Os relatórios ficam em `runs/`. Consulte o [guia do benchmark](../benchmark.md) para carga mista, perfis e relatórios.

## Validar a integração Rust

```bash
cargo test --locked --workspace
cargo build --locked --release -p pdf-worker
python -m pdfbench verify --engine candidate --strict --tag quick \
  --candidate './target/release/pdf-worker --delegate python -m pdfbench.reference_worker'
```

O teste envia os documentos pelo executável Rust e usa WeasyPrint para renderizar. Ele valida a integração e a fidelidade em trânsito. A evolução do layout nativo está descrita na [arquitetura](../architecture.md).

O caminho `pdf-worker --native` usa o mesmo protocolo e executa o pipeline nativo com fontes TrueType incorporadas, UTF-8/UTF-16/Windows-1252/ISO-8859-1, CSS de texto, caixas e tabelas fixas, `@page` com contadores, shaping e `/ToUnicode`, validado por dois leitores independentes (`pypdf` e `pypdfium2`) e comparação geométrica/visual de `invoice` contra o WeasyPrint (`tests/invoice_validation.py`). Ele ainda rejeita imagens/SVG, scripts e textos RTL/bidi em modo estrito; não é adequado para produção. Consulte o [protocolo](../worker-protocol.md) e o [guia de uso](../usage.md).

Os workflows de [PR e push](../../.github/workflows/checks.yml) e de [corpus completo](../../.github/workflows/benchmark.yml) implementam os gates locais de integração. O [plano de qualidade e publicação](../quality.md) define os critérios para promover um motor quando houver uma versão nativa.
