# Conformidade estrutural ISO 32000

[English](en/iso32000-conformance.md) · **Português (Brasil)** · [Español](es/iso32000-conformance.md)

Este guia descreve a primeira etapa do M7: um validador estrutural para a estrutura de arquivos PDF, sem dependências externas, implementado em `render-core` (`pdf_structure::validate_pdf_iso32000`), exposto pela fachada `ferrink` (`ferrink::validate_pdf_iso32000`) e pela CLI (`ferrink validate --iso32000`). Um relatório positivo significa que nenhuma verificação abaixo gerou achado de severidade de erro. Isso **não** estabelece conformidade completa com a ISO 32000 (a matriz cláusula a cláusula completa do Arlington PDF Model continua sendo trabalho futuro), nem conformidade PDF/A ou PDF/UA, nem a correção de operadores de fluxo de conteúdo e da semântica de layout.

## Uso

```bash
cargo run --locked -p ferrink-cli -- validate output.pdf --iso32000 --json
cargo build --locked --release -p ferrink-cli
python tests/iso32000_validation.py --output runs/iso32000/report.json --require-qpdf
```

O gate macro renderiza fixtures do corpus com o mecanismo nativo, valida-os com este validador, confere-os com `qpdf --check` (exigido com `--require-qpdf`; caso contrário, registrado como `not_executed`) e com os leitores independentes `pypdf` e PDFium (`pypdfium2`), e verifica que cópias mutadas (arquivo truncado, offset de xref incorreto, `/Length` de fluxo incorreto, `/Root` pendente) são detectadas com os códigos de achado esperados. Um documento construído manualmente com fluxo xref FlateDecode usando preditores PNG também é validado.

## Verificações

| Área | Códigos de achado | Observações |
|---|---|---|
| Cabeçalho do arquivo | `missing-header`, `invalid-version`, `missing-eof`, `missing-binary-comment` | A ausência do comentário binário é um aviso. |
| Tabelas de referência cruzada | `xref-table-invalid`, `xref-offset`, `invalid-startxref`, `missing-startxref`, `xref-prev-cycle`, `trailer-size-mismatch`, `too-many-objects` | Tabelas clássicas, incluindo cadeias `/Prev` e `/XRefStm` híbrido. |
| Fluxos de referência cruzada | `xref-stream-invalid` | `/W`, `/Index`, comprimento decodificado das entradas; FlateDecode com preditores PNG/TIFF e ASCIIHex/ASCII85/RunLength suportados. |
| Fluxos de objetos | `object-stream-invalid` | Consistência de `/N` e `/First`, pares do cabeçalho e índices de objetos comprimidos. |
| Objetos indiretos e referências | `object-parse-error`, `dangling-reference` | Referências dentro de objetos que não resolvem são avisos (a ISO 32000 trata objetos indefinidos como null); referências pendentes no trailer, como `/Root`, são erros. |
| Fluxos | `stream-length-invalid`, `stream-length-mismatch`, `stream-decode-failed`, `unknown-filter`, `stream-eol-missing` | `/Length` é a autoridade para o limite dos dados; o EOL separador antes de `endstream` não é dado. A integridade do FlateDecode é verificada dentro de um limite de tamanho decodificado. Nomes de filtro desconhecidos são avisos. |
| Trailer e catálogo | `root-missing`, `root-not-catalog`, `trailer-size-missing`, `trailer-size-invalid`, `encrypted-unsupported` | Documentos cifrados são reportados, não decifrados. |
| Árvore de páginas | `pages-missing`, `page-tree-invalid`, `page-tree-cycle`, `pages-count-mismatch` | O `/Count` de cada nó `/Pages` é comparado ao total de folhas de sua subárvore. |
| Fontes | `font-subtype-invalid`, `descendant-font-missing`, `font-descriptor-missing`, `font-descriptor-missing-field`, `font-file-missing`, `font-field-missing`, `tounicode-missing` | Programas incorporados ausentes são avisos para todos os subtipos (fontes não incorporadas são legais na ISO 32000); ausência de `/ToUnicode` também é um aviso. |
| Espaços de cor | `colorspace-invalid` | Nomes e famílias em array são conferidos com as famílias de espaços de cor da ISO 32000, incluindo dicionários de recursos. |

## Limitações

- Este é um validador estrutural de triagem, não uma implementação do Arlington PDF Model nem um validador PDF/A, PDF/UA, Factur-X/ZUGFeRD ou PAdES; esses itens do roadmap seguem abertos.
- Operadores de fluxo de conteúdo, intenção de renderização, perfis ICC e semântica de layout não são interpretados.
- Filtros além de FlateDecode, ASCIIHexDecode, ASCII85Decode e RunLengthDecode não são decodificados (os fluxos ainda têm o comprimento conferido); o preditor TIFF é suportado apenas com 8 bits por componente.
- Referências `/DecodeParms` dentro de dicionários de fluxos xref não são resolvidas (dicionários diretos são suportados); referências `/Length` de fluxos são resolvidas por meio dos objetos materializados.
- Fluxos decodificados são limitados (128 MiB cumulativos por fluxo, em toda a cadeia de filtros); exceder o limite é reportado como falha de decodificação, nunca aceito silenciosamente.
