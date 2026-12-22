# Qualidade e publicação

## Gates configurados

| Workflow | Roda | Gate e saída |
|---|---|---|
| [Checks](../.github/workflows/checks.yml) | PR e push em `main` | Formatação, Clippy, testes Rust/Python, gate independente de PDF nativo com dois leitores (`tests/native_pdf_validation.py` com `pypdf`, `pypdfium2` e Poppler), gate diferencial de `invoice` contra WeasyPrint (`tests/fidelity/invoice.py` com `tests/invoice_thresholds.json`), gate M6 de resiliência/isolamento/sessão/release (`tests/resilience_validation.py`), gate estrutural ISO 32000 (`tests/iso32000_validation.py` com qpdf), política de dependências e teste diferencial estrito pelo binário Rust com WeasyPrint como delegado. Os relatórios de fidelidade, resiliência e ISO 32000 ficam nos artefatos. |
| [Benchmark corpus](../.github/workflows/benchmark.yml) | Agenda ou execução manual | Verificação semântica de todo o corpus em WeasyPrint e Chromium e comparação estrita pelo worker Rust. Publica métricas de carga mista e diferenças visuais. |
| [Fuzzing](../.github/workflows/fuzz.yml) | Agenda semanal ou manual | Execuções com tempo limitado de `cargo-fuzz` em Rust nightly nos 5 alvos (`fuzz_html_render`, `fuzz_css_styles`, `fuzz_svg_vector`, `fuzz_table_pagination`, `fuzz_asset_decoders`) com dicionários e corpus semente. |
| [Determinismo multiplataforma](../.github/workflows/determinism.yml) | PR, push em `main` (ignorando alterações apenas de documentação) ou manual | Emite PDFs determinísticos em `ubuntu-24.04`, `windows-latest`, `macos-15` e `wasm32-wasip1` (`wasmtime`) e verifica paridade SHA-256 byte a byte entre todos os alvos. |

O teste estrito do PR compara a saída de referência com a saída transferida pelo worker. Os tempos em runners compartilhados servem para diagnóstico. Use um runner dedicado e configuração fixa de CPU, memória, fontes e versões para avaliar regressões de tempo e custo.

## Regressão de memória do worker

No Linux, compile o worker em release e execute `python3 tools/validation/worker_memory.py --output runs/worker-memory/results.json`. Após 50 jobs de aquecimento, a verificação executa 3.000 jobs sequenciais em um processo `--job-protocol`: carta do corpus com assets autorizados, CSS não suportado e arquivo ausente. Todas as respostas são verificadas; PDFs bem-sucedidos devem ter bytes idênticos. São registrados RSS após cada job e pico de RSS informado pelo kernel. Os limites predefinidos são pico de 256 MiB e crescimento máximo de 32 MiB entre os máximos dos primeiros e últimos 1.000 jobs medidos. O JSON registra cada amostra e erros. É uma regressão Linux para essa carga, não um limite imposto de recursos, medição do pico de outros processos ou prova para entradas arbitrárias. Timeout e medições ausentes reprovam a verificação.


## Gates para promover o motor nativo

- **Fidelidade.** Homologar por versão de template. Conferir texto, paginação, cabeçalhos, ordem e geometria. Aplicar limites de diferenças visuais escolhidos para aquele template. Verificar que recursos fora da cobertura geram um diagnóstico. Quando PDF/A ou PDF/UA fizer parte do contrato, incluir os validadores do perfil exigido.
- **Resiliência.** Exercitar HTML/CSS/assets inválidos com fuzzing e testar duplicatas, timeout, encerramento do processo e falha depois da gravação. Para a integração Azure, verificar a escrita condicional e a identidade gerenciada sem acesso além dos recursos do worker.
- **Desempenho.** Comparar com o motor compatível de menor custo. Rodar cargas curtas, longas, mistas e em rajadas. Medir p95 de ponta a ponta, pico de memória do contêiner, primeiras execuções, falhas e fallback. Como alvo inicial, buscar redução de 20% no custo por mil PDFs válidos sem piorar o p95. Essa meta será recalibrada com templates e tráfego reais.
- **Release.** Publicar imagem por digest com SBOM. Exercitar o candidato em modo sombra, liberar por versão de template e canário e manter o último motor homologado para rollback. A ativação de CD para Azure depende da assinatura, identidades, registro e ambiente de destino.

As automações atuais geram artefatos de validação. A publicação de imagens e a troca de tráfego entram no pipeline quando houver um worker nativo homologado e infraestrutura de destino.

Execute `python tests/fidelity/table.py --output runs/ci/tables` após compilar o worker em modo release para verificar `table-240` e `table-1200` com pypdf e PDFium. A verificação cobre texto das células, ordem e contagem das linhas, cabeçalhos repetidos, contadores de página, fontes incorporadas e repetibilidade entre trabalhos intercalados no worker. Ela salva os PDFs e um relatório JSON. Execute `python tests/table_fidelity.py --output runs/ci/table-fidelity` para comparar a geometria e os pixels de cada página e verificar cabeçalhos, linhas, regiões de quebra e rodapés frente ao WeasyPrint. Os limites estão fixados em `tests/table_thresholds.json`. A verificação semântica confirma se a fixture original `page-breaks` tem exatamente seis páginas, cada uma com o título do capítulo e o rodapé correto.
