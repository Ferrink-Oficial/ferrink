# ADR 002 · Engine e interfaces locais

[English](../../en/architecture/002-engine-and-local-interfaces.md) · **Português (Brasil)** · [Español](../../es/architecture/002-engine-and-local-interfaces.md)

**Estado:** arquitetura alvo. Para o que pode ser executado hoje, consulte o [guia de uso](../../usage.md).

## Contexto e decisão

A mesma renderização deve ser utilizável em código Rust, em outras linguagens e em processos isolados. A engine trabalha com tipos internos por etapa. A fachada pública expõe entradas, saídas e diagnósticos com ciclo de vida próprio.

- O parser constrói o DOM. A cascata calcula estilos e a árvore de caixas resolve geometria e mede texto. O layout mede linhas de tabelas com largura resolvida e reaproveita o resultado na fragmentação. O estado de fragmentação acompanha a próxima linha, cabeçalhos, células que cruzam a quebra e passagens exigidas por contadores globais.
- Os fragmentos de página geram operações de desenho e carregam a informação lógica necessária a links, texto pesquisável e, nos perfis pertinentes, estrutura de acessibilidade. Uma interface de emissão consome essa representação para gerar PDF. Perfis PDF/A e PDF/UA, cor ICC/CMYK, caixas de produção, formulários, anexos e processamento de assinaturas e criptografia são critérios para evoluir ou substituir o emissor conforme perfis PDF e publicação avançada. O caminho inicial usa `html5ever` para parsing HTML, prevê `cssparser` para sintaxe CSS, mantém Pango e fontes fixadas como referência tipográfica e avalia `krilla` para emissão com fontes incorporadas e mapas de caracteres. Pango é um adaptador de referência para o caminho inicial, isolado do núcleo. Avaliar backends em Rust para texto e SVG conforme cobertura e perfil. Para homologar pacotes em escala distribuída e evolução, fixar o backend e o catálogo de fontes e exigir evidência visual e semântica por alvo. A validação decide a promoção de cada etapa.
- Cada chamada tem contexto próprio com política de recursos, fontes, limites, cancelamento, diagnósticos e instrumentação por etapa. O resolvedor recebe recursos autorizados pelo chamador. Arquivos e rede arbitrários ficam desabilitados por padrão. O runtime previsto em compatibilidade web interage com DOM e recursos pela mesma sessão. Mutações invalidam o estilo e o layout do DOM. Consultas síncronas de CSSOM e geometria atualizam os resultados necessários antes de responder. A condição de prontidão e o prazo determinam quando o layout de impressão consome o estado do documento. Relógio, fontes, locale e assets podem ser fixados nos testes.
- A fachada Rust recebe HTML em bytes, opções e um conjunto ou resolvedor de recursos. Devolve PDF e diagnósticos ou uma falha com código, etapa e contexto seguro. Recursos incompatíveis produzem diagnóstico conforme o modo requerido pelo roadmap. Cada execução tem estado independente. Configuração e caches reutilizáveis precisam ser limitados e ter garantias de concorrência documentadas. A biblioteca oferece limites cooperativos. Encerramento forçado, contenção de memória do processo e isolamento de entradas não confiáveis cabem ao supervisor.
- A CLI realiza uma conversão por invocação, aceita arquivo ou stdin e escreve o PDF no destino escolhido, com diagnósticos em stderr. O worker mantém uma sessão persistente. Preservar o [protocolo de benchmark por caminhos](../../worker-protocol.md), inclusive seus limites e semântica de falha. Tratar o protocolo de benchmark como interface para entradas confiáveis. Selecionar o transporte novo por opção explícita na invocação do processo. Usar enquadramento por comprimento para bytes e metadados, com limites próprios e respostas estruturadas correlacionadas.
- A ABI C usa convenção C, tipos de largura definida quando aplicável, handles opacos e códigos estáveis. A ABI expõe uma consulta de versão verificável pelo carregador antes de usar o restante da API. Entradas emprestadas só são lidas durante a chamada. A primeira interface C recebe uma coleção fechada de recursos, sem callbacks estrangeiros. Cancelamento usa um handle sinalizável de outra thread, com vida útil até o retorno da chamada e o término de toda sinalização concorrente. Buffers de saída e handles são liberados pelas funções da biblioteca que os criou. Documentar nulabilidade, tamanhos, propriedade e uso concorrente por função. Falhas recuperáveis retornam erro e panics capturáveis são convertidos na fronteira. O contrato local documenta a possibilidade de término do processo em falhas fatais. Aplicar limites também a profundidade e quantidade de nós, páginas, fontes, dimensões decodificadas e memória. Manter `unsafe` proibido no código do núcleo e revisar os crates próprios que cruzam fronteiras nativas, incluindo ABI C, bindings e adaptadores externos.

## Bindings e distribuição local

| Linguagem | Integração | Artefato planejado |
|---|---|---|
| Rust | Fachada Rust idiomática | Crate |
| C | ABI C e header | Biblioteca compartilhada e header da mesma versão |
| Python | PyO3 | Wheels nativos |
| JavaScript/TypeScript | Addon Node-API e tipos TypeScript | Pacote npm com dependências opcionais por sistema, arquitetura e libc, conforme o alvo |
| Java | JNI sobre ABI C | Artefato Maven e bibliotecas nativas por alvo, com carregamento a partir de caminho configurável |
| Go | cgo sobre ABI C | Módulo Go com cgo e compilador C habilitados. Instalação separada do pacote C por alvo, descoberto via `pkg-config` |
| .NET | P/Invoke sobre ABI C | Pacote NuGet com ativos nativos por plataforma |

Adaptadores podem chamar a fachada Rust diretamente quando a ferramenta integra Rust. O binding traduz tipos, erros e concorrência segundo as convenções da linguagem. Chamadas de renderização em APIs assíncronas devem sair da thread do event loop. Testes cobrem liberação, conversões, uso concorrente suportado, cancelamento e a mesma matriz de documentos. Node-API se refere a Node.js. Qualquer binding no navegador exige decisão e validação próprias.

## Alternativas e consequências

Reimplementar a engine por linguagem multiplicaria diferenças de comportamento. Usar um subprocesso em todos os bindings simplificaria a fronteira de memória, com custo de serialização e inicialização. A implementação nativa compartilhada requer matriz de builds, validação de dependências e testes da fronteira de memória. Processos continuam sendo a fronteira para execução isolada.

Referências: [Node-API](https://nodejs.org/learn/modules/abi-stability), [empacotamento Python](https://packaging.python.org/en/latest/guides/packaging-binary-extensions/), [cgo](https://pkg.go.dev/cmd/cgo), [FFI no Rustonomicon](https://doc.rust-lang.org/nomicon/ffi.html).
