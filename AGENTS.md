# Instruções para agentes e contribuidores

## Objetivo e fonte de verdade

Construa uma engine HTML para PDF, exposta por biblioteca e worker, com cobertura, fidelidade, segurança e desempenho demonstrados. Consulte `README.md`, `docs/roadmap.md`, os detalhes em `docs/roadmap/`, `docs/architecture.md`, `docs/benchmark.md` e `docs/quality.md` antes de alterar contratos relacionados. Instruções explícitas do usuário prevalecem sobre este arquivo. Não atribua prazos nem reduza escopo por conta própria.

## Implementação

- Declare o comportamento e limites reais. Não confunda código delegado com renderização nativa nem enquadramento PDF com validade estrutural. Não declare conformidade de padrão, fidelidade ou superioridade de desempenho sem evidência apropriada.
- Para cada recurso, identifique critério no roadmap e adicione casos positivos, negativos, fronteiras e regressões; inclua interações com paginação quando pertinente. Recursos não implementados devem produzir diagnóstico conforme o contrato; não descartar conteúdo silenciosamente.
- Atualize documentação de uso, referência, exemplos executáveis, matriz de cobertura e changelog quando a mudança afetá-los, no mesmo conjunto de alterações. Exemplos para linguagens ou APIs futuras devem ser identificados como planejados, sem se apresentar como código funcional. Não inclua documentação especulativa como funcionalidade existente.
- Respeite as alterações existentes do usuário. Mantenha dependências e licenças compatíveis com a política; valide segurança, recursos externos e limites conforme os contratos aplicáveis. Não inclua segredos, documentos sensíveis ou fontes sem licença adequada.

## Validação e revisão

- Execute os testes relevantes e verificações descritas no projeto; apresente os comandos e falhas ou limitações não verificadas. Faça testes de leitor independente e diferenças visual/semântica quando aplicáveis. Benchmarks devem seguir `docs/roadmap/validacao.md`; nunca remova falhas do denominador nem promova resultados de CI compartilhada a evidência conclusiva.
- Use revisão adversarial para mudanças significativas de arquitetura, segurança, compatibilidade, desempenho ou critérios de conclusão. Quando houver agentes autorizados, atribua revisão independente, peça evidências e contraponha os achados a código, padrões e testes; resolva ou registre achados não resolvidos. Não alegue revisão independente que não ocorreu.
- Antes de concluir, verifique referências cruzadas, links e consistência entre implementação, testes, docs e milestones. Não marque marcos concluídos sem todos os critérios e evidências associados. Registre incertezas e critérios ainda não configurados como pendentes.
- Para questões de padrões ou ferramentas sujeitas a mudança, consulte especificações e documentação primária da versão apropriada. Fixe versões e ambiente em testes de conformidade e desempenho.
