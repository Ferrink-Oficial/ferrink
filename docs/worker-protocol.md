# Protocolo do worker persistente

O executor mantém um processo por worker. Cada solicitação recebe uma resposta, na mesma ordem. O protocolo atual se destina ao benchmark local com arquivos do corpus.

1. Escreva em stdin uma linha JSON UTF-8 com o caminho absoluto do HTML, como `{"path":"/corpus/fatura.html"}`. A quebra de linha é obrigatória. O limite da linha é 16 KiB, incluindo o terminador.
2. O motor resolve assets relativos ao arquivo e gera o PDF.
3. Em stdout, escreva o número decimal de bytes, uma quebra de linha e exatamente os bytes do PDF. Faça flush. O próximo cabeçalho segue imediatamente após o payload. O limite do PDF é 256 MiB.
4. Envie logs a stderr. Entrada inválida ou falha de renderização encerra o worker com erro. EOF entre solicitações encerra a sessão. O executor aplica timeout à fase do benchmark.

O worker Rust valida a entrada, o tamanho da resposta e os delimitadores do PDF. A validade estrutural e a fidelidade são avaliadas fora do protocolo, pelo comando `verify`.

## Exercitar a fronteira Rust

```bash
cargo build --locked --release -p pdf-worker
python -m pdfbench verify --engine candidate --case table-240 --strict \
  --candidate './target/release/pdf-worker --delegate python -m pdfbench.reference_worker'
```

`--delegate` inicia um processo persistente com o mesmo protocolo. O adaptador de referência chama o WeasyPrint com a mesma configuração do benchmark. Os números desse caminho incluem o transporte e servem para caracterizar a integração.

O protótipo nativo pode ser iniciado com `pdf-worker --native`. Ele suporta apenas texto simples, conforme o README; o corpus atual contém CSS e tabelas e será rejeitado. Quando a cobertura for suficiente, passe esse comando em `--candidate` para compará-lo com uma referência no mesmo lote.

## Protocolo de perfil nativo

Inicie o worker nativo com `--native --profile-protocol` para solicitar instrumentação. As requisições mantêm o mesmo formato. Uma resposta bem-sucedida começa com uma linha JSON em UTF-8 (exemplo abaixo), seguida por exatamente `pdf_bytes` bytes binários. Use o protocolo com apenas o comprimento nos modos nativo padrão e delegado. O perfil informa as durações das etapas e do texto em nanossegundos inteiros. O tempo de texto está incluído no tempo de layout. Requisições com falha não fornecem perfil. O cabeçalho JSON tem limite de 4.096 bytes incluindo a quebra de linha.

```json
{"protocol":"pdfbench-profile-v1","pdf_bytes":123,"stages_ns":{"parsing":1,"normalization":2,"styles":3,"layout":4,"fragmentation":5,"drawing":6,"serialization":7},"text_ns":1,"width_requests":2,"width_cache_hits":1,"width_shapes":1}
```
