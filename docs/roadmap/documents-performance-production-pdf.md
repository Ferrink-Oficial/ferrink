# documentos reais até perfis PDF: documentos, desempenho, produção e PDF

Os itens são obrigatórios e seguem o [contrato de validação](validation.md). Valores ainda não definidos devem ser aprovados e versionados antes da execução; sua ausência mantém o item aberto.

## Recursos de documentos reais

**Objetivo:** renderizar os casos de documento e mídia do corpus e templates reais representativos, com comportamento especificado.

- [x] **Imagens e assets:** PNG, JPEG, transparência, dimensões, proporção, fontes e caminhos relativos; cache por conteúdo e política de resolução. **Micro:** dimensões, corrupção, limites e recursos ausentes; **macro:** `images` e fixtures com assets locais passam comparação visual, links e limites, sem acesso não autorizado.
- [x] **SVG:** formas, caminhos, transformações, texto, clipping, gradientes e fontes conforme fixtures de conformidade. **Micro:** geometria e propriedades de cada primitiva; **macro:** `svg` e casos de combinação, bordas e quebra passam comparação raster e verificação de conteúdo vetorial onde exigido.
- [x] **Texto e layout de documento:** parágrafos longos, listas, seções, alinhamento, órfãs/viúvas, blocos indivisíveis, quebras explícitas, colunas, etiquetas e tabelas com `rowspan`/`colspan`. **Micro:** casos mínimos por regra e interações com fronteiras; **macro:** `contract`, `page-breaks`, `table-spans`, `columns` e `labels` passam sem perda, com páginas, geometria e texto esperados.
- [ ] **Tipografia e navegação:** famílias, pesos, itálico, ligações internas/externas, marcadores e metadados; semântica preservada. **Micro:** seleção/fallback e destinos; **macro:** `typography` para os recursos declarados e documentos de navegação são extraídos e abertos em leitores independentes. Bidi complexo deve cumprir compatibilidade web. *(Estado: famílias, pesos, itálico nativo/oblíquo, `typography_ltr`, links `#id`/`https://`/`http://`/`mailto:`, marcadores `/Outlines` e metadados `/Info` estão implementados e passam em `tests/real_document_validation.py`; árabe RTL em `typography` segue rejeitado em modo estrito (`bidi-rtl-unsupported`) aguardando o suporte bidi de compatibilidade web.)*
- [x] **Corpus real e cobertura:** versionar catálogo não vazio de templates anonimizados, fontes, recursos, expectativas e tolerâncias, contemplando documentos curtos, longos e gráficos. **Micro:** casos negativos por recurso; **macro:** cada template passa gates; publicar matriz de conformidade e os casos pendentes. Apenas documentar seleção não conclui este item. (`corpus/real/catalog.json`, `tests/real_document_thresholds.json`, `tests/real_document_validation.py`, [matriz de compatibilidade](../compatibility.md).)

**Conclusão:** todos os itens e fixtures citados passam, inclusive os componentes de texto necessários; matriz de cobertura e relatórios são publicados. Onde a fixture `typography` exige bidi, sua aprovação completa depende de compatibilidade web e não pode ser declarada antes.

## Desempenho e escala

**Objetivo:** comprovar vantagem para uma população definida sem sacrificar correção.

- [x] **Instrumentação:** identificar job, tentativas, erros, fallback, fase, CPU, memória, filas e tempo de cada etapa; auditar validade estrutural e semântica. **Micro:** relógio simulado, contador de falhas e agregação com casos conhecidos; **macro:** injetar corrupção, timeout e fallback e conferir denominador e custos, garantindo que não desapareçam do relatório. (`pdfbench/performance.py`, `pdfbench/audit.py`, `pdfbench/ledger.py`, `tests/test_benchmark_instrumentation.py`, `tests/test_benchmark_profile_protocol.py`, `tests/test_benchmark_closed_timeout.py`, `tests/test_audit.py`.)
- [x] **Carga:** workloads aberto/fechado, concorrência variável, saturação, rajada, cold/warm e execução sustentada. **Micro:** simulador de chegadas com seed e agregação exata; **macro:** relatório de vazão útil, latências de fila e serviço, p50/p95/p99, memória cgroup e falhas para cada classe, com dados brutos. (`pdfbench/performance.py`, `pdfbench/cgroup.py`, `pdfbench/readiness.py`, `tests/test_benchmark_load_macro.py`, `tests/test_benchmark_cold.py`, `tests/test_cgroup.py`.)
- [ ] **Comparação e custo:** executar o protocolo estatístico de [validação](validation.md), fontes/versões/alocações fixas, repetição pareada, custos completos e correção auditada. **Micro:** fixtures com cálculos de custo e intervalos conhecidos; **macro:** comparar ambas referências compatíveis e documentar a cobertura de cada uma. CI compartilhada não aprova o gate de desempenho. *(Status: planos congelados, proveniência, política de custos de 6 componentes, cobertura vinculada a evidência de fidelidade estrita, comparação bootstrap pareada, agregação ponderada de campanha, seleção de referência, inventário de prontidão e indexação SHA-256 de arquivo estão implementados e testados; a aprovação macro segue aberta aguardando execução em runner dedicado e cobertura de fidelidade da população completa.)*
- [ ] **Alvo:** 20% menos custo por mil PDFs válidos que a referência compatível de menor custo, sem piorar p95, aplicando intervalos de confiança e escopo pré-fixados no contrato. **Eval:** aprovação requer fidelidade de cada documento, evidência estatística e nenhuma exclusão indevida de falhas; quando a condição não é demonstrada permanece aberto. *(Status: aberto aguardando aprovação de fidelidade da população completa—incluindo o runtime JavaScript de M8 para `scripted-summary`—e evidência estatística em runner dedicado atendendo `cost_ratio_interval[1] <= 0.8` e `p95_ratio_interval[1] <= 1.0`.)*

