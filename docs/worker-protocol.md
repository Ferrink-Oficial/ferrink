# Protocolo do worker persistente

O protocolo padrão de benchmark, que transmite apenas o comprimento, mantém um processo por worker. Cada solicitação recebe uma resposta, na mesma ordem. O protocolo atual se destina ao benchmark local com arquivos do corpus.

1. Escreva em stdin uma linha JSON UTF-8 com o caminho absoluto do HTML, como `{"path":"/corpus/fatura.html"}`. A quebra de linha é obrigatória. O limite da linha é 16 KiB, incluindo o terminador.
2. O motor resolve assets relativos ao arquivo e gera o PDF.
3. Em stdout, escreva o número decimal de bytes, uma quebra de linha e exatamente os bytes do PDF. Faça flush. O próximo cabeçalho segue imediatamente após o payload. O limite do PDF é 256 MiB.
4. Envie logs a stderr. Entrada inválida ou falha de renderização encerra o worker com erro. EOF entre solicitações encerra a sessão. O executor aplica timeout à fase do benchmark.

O worker Rust valida a entrada, o tamanho da resposta e os delimitadores do PDF. A validade estrutural e a fidelidade são avaliadas fora do protocolo, pelo comando `verify`.

## Exercitar a fronteira Rust

```bash
cargo build --locked --release -p ferrink-worker
python -m bench verify --engine candidate --case table-240 --strict \
  --candidate './target/release/pdf-worker --delegate python -m bench.reference_worker'
```

`--delegate` inicia um processo persistente com o mesmo protocolo. O adaptador de referência chama o WeasyPrint com a mesma configuração do benchmark. Os números desse caminho incluem o transporte e servem para caracterizar a integração.

Inicie a engine nativa com `pdf-worker --native`. Ela suporta um subconjunto documentado de HTML e CSS, incluindo tabelas; recursos de layout não suportados são rejeitados em modo estrito. Use esse comando em `--candidate` para compará-lo com uma referência, respeitando o contrato de validação do benchmark.

## Protocolo de perfil nativo

Inicie o worker nativo com `--native --profile-protocol` para solicitar instrumentação. As requisições mantêm o mesmo formato. Uma resposta bem-sucedida começa com uma linha JSON em UTF-8 (exemplo abaixo), seguida por exatamente `pdf_bytes` bytes binários. Use o protocolo com apenas o comprimento nos modos nativo padrão e delegado. O perfil informa as durações das etapas e do texto em nanossegundos inteiros. O tempo de texto está incluído no tempo de layout. Requisições com falha não fornecem perfil. O cabeçalho JSON tem limite de 4.096 bytes incluindo a quebra de linha.

```json
{"protocol":"pdfbench-profile-v1","pdf_bytes":123,"stages_ns":{"parsing":1,"normalization":2,"styles":3,"layout":4,"fragmentation":5,"drawing":6,"serialization":7},"text_ns":1,"width_requests":2,"width_cache_hits":1,"width_shapes":1}
```

## Protocolo de sessão (`--session`)

O protocolo padrão de benchmark (somente comprimento) permanece inalterado para os consumidores atuais de benchmark. Inicie o protocolo de sessão persistente (`version: 1`) com:

```bash
pdf-worker --session --native [--allow-asset-dir DIR] [--max-in-flight N] [--max-request-bytes N] [--max-pdf-bytes N] [--deadline-ms N] [--log-json] [--deterministic] [--metrics-file PATH] [--metrics-prometheus-file PATH] [--ops-store DIR] [--ops-max-attempts N]
pdf-worker --session [opções de sessão] --delegate PROGRAM [ARG ...]
```

(Ao usar `--delegate`, coloque as opções de sessão antes de `--delegate`, pois `--delegate` repassa todos os argumentos seguintes ao processo filho.)

1. **Requisições (linhas JSON UTF-8 em stdin):**
   - `{"type":"hello","version":1,"client":"..."}` -> `{"type":"hello_ack","version":1,...}`
   - `{"type":"ping","id":"..."}` -> `{"type":"pong","id":"..."}`
   - `{"type":"render","job_id":"...","path":"/abs/file.html"}` (ou `"html_base64":"..."`, opcionais `deadline_ms`, `tenant_id`, `idempotency_key` usado quando `--ops-store DIR` está ativo, `deterministic` booleano opcional, e `limits`: `max_pages`, `max_glyphs`, `max_input_bytes`, `max_pdf_bytes`, `max_table_cells`, `deadline_ms`)
   - `{"type":"cancel","job_id":"..."}`
   - `{"type":"shutdown"}` (ou EOF limpo entre requisições drena jobs em andamento e encerra com `0`)
