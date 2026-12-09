# ADR 005 · Documentação, evidências e ordem de entrega

[English](../../en/architecture/005-documentation-and-evidence.md) · **Português (Brasil)** · [Español](../../es/architecture/005-documentation-and-evidence.md)

**Estado:** processo alvo, construído junto com cada funcionalidade.

## Decisão

Manter Markdown no monorepo. O inglês é a fonte editorial e o idioma padrão do código, ferramentas e materiais de contribuição. A documentação é publicada também em português brasileiro e espanhol. Manter as três versões no mesmo PR quando uma mudança afetar o conteúdo. Preservar a língua original em fixtures e artefatos históricos de medição.

Construir o portal estático com Docusaurus no monorepo. Usar os recursos de internacionalização, navegação e versões do gerador. Começar com uma edição de desenvolvimento e manter um snapshot por linha de release suportada após a primeira publicação. Usar GitHub Actions para compilar as três localidades. Hospedar o resultado estático no GitHub Pages quando o repositório público e o ambiente de publicação estiverem habilitados. O serviço de renderização tem implantação independente.

Manter a estrutura legível no GitHub em `docs/en/`, `docs/` (e `docs/pt-BR/`) e `docs/es/`, acompanhada em `docs/TRANSLATIONS.md`. A compilação do site prepara as páginas com IDs de documento iguais no diretório padrão e em `i18n/<locale>/docusaurus-plugin-content-docs/current/`. Remover das páginas preparadas a linha de links de idioma do repositório e usar o seletor do portal. Preservar os links internos por idioma e deixar o Docusaurus resolvê-los em cada snapshot de versão.

Gerar a referência Rust com `rustdoc` e a referência HTTP com o OpenAPI da versão. Publicar as duas referências junto do manual correspondente. Cada release publica o pacote de referências e seus hashes com os artefatos da versão. Cada implantação no Pages monta as versões suportadas a partir desses pacotes e falha se faltar uma entrada do manifesto ou se o hash divergir. Guias dos SDKs usam exemplos dos próprios pacotes e os executam em CI. A busca do portal precisa distinguir versões e localidades. Escolher e verificar o índice de busca ao implementar o portal.

| Seção | Conteúdo |
|---|---|
| Primeiros passos | Instalação por interface, PDF mínimo, requisitos e limitações da versão |
| Guias | Documentos paginados, fontes, recursos, diagnósticos, perfis e exemplos executáveis |
| Referência | Tipos, formatos, erros, propriedade de memória, concorrência, versões e plataforma suportada |
| Operação e contribuição | Protocolo, configuração, migração, segurança, observabilidade, arquitetura, roadmap e reprodução de evidências |

Cada mudança de comportamento público atualiza, conforme aplicável, referências, guia, exemplos, changelog e matriz de cobertura no mesmo PR. Marcar páginas e interfaces futuras como planejadas. Os exemplos de recursos publicados geram PDF em ambiente limpo. CI verifica links, construção, referência, execução e resultado. Incluir teste negativo do gate e avaliação de acessibilidade conforme [documentação e experiência](../../roadmap/documentation-experience.md).

## Sequência de implementação e aceitação

| Marco | Entrega e evidência |
|---|---|
| [Fundamentos, fatura e paginação](../../roadmap/foundations-invoice-pagination.md) | Evoluir texto, layout, fatura e tabelas longas pelo caminho nativo. Testar etapas e casos positivos, negativos, fronteiras e regressões de paginação. Validar estrutura, texto e raster com leitores independentes. |
| [documentos e desempenho](../../roadmap/documents-performance-production-pdf.md) | Ampliar recursos de documentos e medir candidatos com fidelidade demonstrada. Preservar falhas nos denominadores e usar ambiente dedicado para o gate de custo e latência. |
| [resiliência e produção](../../roadmap/documents-performance-production-pdf.md#resiliência-e-produção) | Incorporar limites desde as fundações. Homologar isolamento, recursos bloqueados, protocolo, operação, estado de jobs e recuperação sob falhas. |
| [perfis PDF–publicação avançada](../../roadmap.md#marcos-e-especificações-detalhadas) | Validar perfis PDF, plataforma web e publicação avançada conforme suas matrizes. Incluir runtime e readiness de impressão de compatibilidade web, além das interações com fragmentação e semântica PDF. |
| [escala distribuída e evolução](../../roadmap/web-publishing-ecosystem.md#escala-distribuída-e-evolução) | Validar portabilidade, ABI, bindings, SDKs e upgrades. Rodar as mesmas fixtures após instalação em ambientes limpos e incluir erros, concorrência e ownership. Exercitar carga aberta, duplicatas, perda de concessão, cancelamento concorrente e recuperação. |
| [documentação e experiência](../../roadmap/documentation-experience.md) | Entregar documentação com cada interface. O fechamento de escala distribuída e evolução exige a conclusão de documentação e experiência. |

A tabela agrupa entregas por dependência técnica. A fixture integral de tipografia de recursos para documentos reais depende de bidi em compatibilidade web, e a população JavaScript de desempenho e escala depende do runtime de compatibilidade web. perfis PDF até documentação podem avançar em paralelo quando suas dependências estiverem disponíveis.

Cada matriz declara versões, configuração, casos e evidências. Os [critérios do roadmap](../../roadmap/validation.md) regem fidelidade, desempenho e conclusão. O [benchmark](../../benchmark.md) e os [gates atuais](../../quality.md) continuam descrevendo a infraestrutura já disponível.

## Alternativas e consequências

Manter um portal em repositório próprio permitiria publicação independente, com risco de divergência entre exemplos e código. Gerar o site da mesma revisão dos componentes facilita a revisão conjunta. O Playwright usa Docusaurus para organizar guias de SDK por linguagem, e o React Native usa versões de documentação por release. Hugo com Docsy atende portais multilíngues como Kubernetes. Starlight oferece internacionalização e usa extensões para versionamento. Docusaurus reúne as duas capacidades necessárias ao projeto, com custo de manutenção dos snapshots e das traduções.

Referências: [Docusaurus — internacionalização](https://docusaurus.io/docs/i18n/introduction), [versionamento](https://docusaurus.io/docs/versioning), [GitHub Pages com Actions](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages), [Playwright](https://github.com/microsoft/playwright.dev/blob/main/README.md), [React Native](https://github.com/react/react-native-website/blob/main/README.md), [Kubernetes](https://github.com/kubernetes/website), [Starlight](https://starlight.astro.build/resources/plugins/).