**Conclusão:** todos os itens e o gate quantitativo passam em runner dedicado e evidência completa fica disponível. Ganho limitado à população medida não significa supremacia universal.

## Resiliência e produção

**Objetivo:** executar com segurança, previsibilidade, diagnóstico e recuperação, inclusive em entradas não confiáveis.

- [ ] **Ameaças e isolamento:** modelar HTML/CSS/JS/assets maliciosos; negar acesso por padrão a rede e arquivos arbitrários, isolar jobs/tenants e resolver assets autorizados. **Micro:** traversal, symlink, URLs, redirecionamentos, DNS rebinding e tentativas de SSRF; **macro:** sandbox em processo isolado com restrições efetivas do sistema operacional demonstra ausência de leitura de outro job e de acesso externo indevido, inclusive no fallback.
- [ ] **Limites:** tamanho de entrada, DOM, CSS, recursão, fontes, imagens descomprimidas, páginas, saída, CPU, memória e deadline aplicado externamente. **Micro:** em cada limite testar abaixo, exatamente e acima; **macro:** processos com loop, bomba de descompressão, memória excessiva e timeout são encerrados e recursos recuperados, sem prejudicar job seguinte.
- [ ] **Contrato de biblioteca e protocolo:** versões, framing, backpressure, mensagens de erro estruturadas por job, cancelamento, EOF e comportamento após falha; manter compatibilidade ou migração explícita. **Micro:** frames inválidos/truncados e limites; **macro:** múltiplos jobs incluindo erro e cancelamento verificam ordem e recuperação, com subprocessos reais. O protocolo atual encerra em erro e não cumpre este item.
- [ ] **Operação:** logs sem conteúdo sensível, métricas e rastreamento; publicação atômica, idempotência vinculada à especificação imutável, retry e isolamento. **Micro:** corrida na chave e comparação de especificações; **macro:** matar worker antes/depois de gravar e confirmar, entregar duplicatas e verificar um resultado correto e ausência de dados vazados.
- [ ] **Release:** SBOM, proveniência, versões reproduzíveis, política de dependências, canário, sombra e rollback; SLOs e limites fixados antes do piloto. **Micro:** validação de manifesto e rollback; **macro:** injeção de falhas e exercício auditado de canário/rollback. Validar núcleo sem depender de um provedor; integração Azure é cenário adicional quando ambiente existir.

**Conclusão:** limites e SLOs pré-aprovados são cumpridos, testes adversariais e recuperação passam e piloto em sombra/canário com rollback produz evidências. Documentação sem execução não conclui o marco.

## PDF especializado

**Objetivo:** produzir PDFs acessíveis e arquiváveis para perfis identificados, com evidência técnica e humana.

- [ ] **PDF/A:** implementar e declarar explicitamente PDF/A-1, 2, 3 e 4, variantes suportadas e respectivas exigências de fontes, cor, metadados e anexos. **Micro:** fixtures válidas e violações individuais; **macro:** validar cada perfil declarado com veraPDF e outra ferramenta apropriada, com casos que comprovem falha do validador.
- [ ] **PDF/UA:** implementar PDF/UA-1 e PDF/UA-2, árvore de estrutura, tags, ordem lógica, idioma, cabeçalhos, tabelas, links, alternativas textuais e marcação de artefatos. **Micro:** relações de estrutura e falhas intencionais; **macro:** validação automática por perfil e revisão humana com leitor de tela e navegação por teclado, incluindo tabelas, imagens e links. Extração de texto sozinha não comprova acessibilidade.
- [ ] **Interoperabilidade:** anexos, formulários, metadados, links e marcadores, versões e restrições dos perfis. **Micro:** estrutura e destinos; **macro:** abertura e operação em leitores independentes e validação dos perfis correspondentes.

**Conclusão:** cada perfil e recurso listado tem testes positivos/negativos, validação independente e, para acessibilidade, evidência de revisão humana. Validador automático não cobre todos os requisitos semânticos.
