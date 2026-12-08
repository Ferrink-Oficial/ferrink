# ADR 004 · Distribuição e ciclo de vida

[English](../../en/architecture/004-distribution.md) · **Português (Brasil)** · [Español](../../es/architecture/004-distribution.md)

**Estado:** política alvo de publicação. A abertura do código é uma decisão de produto. A licença específica ainda requer definição.

## Decisão

Publicar por superfície, a partir de commits identificáveis e artefatos imutáveis. Expor a versão da engine e seus recursos compilados para diagnóstico. Usar tags por superfície no formato `<superfície>/v<versão>` e changelog por família de artefatos. Aplicar SemVer sobre as APIs públicas declaradas, com estabilidade experimental explicitada antes de 1.0. Tratar a versão da ABI e as versões de protocolo como contratos próprios, com matriz de compatibilidade publicada.

| Superfície | Política de release |
|---|---|
| Engine, fachada Rust e ABI | Uma versão identificável da engine por build. Mudança incompatível da ABI exige versão maior da ABI e identificação correspondente no header e no carregamento da biblioteca. |
| Bindings locais | Coordenar o release com a versão de engine embutida ou suportada. Identificar a versão do binding e da engine no diagnóstico. Conferir a ABI antes de usar bibliotecas carregadas separadamente. |
| CLI, worker e imagens | Distribuir binário, checksums e imagens por digest. Documentar engine e protocolos incluídos. O protocolo local atual tem contrato separado da API HTTP. |
| Serviço e SDKs HTTP | Versionar clientes separadamente, com faixa de versões da API testadas. Usar nova versão principal da API para mudanças incompatíveis. Durante migração, publicar janela e critérios de retirada da versão antiga. |
| Documentação | Associar manual e referência às versões publicadas. Identificar de forma visível o conteúdo de desenvolvimento. |

Antes da publicação aberta, mantenedores definem licença, avisos de terceiros, responsáveis, política de contribuição e canal privado de segurança. Antes de empacotar binários nativos, revisar a compatibilidade de licenças e obrigações de distribuição de bibliotecas, fontes e fixtures incluídas. Antes de lançar cada família de pacotes, responsáveis pela integração confirmam propriedade dos nomes e registros, credenciais de menor privilégio, versões de toolchain e runtimes, e matriz de plataformas e arquiteturas. Linux, Windows e macOS são alvos do roadmap. A matriz publicada lista apenas combinações reproduzidas. Crates, wheels, npm, Maven, módulos Go, NuGet, arquivos C e imagens seguem a distribuição nativa descrita nos ADRs correspondentes.

Construir em CI com fontes, assets e dependências versionadas. Validar instalação a partir dos artefatos empacotados, incluindo carregamento nativo, exemplo mínimo e teste de erro. Para cada artefato de release, registrar hash, SBOM e proveniência. Assinar binários, bibliotecas e imagens de release. Identificar imagens pelo digest publicado. A publicação depende do pipeline e das identidades habilitadas. Manter os artefatos da última versão homologada. Para o serviço, testar atualização e rollback conservando a leitura de jobs existentes, e promover motor por template em modo sombra e canário conforme [qualidade](../../quality.md).

## Alternativas e consequências

Uma versão única para todos os pacotes facilitaria a identificação de um lote, com relançamentos desnecessários de clientes remotos. Versões por superfície exigem matriz e testes cruzados, mas permitem correções locais. Referência: [Semantic Versioning 2.0.0](https://semver.org/).
