# compatibilidade web até escala distribuída: plataforma web, publicação e ecossistema

Cada item é obrigatório e segue o [contrato comum](validation.md). Para padrões extensos, a conclusão requer matriz versionada de especificações, versões, testes e exceções: passar alguns exemplos não significa suporte completo.

## CSS moderno estático e bidi

**Objetivo:** cobrir templates corporativos e comerciais modernos estáticos (`Flexbox`, `Grid` essencial, custom properties, caixas posicionadas e escrita bidirecional RTL) sem exigir um runtime JavaScript de navegador.

- [ ] **Flexbox e paginação:** `display: flex | inline-flex`, eixos principal/transversal, `flex-direction`, `flex-wrap`, `flex`, `gap`, `justify-content`, `align-items`, `align-self`, dimensionamento intrínseco e fragmentação flex multipágina (`break-inside`, `break-before/after`). **Micro:** resolução de eixos, crescimento/encolhimento, linhas de base e quebras na fronteira de página; **macro:** reftests de impressão WPT para flex e templates reais multipágina de faturas/relatórios comparados contra WeasyPrint e Chromium.
- [ ] **CSS Grid essencial e paginação:** `display: grid`, trilhas explícitas e implícitas, `fr`, `minmax()`, `repeat()`, spans `grid-column`/`grid-row`, `gap`, alinhamento e fragmentação paginada de linhas. **Micro:** dimensionamento de trilhas, posicionamento de spans e regras de quebra de linha; **macro:** fixtures de grid do corpus estendido e casos de impressão WPT passam nos gates estruturais, geométricos e visuais.
- [ ] **Valores modernos de CSS e posicionamento:** custom properties (`--*`, `var()` com fallbacks e detecção de ciclos), funções matemáticas (`calc()`, `min()`, `max()`, `clamp()`), `position: relative | absolute | fixed` (marcas d'água repetidas por página, carimbos e selos), empilhamento `z-index` e `box-shadow` / `transform` 2D. **Micro:** resolução cíclica de variáveis, geometria de containing block e ordem de empilhamento; **macro:** templates comerciais com design tokens e marcas d'água fixas renderizam de forma idêntica entre páginas sem corte.
- [ ] **Texto bidirecional (UAX #9) e layout RTL:** Algoritmo Bidirecional Unicode (UAX #9), `dir="rtl" | "ltr" | "auto"`, `direction`, `unicode-bidi`, propriedades lógicas de caixa (`margin-inline`, `padding-inline`, `border-inline`, `text-align: start | end`) e shaping OpenType árabe/hebraico com extração lógica de caracteres. **Micro:** vetores de teste oficiais Unicode UAX #9, trechos mistos LTR/RTL e espelhamento de delimitadores; **macro:** fixture `typography` original sem modificações e documentos corporativos RTL passam na comparação visual e na cópia/busca lógica em dois leitores PDF independentes.

**Conclusão:** todos os itens de CSS moderno estático e bidi UAX #9 passam nos subconjuntos de impressão WPT e gates diferenciais, destravando a aprovação integral de `typography` sem habilitar scripts.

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
- [ ] **Documentos avançados e assinaturas digitais (PAdES / ICP-Brasil):** AcroForms, anexos, assinaturas digitais PAdES (ETSI EN 319 142, CMS RFC 5652, carimbos de tempo RFC 3161, LTV Document Security Store e perfis de certificados ICP-Brasil) com preparação determinística de byte-range e proteção contra ambiguidade visual de shadow updates incrementais, além de criptografia moderna (ISO 32000-2 / AES) e metadados observando restrições dos perfis PDF. **Micro:** estrutura do dicionário de assinatura, invariantes de byte-range, validação criptográfica, rejeição de alterações ambíguas pós-assinatura e regras de perfil; **macro:** assinar, verificar, abrir e validar em leitores independentes e validadores oficiais de assinatura, testando entradas adulteradas e inválidas.

**Conclusão:** itens, casos positivos e negativos e documentos de referência passam; detalhes suportados e restrições normativas são publicados.

## Escala distribuída e evolução

**Objetivo:** disponibilizar engine e biblioteca para uso eficiente por múltiplos clientes e linguagens, com evolução segura.

- [ ] **Execução distribuída:** filas, prioridades, isolamento por cliente, backpressure, autoscaling, cancelamento, idempotência, retries e recuperação. **Micro:** máquina de estados e agendamento com simulação determinística; **macro:** teste de carga aberta, falhas de nós, mensagens duplicadas e partições; verificar limites, justiça e integridade.
- [ ] **Bibliotecas e integrações:** API Rust, CLI, protocolo e SDKs/bindings para WebAssembly (`wasm32-unknown-unknown` e WASI), C ABI, Python, JavaScript/TypeScript, Java, Go e .NET; definir gestão de memória, sandboxing e erros em cada contrato. **Micro:** conversão de tipos, ownership, limites de memória linear em WASM e erros; **macro:** executar exemplos e mesma matriz de fixtures em cada linguagem, runtime WASM de navegador/edge e plataforma suportada, sem uso indevido de memória.
- [ ] **Portabilidade e WebAssembly:** Linux, Windows, macOS e WebAssembly (`wasm32` em navegador, edge workers e WASI), arquiteturas suportadas, empacotamento sem dependências C e injeção explícita de fontes/assets; reproduzir comportamento com recursos fixados. **Micro:** conversões de caminho, sistema de arquivos virtual, relógio e encoding; **macro:** matriz CI nativa e WASM em cada alvo com comparação semântica, visual e determinística binária aprovada.
- [ ] **Versionamento e operação:** compatibilidade, migrações, telemetria, logs, rastreabilidade, dependências e cadeia de fornecimento. **Micro:** testes de contrato e snapshots de API; **macro:** upgrade/rollback de versões e retomada de cargas com falhas injetadas, mantendo compatibilidade prometida.
- [ ] **Documentação e exemplos:** satisfazer integralmente [documentação e experiência](documentation-experience.md), incluindo APIs e bindings de todas as linguagens declaradas. **Macro:** pipelines constroem documentação e executam os exemplos em ambientes limpos.

**Conclusão:** plataforma distribuída e todas as integrações listadas cumprem testes e contratos, sem afirmar suporte em plataformas ou versões não validadas.

## Horizonte futuro de inspeção e manipulação de PDF

**Objetivo:** manter no radar de longo prazo a leitura, inspeção, comparação e rasterização seguras em memória de PDFs existentes estritamente após a consolidação dos marcos centrais da engine `HTML/CSS → PDF`, sem diluir o escopo do MVP.

- [ ] **Parser PDF seguro em memória e auditoria estrutural:** ler tabelas/streams `xref` de PDF 1.4–2.0, object streams e atualizações incrementais nos modos `Strict` e `Compatible` com recuperação limitada, diagnosticando anomalias estruturais e riscos de shadow updates. **Micro:** `xref` malformado, ciclos de objetos e limites de descompressão; **macro:** processar corpora públicos (PDF Association, veraPDF, regressões do PDF.js) com zero panics ou crescimento ilimitado de memória.
- [ ] **Comparação visual/estrutural nativa e montagem documental:** comparar duas versões de PDF estrutural e visualmente, extrair coordenadas/texto/tabelas com rastreabilidade ao objeto de origem, mesclar/dividir páginas (`ferrink merge` e `ferrink inspect` / `ferrink validate` para PDFs externos) e verificar assinaturas PAdES existentes. **Micro:** detecção de deltas por objeto e extração de coordenadas; **macro:** benchmark diferencial contra PDFium, MuPDF e Poppler em suítes públicas selecionadas.
- [ ] **Rasterizador de páginas em Rust puro e avaliação de WebGPU:** avaliar rasterizador CPU de referência em Rust puro (e aceleração opcional GPU/WebGPU quando comprovada equivalência visual) para visualização de PDFs externos em alvos nativos e WebAssembly. **Micro:** blend modes, clipping e formatos de fonte; **macro:** Ghent Output Suite e validação diferencial de pixels/SSIM contra renderizadores PDF de referência.

**Conclusão:** trilha de expansão pós-consolidação; nenhum item desta seção pode ser anunciado como pronto nem misturado aos critérios de prontidão do núcleo `HTML/CSS → PDF` sem implementação dedicada e evidência em corpus diferencial.
