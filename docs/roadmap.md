# Roadmap do motor HTML para PDF

O objetivo é superar as referências em custo e desempenho **para documentos homologados**, mantendo fidelidade mensurável. Não há promessa de paridade geral com navegadores. A ordem é uma proposta; não há datas ou estimativas aprovadas. Cada marco termina com testes automatizados, documentação de cobertura e erros para recursos não suportados.

## Referências e recorte

- [WeasyPrint: recursos suportados](https://doc.courtbouillon.org/weasyprint/stable/api_reference.html) e [PDF/A e PDF/UA](https://doc.courtbouillon.org/weasyprint/latest/common_use_cases.html): referência para HTML/CSS de documentos, mídia paginada e PDFs especializados.
- [Puppeteer: Page.pdf](https://pptr.dev/api/puppeteer.page.pdf) e [Chrome Headless](https://developer.chrome.com/docs/automation-testing/headless-cli): referência para impressão de páginas de navegador e documentos que dependem de JavaScript.
- O corpus e os resultados locais estão em [benchmark](benchmark.md) e [baseline](../baseline/README.md); são sintéticos e não demonstram desempenho do motor nativo.

## M1 — Fundamentos de renderização e texto

- Definir cobertura e diagnósticos; separar parsing, estilos, layout, paginação e emissão; adicionar testes diferenciais de pequenas entradas e limites.
- Substituir métricas aproximadas por medição real de fontes e suporte a Unicode, shaping e extração de texto; incorporar fontes e garantir mapeamento de caracteres.
- **Conclusão:** texto em português com fontes incorporadas, quebras por largura medida, múltiplas páginas e extração correta, testados por um leitor independente; recursos não suportados são diagnosticados. O protótipo atual é apenas um ponto de partida.

## M2 — Primeira fatura nativa

- Implementar o subconjunto HTML/CSS necessário para `invoice`: cascata e herança, seletores, box model, cores, bordas, fontes, `@page` e tabelas simples.
- Integrar ao protocolo existente e adicionar testes semânticos e visuais com referência WeasyPrint.
- **Conclusão:** `invoice` passa no gate semântico do corpus; diferenças visuais e geometria são avaliadas contra limites documentados por fixture, definidos antes da homologação. CSS ou HTML fora da cobertura geram diagnóstico.

## M3 — Paginação e tabelas longas

- Implementar fragmentação, cabeçalhos repetidos, contadores de página e regras de quebra necessárias para `table-240` e `table-1200`; evitar repetir medições de linhas desnecessariamente.
- **Conclusão:** ambas as tabelas preservam texto, ordem, cabeçalhos e contadores e passam nos limites visuais definidos; instrumentação mede parsing, texto, layout, paginação e emissão. Testes incluem quebras nos limites de página.

## M4 — Recursos de documentos reais

- Expandir por demanda: imagens raster e SVG, links, cabeçalhos/rodapés, controles de quebra e tipografia; priorizar os templates reais e o corpus. Definir cobertura específica de tabelas com spans e layouts adicionais antes de implementá-los.
- **Conclusão:** fixtures e templates selecionados passam nos gates semânticos e visuais acordados; matriz de compatibilidade identifica recursos suportados, rejeitados e ainda não implementados.

## M5 — Desempenho e escala comprovados

- Comparar com WeasyPrint e Chromium com versões, fontes, hardware, limites de recursos, concorrência e corpus fixados. Incluir execuções frias e aquecidas, cargas curtas, longas e mistas, e PDFs válidos.
- Medir vazão, p50/p95, CPU, memória de pico, falhas, fallback e custo por mil PDFs válidos; repetir experimentos em runner dedicado.
- **Conclusão:** relatório reproduzível demonstra, para templates homologados, ao menos 20% de redução no custo por mil PDFs válidos contra a referência compatível de menor custo, sem piorar p95, mantendo os gates de fidelidade. Se não atingir, manter marco aberto e revisar gargalos ou meta.

## M6 — Resiliência e integração de produção

- Limitar recursos e acesso a assets; testar entradas inválidas, fuzzing, encerramento, timeout e isolamento. Definir contrato de API, estratégia de fallback, observabilidade e deployment.
- **Conclusão:** testes de falha e carga passam, limites e modelo de execução estão documentados, e uma implantação piloto opera em sombra/canário com rollback e critérios de aprovação definidos. Integração Azure depende de infraestrutura disponível.

## M7 — PDFs especializados e compatibilidade ampliada

- Avaliar PDF/A, PDF/UA, acessibilidade, links e metadados conforme necessidade; validar o perfil concreto com ferramentas independentes. Avaliar flex/grid, tabelas complexas e outros recursos com base em templates reais.
- **Conclusão:** cada perfil ou recurso anunciado tem cobertura documentada e validação independente; sem afirmar conformidade geral antes dos testes apropriados.

## Política de escopo e mudanças

JavaScript, interatividade e compatibilidade integral com Chromium não estão previstos no núcleo inicial; documentos que os exijam permanecem candidatos ao fallback. Mudanças de prioridade, limiares e datas devem ser registradas neste arquivo. Issues e milestones do GitHub acompanham execução; este documento mantém critérios e justificativas versionados.
