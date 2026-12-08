# Qualidade e publicação

## Gates configurados

| Workflow | Roda | Gate e saída |
|---|---|---|
| [Checks](../.github/workflows/checks.yml) | PR e push em `main` | Formatação, Clippy, testes Rust/Python, gate independente de PDF nativo M1 com dois leitores (`tests/native_pdf_validation.py` com `pypdf`, `pypdfium2` e Poppler), gate diferencial M2 de `invoice` contra WeasyPrint (`tests/invoice_validation.py` com `tests/invoice_thresholds.json`), política de dependências e teste diferencial estrito pelo binário Rust com WeasyPrint como delegado. Os relatórios de fidelidade ficam nos artefatos. |
| [Benchmark corpus](../.github/workflows/benchmark.yml) | Agenda ou execução manual | Verificação semântica de todo o corpus em WeasyPrint e Chromium e comparação estrita pelo worker Rust. Publica métricas de carga mista e diferenças visuais. |

O teste estrito do PR compara a saída de referência com a saída transferida pelo worker. Os tempos em runners compartilhados servem para diagnóstico. Use um runner dedicado e configuração fixa de CPU, memória, fontes e versões para avaliar regressões de tempo e custo.

## Gates para promover o motor nativo

- **Fidelidade.** Homologar por versão de template. Conferir texto, paginação, cabeçalhos, ordem e geometria. Aplicar limites de diferenças visuais escolhidos para aquele template. Verificar que recursos fora da cobertura geram um diagnóstico. Quando PDF/A ou PDF/UA fizer parte do contrato, incluir os validadores do perfil exigido.
- **Resiliência.** Exercitar HTML/CSS/assets inválidos com fuzzing e testar duplicatas, timeout, encerramento do processo e falha depois da gravação. Para a integração Azure, verificar a escrita condicional e a identidade gerenciada sem acesso além dos recursos do worker.
- **Desempenho.** Comparar com o motor compatível de menor custo. Rodar cargas curtas, longas, mistas e em rajadas. Medir p95 de ponta a ponta, pico de memória do contêiner, primeiras execuções, falhas e fallback. Como alvo inicial, buscar redução de 20% no custo por mil PDFs válidos sem piorar o p95. Essa meta será recalibrada com templates e tráfego reais.
- **Release.** Publicar imagem por digest com SBOM. Exercitar o candidato em modo sombra, liberar por versão de template e canário e manter o último motor homologado para rollback. A ativação de CD para Azure depende da assinatura, identidades, registro e ambiente de destino.

As automações atuais geram artefatos de validação. A publicação de imagens e a troca de tráfego entram no pipeline quando houver um worker nativo homologado e infraestrutura de destino.
