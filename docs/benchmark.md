# Benchmark de HTML para PDF

Suíte em Linux para comparar WeasyPrint, Chromium e um motor candidato. O objetivo é medir o custo de gerar PDFs paginados e acompanhar a fidelidade de um futuro porte para Rust.

## JavaScript confiável no worker

Compile com `cargo build --locked -p ferrink-worker --features javascript` e inicie `pdf-worker --native --trusted-javascript /caminho/absoluto/arquivo.html`. A opção autoriza apenas o caminho absoluto exato aprovado pelo operador, com bytes fixados na inicialização; bytes alterados são recusados. Outros caminhos continuam estáticos. A opção não admite assets, perfil, sessão ou delegação. Funciona nos protocolos clássico e `--job-protocol`. Use apenas arquivos locais confiáveis; use um supervisor de processo para cancelamento.
O diagnóstico usa a fixture versionada `scripted-summary` do corpus estendido em dois lotes de quatro tentativas por motor, com auditoria de todas as saídas. O relatório mantém falhas dos comparadores. Confira `results/results.json` no novo diretório. Uma execução compartilhada não substitui o gate dedicado de M5.

```sh
cargo build --locked --release -p ferrink-worker --features javascript
python tests/worker_dynamic.py target/release/pdf-worker
python -m bench.worker_dynamic runs/trusted-summary
```

## Instalação

Requer Python 3.11+, Chromium, Poppler e as bibliotecas nativas do WeasyPrint. Exemplo para Debian 13:

```bash
sudo apt-get install python3-venv chromium poppler-utils fonts-dejavu-core \
  libpango-1.0-0 libpangoft2-1.0-0 libharfbuzz-subset0
python3 -m venv .venv
. .venv/bin/activate
python -m pip install -r requirements.txt
python -m bench corpus
```

O Chromium vem do sistema. Para comparar máquinas ou commits, fixe a versão dele, as bibliotecas do sistema, as fontes e as dependências Python transitivas no ambiente de execução. Use `--chromium /caminho/do/binário` para selecionar outra instalação.

## Executar

```bash
# Verificações de conteúdo, paginação, posição e diferenças visuais.
python -m bench verify --output runs/fidelidade

# Rodada rápida em um núcleo.
python -m bench run --tag quick --cpus 1 --workers 1 --jobs 10 --repeat 1

# Matriz completa, com documentos individuais e uma carga mista.
python -m bench run --cpus 2 --workers 1 2 4 --jobs 20 --repeat 3 --mixed

# Carga mista sustentada. O limite de tempo por fase deve comportar o lote.
python -m bench run --tag quick --mixed-only --seconds 30 --workers 1 2 4 --timeout 180

# Perfil do caminho Python, fora da medição de desempenho.
python -m bench profile --case table-240 --case table-1200 --jobs 3

python -m unittest discover -s tests -v
python -m unittest discover -s bench/tests -v
```

`--case`, `--tag` e `--engine` podem ser repetidos. A seleção por nome e por tag é cumulativa entre os dois filtros. Cada comando grava seus resultados em um novo diretório sob `runs/` por padrão. Veja `python -m bench run --help` para os parâmetros disponíveis.

## Corpus

| Caso | Exercita |
|---|---|
| `invoice` | Fatura de uma página e 12 linhas identificáveis |
| `table-240` | Tabela de 240 linhas e cabeçalhos repetidos |
| `table-1200` | Tabela longa com 1.200 linhas e alturas variáveis |
| `contract` | Texto fluido, seções, órfãs e viúvas |
| `page-breaks` | Quebras de página explícitas e seis capítulos |
| `table-spans` | Células com `rowspan` e `colspan`, além de blocos indivisíveis |
| `columns` | Texto em múltiplas colunas |
| `svg` | Gráficos vetoriais em SVG |
| `images` | Três JPEGs incorporados com geração determinística |
| `typography` | Acentos, fontes, pesos e amostras em árabe, grego e cirílico |
| `labels` | 90 etiquetas de tamanho fixo distribuídas em páginas |

Passe `--corpus caminho` para incluir templates reais. O diretório deve conter um `manifest.json` e os HTMLs. Recursos locais podem ficar junto do HTML ou em subdiretórios. Use caminhos relativos e UTF-8. Exemplo de manifesto:

