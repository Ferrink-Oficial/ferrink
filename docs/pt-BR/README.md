# PDF Render Bench

Base de desenvolvimento para um motor Rust de HTML para PDF, com WeasyPrint e Chromium como referências. O benchmark mede fidelidade, latência, vazão, CPU, memória e custo estimado.

**Estado atual:** há um renderizador nativo experimental para texto simples, sem CSS ou tabelas, além da infraestrutura de benchmark e integração. Ele ainda não renderiza os documentos do corpus. As medições existentes comparam os motores de referência e não demonstram vantagem de desempenho do motor Rust.

Consulte a [esteira experimental para M1](../esteira-m1.md) para execução e revisão de tarefas.

Consulte o [guia de uso atual](../uso.md) e o [roadmap](../roadmap.md) para marcos, critérios de conclusão e referências.

## Primeiro marco

Construir um caminho nativo para uma fatura e tabelas longas, com suporte explícito ao HTML e CSS necessários para esses documentos. O candidato deve passar pelo protocolo existente, preservar texto e paginação e rejeitar recursos ainda não suportados com diagnóstico. Depois, comparar fidelidade, latência, vazão e memória com as referências no mesmo ambiente. A prioridade e os critérios de promoção estão em [arquitetura](../architecture.md) e [qualidade](../quality.md).

| Caminho | Conteúdo |
|---|---|
| [`crates/render-core`](../../crates/render-core) | Contrato Rust para motores e validação básica da resposta PDF |
| [`crates/pdf-worker`](../../crates/pdf-worker) | Worker persistente que valida o protocolo e chama um renderizador externo |
| [`pdfbench`](../../pdfbench) | Corpus e benchmark Python, com adaptadores de referência |
| [`baseline`](../../baseline/README.md) | Medições históricas por documento e carga mista |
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

O caminho experimental `pdf-worker --native` usa o mesmo protocolo, mas aceita apenas HTML sem atributos, com `html`, `head`, `title`, `body`, `div`, `p` e `br`. Renderiza texto Windows-1252 em Helvetica, em páginas A4, com quebra de linha por avanços de Helvetica. Rejeita CSS, tabelas, imagens, scripts, atributos e caracteres fora dessa codificação. Ainda não oferece fidelidade de navegador, incorporação de fontes nem suporte ao corpus; não é adequado para produção. Consulte o [protocolo](../worker-protocol.md) para executar o worker.

Os workflows de [PR e push](../../.github/workflows/checks.yml) e de [corpus completo](../../.github/workflows/benchmark.yml) implementam os gates locais de integração. O [plano de qualidade e publicação](../quality.md) define os critérios para promover um motor quando houver uma versão nativa.