2. **Respostas (linha JSON UTF-8 em stdout, seguida imediatamente por `pdf_bytes` bytes binários quando `status == "ok"`):**
   - `status`: `"ok"`, `"error"`, `"cancelled"` ou `"rejected"` (backpressure quando `in_flight >= --max-in-flight`).
   - Erros por job retornam `{ "code", "stage", "message", "retryable" }` estruturados sem encerrar o worker; falhas no delegado reiniciam um novo processo delegado para os jobs seguintes.
   - Erros fatais de framing (JSON inválido, requisição acima do limite, versão não suportada) emitem `{"type":"protocol_error",...}` e encerram com erro.

## Protocolo resiliente por trabalho (`ferrink-job-v1`)

Inicie o worker nativo com `--native --job-protocol` (opcionalmente combinado a `--allow-asset-dir DIR`) para recuperação de erros por trabalho sem queda do processo. Cada requisição é uma linha JSON UTF-8 de até 16 KiB:

```json
{"id":"job-1","path":"/caminho/abs/fatura.html","mode":"strict"}
```

`mode` aceita `"strict"` (padrão) ou `"compatible"`. Cada resposta grava uma linha de cabeçalho JSON limitada (até 64 KiB) seguida por `pdf_bytes` bytes PDF brutos (`0` bytes quando `"status":"error"`), mantendo a sessão do worker viva diante de frames JSON malformados, caminhos relativos, arquivos ausentes, rejeições `UnsupportedFeature` em modo estrito e limites cooperativos:

```json
{"protocol":"ferrink-job-v1","id":"job-1","status":"ok","pdf_bytes":12345,"diagnostics":[]}
{"protocol":"ferrink-job-v1","id":"job-2","status":"error","pdf_bytes":0,"diagnostics":[],"error":{"code":"unsupported_feature","stage":"styles","message":"..."}}
```

Quando os diagnósticos excedem o limite do cabeçalho, a resposta omite todos eles e inclui `"diagnostics_truncated":true`; clientes devem tratá-los como incompletos. Quadros de entrada muito grandes são descartados até a próxima quebra de linha sem manter a linha inteira em memória; a resposta é enviada após o descarte. Um quadro final sem quebra de linha recebe um erro no EOF e encerra a sessão. JSON inválido e quadros grandes demais não têm ID recuperável. Falhas de I/O e encerramento do processo não são erros por trabalho; este protocolo não oferece cancelamento nem prazo imposto externamente.

Mensagens de erro com mais de 4.096 bytes UTF-8 são reduzidas em uma fronteira de caractere e incluem `"message_truncated":true` em `error`.

### Limites operacionais e idempotência

Um erro fatal de framing é emitido após o término dos jobs aceitos e é o último frame. Cancelamento e prazos nativos são cooperativos nas fronteiras das etapas (incluindo os loops de layout e paginação). Em jobs delegados eles interrompem e coletam o processo filho direto enquanto aguardam a resposta. No Unix o worker também sinaliza seu grupo de processos enquanto o líder estiver ativo; descendentes separados e isolamento rígido de recursos exigem sandbox/supervisor externo.

Com `--ops-store`, a impressão digital da sessão inclui bytes e identidade da entrada, limites efetivos, modo `deterministic` e tipo e configuração do backend (diretório autorizado ou programa e argumentos delegados); arquivos nativos são renderizados a partir dos bytes capturados. Tenants anônimos e explicitamente nomeados usam namespaces separados. O namespace `session-v1` isola os registros; erros recuperáveis são reexecutados até `--ops-max-attempts N` (padrão `1`). Com assets locais autorizados ou renderização delegada, um acerto de cache renderiza novamente e compara o PDF antes de devolvê-lo. Isso pode custar tanto quanto uma nova renderização e não detecta mudanças em recursos que produzam saída idêntica; leituras de arquivo e efeitos externos do delegate não são capturados atomicamente.
