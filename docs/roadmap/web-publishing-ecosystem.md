# compatibilidade web até escala distribuída: plataforma web, publicação e ecossistema

Cada item é obrigatório e segue o [contrato comum](validation.md). Para padrões extensos, a conclusão requer matriz versionada de especificações, versões, testes e exceções: passar alguns exemplos não significa suporte completo.

## Compatibilidade web abrangente

**Objetivo:** executar e imprimir documentos de plataforma web, incluindo páginas dinâmicas, com compatibilidade demonstrável.

- [ ] **HTML e DOM:** parsing HTML5, recuperação de erros, namespaces, árvore e mutações, formulários, mídia e APIs DOM necessárias à execução de páginas. **Micro:** testes de conformidade e casos inválidos; **macro:** documentos reais e suites WPT selecionadas para CI rápida por especificação com resultados reproduzíveis; a suite completa aplicável é exigida no gate de conclusão, sem falhas nas capacidades declaradas.
- [ ] **CSS de navegador:** cascata, seletores, unidades, layout inline/bloco, flex, grid, tabelas, floats, posicionamento, multicolunas, transforms, backgrounds, fontes, media queries e CSSOM. **Micro:** teste por propriedade e interação, inclusive quebra de página; **macro:** WPT, corpus ampliado e comparação com Chromium e WeasyPrint quando aplicável, com métricas pré-definidas.
- [ ] **Internacionalização:** Unicode, bidi, shaping, fallback, texto vertical, caracteres combinantes, ligaduras, idiomas e fontes variáveis. **Micro:** testes Unicode oficiais versionados, scripts árabe, hebraico, grego, cirílico, CJK e combinações; **macro:** raster, ordem visual e extração lógica em leitores independentes.
- [ ] **JavaScript e ciclo de vida:** runtime e APIs web, temporizadores, eventos, módulos, rede, alterações de DOM/CSS, carregamento assíncrono e condição de impressão. Definir relógio virtual, scheduling, política de recursos, APIs disponíveis e encerramento. **Micro:** eventos, exceções, promessas, timers e limites com relógio fixo; **macro:** aplicações dinâmicas com servidores locais, dados determinísticos, impressão antes/depois de readiness e comparação com Chromium.
- [ ] **Gráficos e mídia:** canvas 2D, WebGL, imagens, SVG, vídeos e fontes web em estado de impressão definido. **Micro:** operações e cores; **macro:** renderizar quadros fixos, comparar contra referência com tolerâncias aprovadas e detectar recursos bloqueados ou ausentes.
- [ ] **Conformidade integral:** manter inventário explícito da plataforma alvo, especificações, versões e resultados WPT, diferenças e casos não suportados; ampliar até cobrir o alvo declarado. **Eval:** executar suite completa aplicável e testes de regressão com ambiente fixado; falha, exclusão e não executado são reportados e impedem afirmar conformidade total.

**Conclusão:** todas as matrizes e versões da plataforma alvo devem ser definidas antes do gate; todos os itens e a matriz da versão de plataforma alvo estão implementados e validados. Um subconjunto pode ser entregue antes, mas não conclui compatibilidade web nem sustenta promessa de paridade integral.

## Publicação avançada

**Objetivo:** atender editoração complexa além de impressão básica de navegador.

- [ ] **Mídia paginada:** páginas nomeadas, tamanhos e orientações, páginas esquerda/direita, caixas de margem, cabeçalhos correntes, notas de rodapé, floats paginados e referências cruzadas. **Micro:** cada regra e interação com fragmentação; **macro:** livros de teste com cabeçalhos, sumário e notas validados página a página.
- [ ] **Tabelas e documentos longos:** fragmentação de células, cabeçalhos/rodapés, linhas maiores que página, spans complexos, sumários, índices, referências e numeração. **Micro:** casos de fronteira e ciclo de referências; **macro:** milhares de páginas sem perda/duplicação, com tempos e memória medidos.
- [ ] **Produção gráfica:** cores e perfis ICC, CMYK, sangria, marcas de corte, transparência, resolução, metadados e incorporação de fontes. **Micro:** objetos PDF e transformações de cor com vetores de teste; **macro:** validar arquivos com ferramentas profissionais independentes e comparar provas raster e separações conforme parâmetros fixados.
- [ ] **Documentos avançados:** formulários, anexos, assinaturas digitais, criptografia e metadados quando aplicáveis, observando compatibilidade com os perfis PDF. **Micro:** estrutura, validação criptográfica e regras de perfil; **macro:** abrir, preencher, verificar e validar em leitores independentes e testar entradas inválidas.

**Conclusão:** itens, casos positivos e negativos e documentos de referência passam; detalhes suportados e restrições normativas são publicados.

## Escala distribuída e evolução

**Objetivo:** disponibilizar engine e biblioteca para uso eficiente por múltiplos clientes e linguagens, com evolução segura.

- [ ] **Execução distribuída:** filas, prioridades, isolamento por cliente, backpressure, autoscaling, cancelamento, idempotência, retries e recuperação. **Micro:** máquina de estados e agendamento com simulação determinística; **macro:** teste de carga aberta, falhas de nós, mensagens duplicadas e partições; verificar limites, justiça e integridade.
- [ ] **Bibliotecas e integrações:** API Rust, CLI, protocolo e SDKs/bindings para C ABI, Python, JavaScript/TypeScript, Java, Go e .NET; definir gestão de memória e erros em cada contrato. **Micro:** conversão de tipos, ownership e erros; **macro:** executar exemplos e mesma matriz de fixtures em cada linguagem e plataforma suportada, sem uso indevido de memória.
- [ ] **Portabilidade:** Linux, Windows e macOS, arquiteturas suportadas, empacotamento e fontes; reproduzir comportamento com recursos fixados. **Micro:** conversões de caminho, relógio e encoding; **macro:** matriz CI nativa em cada plataforma e comparação semântica/visual aprovada.
- [ ] **Versionamento e operação:** compatibilidade, migrações, telemetria, logs, rastreabilidade, dependências e cadeia de fornecimento. **Micro:** testes de contrato e snapshots de API; **macro:** upgrade/rollback de versões e retomada de cargas com falhas injetadas, mantendo compatibilidade prometida.
- [ ] **Documentação e exemplos:** satisfazer integralmente [documentação e experiência](documentation-experience.md), incluindo APIs e bindings de todas as linguagens declaradas. **Macro:** pipelines constroem documentação e executam os exemplos em ambientes limpos.

**Conclusão:** plataforma distribuída e todas as integrações listadas cumprem testes e contratos, sem afirmar suporte em plataformas ou versões não validadas.
