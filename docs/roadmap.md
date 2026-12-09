# Roadmap da engine HTML para PDF

Objetivo: construir uma biblioteca e engine capazes de renderizar HTML para PDF com ampla compatibilidade com a plataforma web, CSS de impressão e publicação profissional, e demonstrar desempenho, eficiência e escalabilidade superiores às alternativas em condições comparáveis. Não há prazos. Recursos ilimitados não eliminam a necessidade de implementação, evidência, limites explícitos ou de validar resultados.

O escopo inclui HTML, CSS, JavaScript, conteúdo dinâmico, documentos longos, internacionalização, gráficos, acessibilidade, perfis PDF, segurança e operação distribuída. Os marcos iniciais não excluem recursos posteriores. Nenhuma comparação limitada a um corpus prova superioridade universal; as afirmações devem identificar exatamente sua população e condições.

## Marcos e especificações detalhadas

| Marco | Objetivo | Detalhamento |
|---|---|---|
| Fundamentos | Fundamentos e texto | [Arquitetura, fontes, Unicode e PDF](roadmap/foundations-invoice-pagination.md#fundamentos-e-texto) |
| Fatura | Primeira fatura nativa | [HTML, CSS, boxes e tabelas](roadmap/foundations-invoice-pagination.md#primeira-fatura-nativa) |
| Paginação | Paginação e tabelas longas | [Fragmentação, contadores e tabelas](roadmap/foundations-invoice-pagination.md#paginação-e-tabelas-longas) |
| recursos para documentos reais | Recursos de documentos reais | [Imagens, SVG, documentos e layouts](roadmap/documents-performance-production-pdf.md#recursos-de-documentos-reais) |
| desempenho e escala | Desempenho e escala | [Comparação reproduzível e custo](roadmap/documents-performance-production-pdf.md#desempenho-e-escala) |
| resiliência e produção | Resiliência e produção | [Isolamento, API e operação](roadmap/documents-performance-production-pdf.md#resiliência-e-produção) |
| perfis PDF | PDF especializado | [Acessibilidade e conformidade](roadmap/documents-performance-production-pdf.md#pdf-especializado) |
| compatibilidade web | Compatibilidade web abrangente | [HTML, CSS e JavaScript](roadmap/web-publishing-ecosystem.md#compatibilidade-web-abrangente) |
| publicação avançada | Publicação avançada | [Recursos de editoração](roadmap/web-publishing-ecosystem.md#publicação-avançada) |
| escala distribuída e evolução | Escala distribuída e evolução | [Serviço, ecossistema e manutenção](roadmap/web-publishing-ecosystem.md#escala-distribuída-e-evolução) |
| documentação e experiência | Documentação e experiência | [Guias, exemplos e validação](roadmap/documentation-experience.md) |

As dependências são técnicas, não cronológicas: a fatura depende das fundações relevantes; a paginação depende da fatura; recursos para documentos reais depende dos componentes usados e sua fixture de tipografia integral depende do bidi de compatibilidade web; desempenho e escala depende de candidatos com fidelidade demonstrada e do runtime de compatibilidade web para a população JavaScript; resiliência e produção tem requisitos aplicáveis desde as fundações; perfis PDF até documentação podem avançar em paralelo quando suas dependências estiverem prontas. Em escala distribuída e evolução, implementam-se os bindings antes de documentá-los e testá-los em documentação e experiência; o fechamento de escala distribuída e evolução exige documentação e experiência concluído. desempenho e escala e resiliência e produção não significam que a expansão de cobertura terminou.

## Método de conclusão e validação

O [plano de validação](roadmap/validation.md) define evidência, testes micro e macro, CI, benchmarking, evals, determinismo e critérios de aceite comuns. Cada item dos marcos especifica entradas, observáveis e métodos de validação; matrizes detalhadas, versões e limites pendentes devem ser preenchidos e versionados antes de executar o gate, e sua ausência bloqueia a conclusão. Uma caixa só pode ser marcada com evidência rastreável, execução reproduzível e verificação negativa do próprio teste; metas pendentes não contam como sucesso. Cada marco exige todos os itens, inclusive dependências, sem encerramento por mera avaliação ou documentação.

**Estado atual:** a engine nativa implementa os fundamentos, fatura, paginação e capacidades para documentos reais (pipeline modular de 8 etapas no `render-core`, encodings explícitos, fontes TrueType fixadas mais `@font-face` e cache por conteúdo, shaping com `harfrust`, quebra UAX #14, `/ToUnicode`, imagens PNG/JPEG com `/SMask`, SVG vetorial, cascata CSS com shorthand `font`, combinadores e seletores estruturais/de atributo, box model com `border-radius`/`opacity`/`inline-block`, listas, multicolunas, tabelas fixas com `colspan`/`rowspan`/`caption`/`border-spacing`, `orphans`/`widows`, `@page` A4 com caixas de margem `counter(page)`/`counter(pages)`, links internos/externos, marcadores `/Outlines`, metadados `/Info`, diagnósticos em modo estrito, limites, negação de recursos por padrão, validação independente em dois leitores `pypdf` e `pypdfium2`, validação diferencial contra WeasyPrint em `tests/invoice_validation.py`, `tests/table_fidelity.py` e `tests/real_document_validation.py`, além do catálogo versionado [corpus/real/catalog.json](../corpus/real/catalog.json) e da [matriz de compatibilidade](compatibility.md)). Bidi árabe RTL complexo (`bidi-rtl-unsupported`), flex/grid, scripts, PDF/A/UA e a comparação nativa de desempenho com carga controlada seguem em aberto; o gate estrito do `pdfbench` continua exercitando o worker delegado. O teste de carga atual valida apenas a moldura PDF e usa carga fechada. Veja [uso](usage.md), [compatibilidade](compatibility.md), [benchmark](benchmark.md), [qualidade](quality.md) e [baseline](../baseline/README.md).

## Referências técnicas

- [WeasyPrint: HTML, CSS, fontes, PDF e recursos suportados](https://doc.courtbouillon.org/weasyprint/stable/api_reference.html); [riscos de conteúdo não confiável](https://doc.courtbouillon.org/weasyprint/stable/common_use_cases.html).
- [Puppeteer: impressão de PDF](https://pptr.dev/api/puppeteer.page.pdf) e [opções de PDF](https://pptr.dev/api/puppeteer.pdfoptions); [Prince: mídia paginada](https://www.princexml.com/doc/paged/).
- [CSS Fragmentation](https://www.w3.org/TR/css-break-3/), [Unicode Bidirectional Algorithm](https://www.unicode.org/reports/tr9/), [PDF e ToUnicode](https://pdf-issues.pdfa.org/32000-2-2020/clause09.html), [validação veraPDF](https://docs.verapdf.org/validation/).

Issues e milestones no GitHub acompanham a execução; estes documentos versionados definem o contrato de conclusão. Mudanças de escopo ou critérios exigem alteração rastreável e revisão cruzada, com atualizações nas issues afetadas.
