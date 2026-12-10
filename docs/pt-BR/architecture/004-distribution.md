# ADR 004 · Distribuição e ciclo de vida

[English](../../en/architecture/004-distribution.md) · **Português (Brasil)** · [Español](../../es/architecture/004-distribution.md)

**Estado:** política alvo de publicação do **Ferrink** (*Ferrum + Ink* — *"The open-source document engine, built in Rust"*). O projeto será publicado como código aberto sob a licença **`Apache-2.0`**, tendo como alvos a organização `github.com/ferrink`, o crate e a CLI `ferrink`, e os domínios `ferrink.dev` / `ferrink.rs`.

## Decisão

Publicar por superfície, a partir de commits identificáveis e artefatos imutáveis. Expor a versão da engine e seus recursos compilados para diagnóstico. Usar tags por superfície no formato `<superfície>/v<versão>` e changelog por família de artefatos. Aplicar SemVer sobre as APIs públicas declaradas, com estabilidade experimental explicitada antes de 1.0. Tratar a versão da ABI e as versões de protocolo como contratos próprios, com matriz de compatibilidade publicada.

| Superfície | Política de release |
|---|---|
| Engine, fachada Rust e ABI | Crate público `ferrink` (sustentado internamente por `render-core`) com uma versão identificável da engine por build. Mudança incompatível da ABI exige versão maior da ABI e identificação correspondente no header e no carregamento da biblioteca. |
| Bindings locais (`Ferrink SDK`) | Coordenar o release com a versão de engine embutida ou suportada. Identificar a versão do binding e da engine no diagnóstico. Conferir a ABI antes de usar bibliotecas carregadas separadamente. |
| CLI (`ferrink`), worker e imagens | Distribuir a CLI `ferrink` (`render`, `validate`, `inspect` e, pós-consolidação, `merge`), o binário `pdf-worker`, checksums e imagens por digest. Documentar engine e protocolos incluídos. O protocolo local atual tem contrato separado da API HTTP. |
| Serviço (`Ferrink Cloud`) e SDKs HTTP | Versionar clientes separadamente, com faixa de versões da API testadas. Usar nova versão principal da API para mudanças incompatíveis. Durante migração, publicar janela e critérios de retirada da versão antiga. |
| Benchmarks, QA e Ecossistema | Manter **Ferrink Bench** (`pdfbench`) e relatórios de conformidade **Ferrink QA** vinculados aos hashes exatos da engine; superfícies visuais/corporativas (**Ferrink Studio**, **Ferrink Enterprise**) permanecem planejadas separadamente do núcleo `Apache-2.0`. |
| Documentação | Associar manual e referência às versões publicadas em `ferrink.dev` / `ferrink.rs`. Identificar de forma visível o conteúdo de desenvolvimento. |

Antes da publicação aberta, mantenedores incluem na raiz o `LICENSE` (`Apache-2.0`), `NOTICE` (cobrindo fontes distribuídas, fixtures do WPT e atribuições de terceiros), responsáveis, política de contribuição (`CONTRIBUTING.md`) e canal privado de segurança (`SECURITY.md`). Antes de empacotar binários nativos ou WebAssembly, revisar a compatibilidade de licenças e obrigações de distribuição de bibliotecas, fontes e fixtures incluídas frente à `Apache-2.0`. Antes de lançar cada família de pacotes, responsáveis pela integração confirmam propriedade dos nomes e registros, credenciais de menor privilégio, versões de toolchain e runtimes, e matriz de plataformas e arquiteturas. Linux, Windows, macOS e WebAssembly (`wasm32` / WASI) são alvos do roadmap. A matriz publicada lista apenas combinações reproduzidas. Crates, pacotes WASM, wheels, npm, Maven, módulos Go, NuGet, arquivos C e imagens seguem a distribuição nativa descrita nos ADRs correspondentes.

Construir em CI com fontes, assets e dependências versionadas. Validar instalação a partir dos artefatos empacotados, incluindo carregamento nativo, exemplo mínimo e teste de erro. Para cada artefato de release, registrar hash, SBOM e proveniência. Assinar binários, bibliotecas e imagens de release. Identificar imagens pelo digest publicado. A publicação depende do pipeline e das identidades habilitadas. Manter os artefatos da última versão homologada. Para o serviço, testar atualização e rollback conservando a leitura de jobs existentes, e promover motor por template em modo sombra e canário conforme [qualidade](../../quality.md).

## Alternativas e consequências

Uma versão única para todos os pacotes facilitaria a identificação de um lote, com relançamentos desnecessários de clientes remotos. Versões por superfície exigem matriz e testes cruzados, mas permitem correções locais. Referência: [Semantic Versioning 2.0.0](https://semver.org/).
