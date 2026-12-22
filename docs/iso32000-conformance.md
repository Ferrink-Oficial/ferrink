# Conformidade estrutural ISO 32000

[English](en/iso32000-conformance.md) · **Português (Brasil)** · [Español](es/iso32000-conformance.md)

Este guia descreve a validação do M7: um validador estrutural para a estrutura de arquivos PDF, sem dependências externas, implementado em `render-core` (`pdf_structure::validate_pdf_iso32000`), exposto pela fachada `ferrink` (`ferrink::validate_pdf_iso32000`) e pela CLI (`ferrink validate --iso32000`). Um relatório positivo significa que nenhuma verificação abaixo gerou achado de severidade de erro. Isso **não** estabelece conformidade completa com a ISO 32000 (a matriz cláusula a cláusula completa do Arlington PDF Model continua sendo trabalho futuro), nem conformidade PDF/A ou PDF/UA, nem a correção de operadores de fluxo de conteúdo e da semântica de layout.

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

## ISO 32000-1:2008 / ISO 32000-2:2020

A numeração vale para as duas edições. Os links apontam para correções do PDF 2.0. O limite de objetos e o suporte a criptografia são restrições da implementação. Os avisos de incorporação de fontes e mapeamento Unicode são informativos.

| Cláusulas | Diagnósticos |
|---|---|
| [7.5.2](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.2) | `missing-header`, `invalid-version`, `missing-binary-comment` |
| [7.5.5](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.5) | `missing-eof`, `missing-startxref`, `invalid-startxref`, `trailer-size-invalid`, `trailer-size-missing`, `trailer-size-mismatch`, `root-missing` |
| [7.5.4](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.4) | `xref-table-invalid`, `xref-offset` |
| [7.5.6](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.6), [7.5.8.4](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.8.4) | `xref-prev-cycle` |
| [7.5.8.2](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.8.2), [7.5.8.3](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.8.3), [7.5.8.4](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.8.4) | `xref-stream-invalid` |
| [7.5.7](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.7) | `object-stream-invalid` |
| [7.3.10](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.3.10), 7.5.3 | `object-parse-error`, `dangling-reference` |
| 7.3.8.1, [7.3.8.2](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.3.8.2) | `stream-eol-missing`, `stream-length-invalid`, `stream-length-mismatch` |
| 7.4.1–7.4.5 | `stream-decode-failed`, `unknown-filter` |
| [7.7.2](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.7.2) | `root-not-catalog`, `pages-missing` |
| [7.7.3.2](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.7.3.2), [7.7.3.3](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.7.3.3) | `page-tree-invalid`, `page-tree-cycle`, `pages-count-mismatch` |
| 9.6.2–9.6.4, 9.7.4, 9.7.6 | `font-subtype-invalid` |
| 9.7.6 | `descendant-font-missing` |
| 9.6.4 | `font-field-missing` |
| 9.6.2, 9.6.3, 9.7.4, 9.8.1 | `font-descriptor-missing`, `font-descriptor-missing-field` |
| 9.9 | `font-file-missing` |
| 9.10.3 | `tounicode-missing` |
| 8.6.2–8.6.6 | `colorspace-invalid` |
| [7.6](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.6) | `encrypted-unsupported` |
| [7.5.4](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.4), [7.5.8.3](https://pdf-issues.pdfa.org/32000-2-2020/clause07.html#H7.5.8.3) | `too-many-objects` |

Fluxos xref exigem valores diretos de `/Filter` e `/DecodeParms`. Arrays são pareados por posição e aceitam `null` para parâmetros padrão. Parâmetros indiretos geram `xref-stream-invalid` antes da decodificação (§7.5.8.2, [#246](https://github.com/pdf-association/pdf-issues/issues/246)). O validador rejeita referências aninhadas e exige inteiros para `/Predictor`, `/Colors`, `/BitsPerComponent`, `/Columns`.

### [Arlington PDF Model](https://github.com/pdf-association/arlington-pdf-model/tree/0983c7dd39f2c7ac82f43c1f492b62187a241384/tsv)

O gate aplica 32 entradas obrigatórias incondicionais de oito tabelas à saída PDF 1.7 com ambos os modelos. Verifica presença, tipos, restrições de referência, atributos herdados de páginas e valores selecionados. O JSON registra contagens de objetos por tabela. Remover `/MediaBox` ou `/Resources` deve causar falha. Chaves condicionais, outras tabelas, erratas não testadas e emissão PDF 2.0 ficam fora desta evidência.

## Limitações

- Este é um validador estrutural de triagem, não uma implementação do Arlington PDF Model nem um validador PDF/A, PDF/UA, Factur-X/ZUGFeRD ou PAdES; esses itens do roadmap seguem abertos.
- Operadores de fluxo de conteúdo, intenção de renderização, perfis ICC e semântica de layout não são interpretados.
- Filtros além de FlateDecode, ASCIIHexDecode, ASCII85Decode e RunLengthDecode não são decodificados (os fluxos ainda têm o comprimento conferido); o preditor TIFF é suportado apenas com 8 bits por componente.
- Fluxos decodificados são limitados (128 MiB cumulativos por fluxo, em toda a cadeia de filtros); exceder o limite é reportado como falha de decodificação, nunca aceito silenciosamente.

## Verificação independente de perfis

Com a CLI do veraPDF 1.30.4 no PATH, use um diretório de saída novo por execução. O exemplo sem tags é um controle negativo. Em 696ece8, falhou em duas regras de PDF/A-3b e cinco de PDF/UA-1. O comando retorna código diferente de zero em caso de falha ou erro de execução. Consulte report.json, XML e logs. Selecione um perfil com --profile 3b ou --profile ua1. Continuam pendentes a revisão especializada, os testes com tecnologia assistiva e a validação fiscal.

```bash
cargo run --locked -p ferrink-cli -- render tests/fixtures/profiles/basic.html -o basic.pdf --deterministic
python tests/profile_validation.py basic.pdf --output runs/profiles/basic
```