```json
{
  "fixtures": [
    {
      "name": "proposal",
      "description": "Proposta comercial",
      "html": "proposal.html",
      "min_pages": 1,
      "max_pages": 3,
      "required_text": ["Valor total"],
      "ordered_ids": ["ROW000001", "ROW000002"],
      "tags": ["proposal"],
      "page_counter": false
    }
  ]
}
```

`repeated_text` exige o trecho em todas as páginas. `page_counter` define a verificação do rodapé `PAG n / total` e vale por padrão. A suíte usa os HTMLs sintéticos como entradas confiáveis. Para medir seu produto, inclua os documentos reais mais comuns, os mais caros e o conjunto de fontes que você entrega em produção.

## Medições

- Cada célula da matriz cria processos independentes. Cada processo do Chromium mantém o navegador e uma página abertos. Cada processo WeasyPrint reaproveita a configuração de fontes. Cada worker processa um PDF por vez.
- O primeiro PDF e o aquecimento precedem a carga sincronizada. O lote medido começa quando os workers são liberados e termina quando o último worker conclui. `--jobs` e `--seconds` são mínimos por worker. Na carga mista, cada worker percorre o corpus selecionado pelo menos uma vez. Cada repetição embaralha a ordem das células de forma reproduzível.
- CPU é a diferença de tempo de CPU da árvore de processos durante o lote. O relatório inclui vazão, latências p50/p95/p99 e máxima, tamanho médio do PDF, memória aquecida e picos amostrados de PSS e RSS. PSS rateia páginas compartilhadas. RSS pode contá-las mais de uma vez. Picos mais rápidos que o intervalo de amostragem podem escapar. Para dimensionar produção, meça também `memory.peak` em um cgroup dedicado.
- O tempo até o primeiro PDF inclui iniciar o worker e seu motor. É medido com o ambiente do sistema já ativo e pode se beneficiar do cache do SO. A latência do lote mede uma geração em andamento. Uma fila de produção pode acrescentar espera.
- Chromium recebe o HTML de uma rota interceptada localmente via Playwright. WeasyPrint recebe o HTML já lido e usa a localização original como base para recursos. A medição inclui as chamadas de integração de cada motor. Durante a carga, PDFs ficam na memória, exceto com `--audit` (que os grava durante o lote e os valida depois). A verificação grava PDFs e roda fora do cronômetro.
- `results.json` contém resultados por repetição, versões, afinidade, quotas visíveis e hashes dos HTMLs. `results.csv` permite análise externa e `summary.md` resume medianas. Para estimar p99 com poucas amostras, amplie o lote. O perfil `.prof` inclui o custo de instrumentação e serve para localizar gargalos dentro do WeasyPrint.

### Custo

`US$/1.000 = 1.000 × (vCPU alocada × tarifa CPU/s + GiB alocado × tarifa RAM/s) ÷ PDFs/s`

As tarifas padrão são ilustrativas. Use `--cpu-rate`, `--memory-rate`, `--vcpus` e `--memory-gib` para refletir o provedor e o tamanho da instância. Para comparar configurações com RAM alocada diferente, rode cada motor com seus parâmetros. Faça primeiro a comparação com alocações iguais para isolar o efeito da vazão. A projeção cobre processamento ativo. Some custos de ociosidade, partida, fila e armazenamento em uma projeção operacional.

## Fidelidade

`verify` salva o PDF de cada motor e gera `fidelity.json`. Verifica presença de texto, ordenação dos IDs, cabeçalhos repetidos e contagem de páginas conforme o manifesto. A comparação usa WeasyPrint como referência por padrão. O relatório mostra igualdade de texto por página, tamanho da página, cobertura e deslocamento p95 das coordenadas das palavras, além da maior fração de pixels alterados em uma página. A imagem é comparada a 72 DPI por padrão. `--pixel-delta` define a diferença de cor ignorada por pixel.

Execute `verify --strict --evidence` para registrar as impressões digitais dos mecanismos e do corpus. Os casos com falha ou tempo limite permanecem no relatório junto aos resultados bem-sucedidos. A verificação estrita exige as métricas aplicáveis e, por padrão, a correspondência de todas as posições de palavras extraídas. Ajuste `--min-word-coverage` apenas pelos critérios declarados previamente.

Para Chromium, diferenças em relação à referência servem como diagnóstico. Para validar o porte, use `--strict` com tolerâncias explícitas para posição e imagem. `--dpi 0` omite a etapa raster. O resultado também inclui os erros semânticos, que fazem o comando retornar código diferente de zero.

