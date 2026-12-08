# Roadmap da engine HTML para PDF

Objetivo: construir uma biblioteca e engine capazes de renderizar HTML para PDF com ampla compatibilidade com a plataforma web, CSS de impressão e publicação profissional, e demonstrar desempenho, eficiência e escalabilidade superiores às alternativas em condições comparáveis. Não há prazos. Recursos ilimitados não eliminam a necessidade de implementação, evidência, limites explícitos ou de validar resultados.

O escopo inclui HTML, CSS, JavaScript, conteúdo dinâmico, documentos longos, internacionalização, gráficos, acessibilidade, perfis PDF, segurança e operação distribuída. Os marcos iniciais não excluem recursos posteriores. Nenhuma comparação limitada a um corpus prova superioridade universal; as afirmações devem identificar exatamente sua população e condições.

## Marcos e especificações detalhadas

| Marco | Objetivo | Detalhamento |
|---|---|---|
| M1 | Fundamentos e texto | [Arquitetura, fontes, Unicode e PDF](roadmap/m1-m3.md#m1--fundamentos-e-texto) |
| M2 | Primeira fatura nativa | [HTML, CSS, boxes e tabelas](roadmap/m1-m3.md#m2--primeira-fatura-nativa) |
| M3 | Paginação e tabelas longas | [Fragmentação, contadores e tabelas](roadmap/m1-m3.md#m3--paginação-e-tabelas-longas) |
| M4 | Recursos de documentos reais | [Imagens, SVG, documentos e layouts](roadmap/m4-m7.md#m4--recursos-de-documentos-reais) |
| M5 | Desempenho e escala | [Comparação reproduzível e custo](roadmap/m4-m7.md#m5--desempenho-e-escala) |
| M6 | Resiliência e produção | [Isolamento, API e operação](roadmap/m4-m7.md#m6--resiliência-e-produção) |
| M7 | PDF especializado | [Acessibilidade e conformidade](roadmap/m4-m7.md#m7--pdf-especializado) |
| M8 | Compatibilidade web abrangente | [HTML, CSS e JavaScript](roadmap/m8-m10.md#m8--compatibilidade-web-abrangente) |
| M9 | Publicação avançada | [Recursos de editoração](roadmap/m8-m10.md#m9--publicação-avançada) |
| M10 | Escala distribuída e evolução | [Serviço, ecossistema e manutenção](roadmap/m8-m10.md#m10--escala-distribuída-e-evolução) |
| M11 | Documentação e experiência | [Guias, exemplos e validação](roadmap/m11-documentacao.md) |

As dependências são técnicas, não cronológicas: M2 depende das fundações relevantes de M1; M3 depende de M2; M4 depende dos componentes usados e sua fixture de tipografia integral depende do bidi de M8; M5 depende de candidatos com fidelidade demonstrada e do runtime de M8 para a população JavaScript; M6 tem requisitos aplicáveis desde M1; M7–M11 podem avançar em paralelo quando suas dependências estiverem prontas. Em M10, implementam-se os bindings antes de documentá-los e testá-los em M11; o fechamento de M10 exige M11 concluído. M5 e M6 não significam que a expansão de cobertura terminou.

## Método de conclusão e validação

O [plano de validação](roadmap/validacao.md) define evidência, testes micro e macro, CI, benchmarking, evals, determinismo e critérios de aceite comuns. Cada item dos marcos especifica entradas, observáveis e métodos de validação; matrizes detalhadas, versões e limites pendentes devem ser preenchidos e versionados antes de executar o gate, e sua ausência bloqueia a conclusão. Uma caixa só pode ser marcada com evidência rastreável, execução reproduzível e verificação negativa do próprio teste; metas pendentes não contam como sucesso. Cada marco exige todos os itens, inclusive dependências, sem encerramento por mera avaliação ou documentação.

**Estado atual:** a engine nativa concluiu os marcos M1 e M2 (pipeline modular de 8 etapas no `render-core`, encodings explícitos, fontes TrueType fixadas e incorporadas, shaping com `harfrust`, quebra UAX #14, `/ToUnicode`, cascata CSS com shorthand `font`, box model, tabelas de largura fixa com `border-collapse`, `@page` A4 com margens e caixas de margem com `counter(page)`/`counter(pages)`, diagnósticos em modo estrito, limites, negação de recursos por padrão, validação independente em dois leitores com `pypdf` e `pypdfium2` e validação diferencial de `invoice` contra o WeasyPrint com limites congelados em `tests/invoice_validation.py`). A repetição/fragmentação multipágina de M3, imagens/SVG de M4+ e benchmarks nativos comparativos seguem abertos; o gate estrito do `pdfbench` continua exercitando o worker delegado. O teste de carga atual valida apenas a moldura PDF e usa carga fechada. Veja [uso](uso.md), [benchmark](benchmark.md), [qualidade](quality.md) e [baseline](../baseline/README.md).

## Referências técnicas

- [WeasyPrint: HTML, CSS, fontes, PDF e recursos suportados](https://doc.courtbouillon.org/weasyprint/stable/api_reference.html); [riscos de conteúdo não confiável](https://doc.courtbouillon.org/weasyprint/stable/common_use_cases.html).
- [Puppeteer: impressão de PDF](https://pptr.dev/api/puppeteer.page.pdf) e [opções de PDF](https://pptr.dev/api/puppeteer.pdfoptions); [Prince: mídia paginada](https://www.princexml.com/doc/paged/).
- [CSS Fragmentation](https://www.w3.org/TR/css-break-3/), [Unicode Bidirectional Algorithm](https://www.unicode.org/reports/tr9/), [PDF e ToUnicode](https://pdf-issues.pdfa.org/32000-2-2020/clause09.html), [validação veraPDF](https://docs.verapdf.org/validation/).

Issues e milestones no GitHub acompanham a execução; estes documentos versionados definem o contrato de conclusão. Mudanças de escopo ou critérios exigem alteração rastreável e revisão cruzada, com atualizações nas issues afetadas.
