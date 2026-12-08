# M11 — Documentação, exemplos e experiência de desenvolvimento

**Objetivo:** permitir que usuários e contribuidores entendam, instalem, integrem, avaliem e operem a engine com segurança. A documentação é entregue junto de cada funcionalidade, não apenas ao fim do projeto. O [contrato de validação](validacao.md) também se aplica a este marco.

## Terminologia

**Engine** é o motor que executa parsing, layout, paginação e geração de PDF. **Biblioteca** é a interface reutilizável que expõe esse motor a programas; **worker** é o processo que recebe trabalhos pelo protocolo. **CLI** e **SDK/binding** são interfaces de uso. O projeto contém uma engine disponibilizada como biblioteca e executável; uma interface não implica que as outras estejam prontas.

## Trabalho e validação

- [ ] **Começo rápido:** instalação, requisitos e exemplo mínimo de uso da biblioteca Rust e do worker; indicar o que existe hoje, o que é experimental e limites. **Micro:** verificar comandos e links; **macro:** executar do zero em ambiente limpo, produzir PDF e validar texto/estrutura. Um usuário deve conseguir repetir sem variáveis ocultas.
- [ ] **Referência completa:** documentar funções, tipos, erros, opções, ciclo de vida, thread safety, memória, formatos, atributos e limites de cada versão. **Micro:** doctests e lint de itens públicos; **macro:** validação cruzada automatizada entre APIs exportadas e referências publicadas, com revisão humana para semântica e exemplos.
- [ ] **Guias por recurso:** HTML/CSS, fontes, internacionalização, tabelas, paginação, imagens, SVG, JavaScript, segurança, acessibilidade, PDF/A, perfis de saída e compatibilidade. Explicar configuração, entrada, saída, erro, restrições e relação com referência. **Micro:** casos positivos e negativos associados a cada recurso; **macro:** exemplos executáveis com verificação do PDF, vinculados à matriz de cobertura. Não documentar recurso futuro como implementado.
- [ ] **Linguagens:** para Rust, C, Python, JavaScript/TypeScript, Java, Go e .NET, manter instalação, exemplo mínimo, gestão de recursos, erros, concorrência e versões; adicionar outras integrações ao mesmo padrão. **Micro:** compilar e testar snippets e bindings; **macro:** executar a mesma renderização e testes de erro em cada ambiente limpo da matriz de CI. Páginas para integrações ainda não entregues devem indicar claramente estado planejado e não apresentar código fictício como funcional.
- [ ] **Operação e arquitetura:** contrato de worker, isolamento, limites, diagnóstico, fallback, monitoramento, benchmarks, migração e publicação; diagramas e decisões com versões. **Micro:** validar schemas e exemplos; **macro:** executar tutoriais e simular falha, migração e recuperação em ambiente de teste.
- [ ] **Qualidade e acessibilidade da documentação:** busca, navegação, linguagem clara, exemplos copiáveis, links, versionamento e licença de fontes/fixtures; especificar idiomas humanos efetivamente oferecidos. **Micro:** lint, links e construção; **macro:** avaliação de acessibilidade automatizada e revisão humana de tarefas completas.
- [ ] **Ciclo de vida:** cada mudança funcional atualiza documentação, exemplos, changelog e matriz de compatibilidade no mesmo conjunto de alterações; CI falha em exemplos quebrados e documentação não compilável. **Eval:** semear quebra em exemplo e referência para demonstrar que gate a detecta; revisão humana cobre discrepâncias que a automação não detecta.

**Conclusão:** todos os recursos públicos e linguagens listados têm documentação e exemplos efetivamente implementados, testados em CI, com cobertura rastreável; revisão humana confirma que guias e referência descrevem corretamente o comportamento. Atualização contínua permanece obrigatória após conclusão.