## Conectar um candidato

O [protocolo do worker](worker-protocol.md) documenta o formato aceito por `--candidate` e os comandos para o teste com o WeasyPrint de referência.

## Resultados iniciais

A [baseline](../bench/baseline/README.md) registra a rodada completa no ambiente de desenvolvimento, com CSV e JSON de medição.

## Medições de tabelas nativas

Com as dependências Python fixadas instaladas, execute o benchmark isolado abaixo. Ele mede as tabelas de 12, 240, 1.200 e 2.400 linhas em 15 rodadas pareadas com semente fixa de embaralhamento. O relatório preserva cada tentativa, seu resultado de auditoria, os tempos das etapas nativas, o tempo de texto em layout e as contagens de medição de largura, além do tempo total de renderização do WeasyPrint. O tempo de texto faz parte do layout e exclui o texto nas margens de página. Cada PDF é verificado no pypdf e PDFium fora do intervalo medido. A medição inclui a leitura da entrada e exclui a inicialização do processo e a gravação do PDF. Os resultados servem para diagnóstico nesta máquina. Uma afirmação sobre desempenho exige evidências separadas de fidelidade visual e carga controlada.

Instale o GNU time em `/usr/bin/time`. Ele mede CPU e pico de RSS do processo inteiro, incluindo inicialização e gravação. O relatório inclui p50, p95, p99 e intervalo interquartil. Trate os percentis de cauda de amostras pequenas como diagnóstico.

```sh
cargo build --locked --release -p render-core --example profile_render
python tests/table_benchmark.py --output runs/tables/table-benchmark.json
```

A amostra isolada mostra menor latência serial na máquina medida. Comparações de produção ainda exigem workers frios e aquecidos, carga concorrente, pico de memória do conjunto de workers e custo por PDF válido em um host Linux controlado. Amplie a carga com texto denso, múltiplos sistemas de escrita, mídia e CSS moderno à medida que a cobertura nativa crescer. Mantenha entradas não suportadas e falhas visíveis no relatório.

