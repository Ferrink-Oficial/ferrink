# Contrato de validação

## Evidências e determinismo

- Cada recurso tem casos mínimos positivos e negativos, fronteiras, interação com outros recursos e regressão reproduzível. Cada fixture registra entrada, assets e hashes, fontes/licenças, configuração, versão do motor, referência, saída esperada e comando. Dados pessoais não entram no corpus.
- Testes micro: entrada mínima, resultado exato em AST, estilo computado, geometria em unidades fixas, display list ou estrutura PDF. Um caso que remove ou altera intencionalmente o resultado esperado deve falhar. Testes de propriedades usam seeds fixas e registram seeds e entradas em falhas; fuzzing contínuo preserva reproduções minimizadas.
- Testes macro: worker real processa documentos completos e múltiplos jobs; leitores PDF independentes verificam estrutura, texto, páginas, metadados e links. Diferenças de pixels/geometria são medidas contra referência versionada e em regiões críticas; inspecionar imagens quando necessário. Ordem, contagem exata e integridade dos marcadores são verificadas independentemente da comparação visual.
- Fixar locale, timezone, relógio, seeds, fontes, assets, versão de bibliotecas, rasterizador, DPI, opções de impressão e ambiente. Quando possível comparar saída sem metadados voláteis; diferença binária não substitui validação semântica. Proibir rede externa em fixtures determinísticas; usar servidor local controlado nos testes de rede.
- Definir antes da execução referência, população, zonas críticas, limites de diferenças, cobertura mínima de palavras, geometria, cor e política de antialiasing por fixture e versão. Métrica ausente, NaN, palavra sem correspondência ou ferramenta que não executou não implica sucesso. Registrar artefatos, comando, hashes, logs e ambiente para reprodução. Mudança de referência requer revisão, não atualização cega de snapshots.
- Determinismo de comportamento significa mesma saída semântica e resultado de validação nas condições fixas. Tempo, scheduling e renderização gráfica podem variar: benchmarks usam desenho estatístico pré-definido, não igualdade exata de duração. Testes de isolamento verificam invariantes, não ordem imprevisível entre processos.

## CI e evals

- PR: formatação, lint, testes unitários e integração, casos negativos, verificações de licenças, segurança e corpus reduzido, incluindo ao menos um documento nativo por recurso concluído. Cada falha deve bloquear o gate aplicável.
- Corpus completo em CI separado: padrões web relevantes, documentos sintéticos e reais anonimizados, regressões, semântica, raster e estrutura. Publicar PDFs, relatórios e diffs com retenção apropriada; dados sensíveis nunca em artefatos públicos.
- Evals registram matriz recurso × fixture × motor × versão × resultado × evidência e critérios fixados antes da rodada. Cobertura parcial, erro, não aplicável e não executado são estados distintos. Um recurso só é suportado quando todos os comportamentos declarados e interações previstas passam, incluindo exemplos adversariais.
- CI de runners compartilhados detecta regressões funcionais e gera diagnóstico de desempenho; gate de performance exige máquina dedicada e controlada. Simular testes defeituosos e referências ausentes para verificar que os gates falham fechados.

## Protocolo de benchmarking

Antes da rodada versionar corpus, mistura, pesos, metas e hipóteses; fixar hardware, quotas, sistema, versões, fontes, cache, política de recursos, paralelismo, tarifas e configuração. Comparar motores apenas onde os mesmos documentos e requisitos de fidelidade são satisfeitos; publicar também diferenças de cobertura e resultados de cada referência. Comparações de processamento isolado e ponta a ponta são separadas.

Contabilizar todas as tentativas, sucessos estrutural e semanticamente válidos, falhas, timeout, retries, fallback e custos associados. Auditar a validade de saídas identificadas por job fora do caminho cronometrado, sem excluir falhas do denominador. Medir latência de chegada, fila, início, fim, p50/p95/p99, vazão útil, CPU, memória do cgroup, tamanho do PDF e custo incluindo ociosidade, partida, fila, armazenamento e recursos alocados. Registrar se a auditoria foi total ou amostral e sua regra; para o gate quantitativo de desempenho e escala, auditar integralmente todas as saídas contadas como válidas.

Executar carga fechada e aberta, rampas, rajadas, saturação, concorrência, cold/warm e sustentação; incluir faturas, tabelas longas, imagens, documentos reais, JavaScript e mix publicado. Rodar repetições pareadas em ordem aleatória com seed e intervalos de confiança definidos previamente; arquivar dados brutos e falhas. Não selecionar apenas a melhor execução. Regressões e variabilidade são reportadas por classe e também no agregado ponderado.

desempenho e escala exige pelo menos 20% de redução de custo por mil PDFs válidos contra a referência compatível de menor custo, com p95 não pior e fidelidade aprovada. A regra estatística, tarifas, alocações e população devem estar congeladas antes do teste; o limite superior do intervalo de confiança da razão de custos deve ficar em ou abaixo de 0,8 e o da razão de p95 em ou abaixo de 1,0. Se a evidência não permitir essa conclusão, o marco permanece aberto. Desempenho superior em todos os cenários não pode ser inferido desse resultado.