Use a referência versionada da API do WeasyPrint como modelo para documentar opções de renderização e estabilidade. A separação entre tutoriais executáveis e cobertura CSS no Vivliostyle ajuda a identificar quais modelos podem ser renderizados nativamente. [WeasyPrint API](https://doc.courtbouillon.org/weasyprint/stable/api_reference.html) · [Vivliostyle documentation](https://vivliostyle.org/documents/)

Use `run --audit` para salvar os PDFs medidos e verificar paginação e texto após cada lote com pypdf e PDFium. A vazão do lote inclui a gravação dos PDFs. Use `valid_pdf_per_s` e `modeled_usd_per_1000_valid` para resultados auditados. Quando uma execução inclui `--audit` ou erros de lote, `summary.md` apresenta `PDF/s` e `Valid PDF/s` ao lado de `Audit Failures` e `Batch Errors`.

Gere as cargas opcionais com `corpus --extended`. Elas incluem uma tabela de 10 mil linhas, 50 capítulos de texto denso, um layout Grid/Flex e vários sistemas de escrita. O relatório preserva os lotes com falha e continua a matriz. A auditoria separa os bytes armazenados de fontes, imagens e conteúdo de página dos demais streams acessíveis e do restante do PDF. O restante inclui a sintaxe e os dados de referência cruzada.

Adicione `--real-catalog tests/corpus/real/catalog.json` ao comando do corpus para incluir os documentos e recursos do catálogo com hashes verificados. Defina `--allow-asset-dir` do worker nativo como o diretório importado `real` para executar esses casos. O corpus ampliado inclui `scripted-summary`, que exige a execução de JavaScript para gerar seu texto esperado.

## Carga aberta e comparação pareada

O primeiro comando executa uma carga exploratória de Poisson. No modo aberto, `--jobs` é o total de chegadas programadas por lote. Use `--arrival-pattern burst` para chegadas simultâneas ou `--arrival-pattern ramp` para carga crescente, com `--arrival-rate` em chegadas/s² na rampa. `--warmup 0` pula aquecimentos adicionais após o primeiro PDF medido. Varie taxas, processos e trabalhos para explorar saturação e carga sustentada. O relatório registra chegada, fila, serviço, falhas, tempos limite e trabalhos que ainda não haviam chegado no tempo limite. Os percentis de latência ponta a ponta em carga aberta usam renderizações concluídas com êxito. Os dados de memória do cgroup descrevem o grupo visível quando disponíveis. Seu pico pode incluir outras cargas ou lotes anteriores. Cargas fechadas preservam trabalhos observados no tempo limite do lote. A contagem de tentativas é um limite inferior, e o lote continua marcado como falha.

O campo `cgroup_cpu_s` é a variação de CPU no cgroup de contabilização visível, incluindo outros processos nesse escopo. A estimativa amostrada da árvore de processos do worker é relatada separadamente. Use um grupo de contabilização isolado para medir a campanha.

Execute com `--temperature cold` para incluir a inicialização dos processos e dos renderizadores no lote medido. Os trabalhos frios usam processos novos e pulam as renderizações preliminares. O cache do sistema pode estar aquecido.

Use `--native-stage-timings` com `--candidate "./target/release/pdf-worker --native --profile-protocol"` para registrar um `native_profile` por renderização nativa medida. Referências e renderizações com falha ou tempo limite não têm perfil. A instrumentação pode alterar o desempenho medido. Mantenha as execuções instrumentadas separadas das comparações de aceitação.

Passe `--fallback-engine` (e `--fallback-candidate` ao usar um worker candidato de fallback) para registrar o uso de fallback por trabalho (`fallback`, `fallback_engine`, `primary_error`) e a contagem `fallbacks` do lote sem excluir tentativas ou custos de fallback dos denominadores. Auditorias completas pós-execução (`--audit`) registram `mode: "full"` e `sampling_rule: "100% of attempted jobs"`.

```sh
cargo build --locked --release -p ferrink-worker
python -m bench run --case invoice --engine candidate --engine weasyprint --engine chromium \
  --candidate './target/release/pdf-worker --native' --workers 1 2 --jobs 8 --repeat 2 \
  --arrival-rate 8 --audit --output runs/open-invoice
python -m bench compare ledger.json --seed 31 --resamples 10000 --confidence .95 \
  --output runs/paired-comparison
```

Para congelar uma execução antes de medir, use `--write-plan plan.json` com as opções pretendidas de `run`. Execute o mesmo comando com `--plan plan.json` no lugar. O plano fixa a carga selecionada, a ordem dos lotes, as impressões digitais do corpus e das ferramentas e os limites de alocação visíveis. A execução registra o hash do plano e rejeita divergências. Guarde o plano fora do diretório do corpus. O plano não verifica o isolamento do executor nem substitui as evidências de fidelidade e custo.

Para uma execução congelada, use `python -m bench ledger runs/open-invoice/results.json costs.json coverage.json --output ledger.json` para gerar o registro, incluindo lotes ausentes. Forneça uma lista de custos indexada por `case`, `engine`, `workers` e `repeat`, e um mapa de cobertura por caso e mecanismo. Forneça os custos explicitamente para cada lote usado em uma comparação.

Para vincular a cobertura às evidências, adicione `--fidelity-contract contract.json` ao congelar e executar o plano. O array JSON declara `id`, `reference`, `fixtures` (nome para caminho relativo ao corpus), `engines`, `options` (`strict`, `dpi`, `pixel_delta`, `max_displacement_pt`, `max_pixel_fraction`) e `min_word_coverage` de cada relatório. Passe a `ledger` um `--fidelity-report ID=PATH` por relatório no lugar do arquivo de cobertura manual. A campanha verifica novamente a evidência registrada contra o plano. Registros ausentes ou divergentes deixam a cobertura desconhecida.

Use `--cost-policy rates.json` ao congelar e executar o plano para declarar previamente uma moeda comum e seis tarifas. Cada tarifa tem `amount` e `unit` em `rates`. Depois, passe `ledger --usage` e forneça registros por lote com entradas `usage` que definam `quantity` e a `unit` correspondente para cada componente. A campanha recalcula os custos a partir das quantidades registradas. Forneça quantidades para todos os componentes, inclusive os com tarifa zero.

Para várias cargas congeladas, passe um arquivo JSON de campanha e os registros correspondentes para `python -m bench campaign campaign.json ledger-a.json ledger-b.json --output runs/campaign`. Declare `candidate`, `reference`, `seed`, `resamples`, `confidence` e `scenarios` antes de medir. Cada cenário fornece `id`, `class`, `weight` positivo, `case`, `workers` e seu `plan` congelado completo. Prepare uma campanha por referência. Inclua todos os casos e números de workers planejados. O relatório fornece intervalos por cenário, classe e agregado com repetições pareadas amostradas em cada cenário. Ele aplica pesos ao custo por PDF válido e à média dos p95 das repetições de cada mecanismo em cada cenário antes de dividir. Evidência ausente ou instrumentada deixa o agregado inconclusivo.

Para preservar as comparações das referências e selecionar o menor custo ponderado observado em uma população congelada, substitua `reference` por uma lista `references` no manifesto da campanha e use `python -m bench select-reference campaign.json ledger-a.json ledger-b.json --output runs/references`. A compatibilidade desconhecida deixa a seleção inconclusiva. A evidência estrita compara os inventários de fontes disponíveis e os binários do Poppler com o plano.

Execute `python -m bench readiness campaign.json ledger.json --output runs/readiness` para inventariar as dimensões planejadas e observadas da carga. Use `workload_classes` no cenário para populações declaradas e `readiness_claims` para declarar cargas sustentadas ou de saturação. Essas declarações exigem evidências independentes.

Use `python -m bench archive runs/campaign --output runs/campaign-index.json` para gravar um índice SHA-256 externo de um diretório de evidências e `python -m bench archive runs/campaign --verify runs/campaign-index.json` para verificar os bytes dos arquivos e as entradas de diretório contra alterações posteriores à indexação.

Para o segundo comando, forneça um registro JSON com `records` e `coverage`. Cada registro contém `case`, `workers`, `repeat`, `engine`, `attempts`, `audited`, `valid`, `p95_ms` e `costs`. Use `batch_error` para indicar falha do lote. Os custos são valores monetários na mesma moeda e exigem `startup`, `idle`, `queue`, `processing`, `storage` e `other`. Aloque cada custo uma vez, inclusive os de tentativas malsucedidas. Use a mesma carga, política de recursos e definição de latência em cada registro de comparação. Defina `coverage[case][engine]` como true apenas com evidência de fidelidade, false para entradas incompatíveis ou null quando desconhecida.

O relatório compara cada referência de forma independente com intervalos percentis de bootstrap pareado para a razão entre custos agregados por PDF válido e a razão entre as médias dos p95 das repetições. Guarde os registros, resultados brutos, relatórios de fidelidade e parâmetros definidos previamente. A comparação não aprova o marco. O [contrato de validação](roadmap/validation.md) exige executor dedicado, matriz de carga congelada e evidência de fidelidade para todos os documentos incluídos.

### Testes de impressão do WPT

Execute os casos fixados de impressão do Web Platform Tests (WPT) (`tests/wpt/manifest.json`) página por página via PDFium com `python -m bench wpt --manifest tests/wpt/manifest.json --engine weasyprint --engine candidate --candidate "./target/release/pdf-worker --native"`. O executor classifica cada teste como `pass`, `visual_diff`, `unsupported` ou `error` em `wpt-results.json` e `summary.md`, mantendo recursos não suportados separados de regressões visuais. [WPT print reftests](https://web-platform-tests.org/writing-tests/print-reftests.html)

O arquivo versionado `tests/fixtures/dynamic/scripted-summary.html` exercita um evento, uma promise e uma alteração de texto no DOM. Gere-o com `python -m bench corpus --extended`; o texto e a contagem de páginas esperados constam no manifesto ampliado. Chromium é uma **referência delegada**, não o motor nativo. O benchmark usa um contexto novo por renderização, bloqueia service workers e WebSockets, encaminha requisições HTTP(S) apenas ao diretório do caso, espera carregamento e fontes com limites de 30 segundos e informa exceções não tratadas da página. Este ambiente serve a casos confiáveis e não é um sandbox de segurança: não limita todas as APIs de rede do navegador, CPU, memória ou tempo de geração do PDF. Os timeouts do processo externo continuam aplicáveis. O worker nativo pode executar JavaScript opt-in apenas para um arquivo local confiável autorizado; veja [uso](usage.md). Temporizadores, módulos, prontidão assíncrona, política de rede, cotas de recursos e relógio virtual permanecem pendentes; este caso isolado não satisfaz M8 nem o gate completo de desempenho M5.
