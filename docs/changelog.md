# Registro de alterações

## Não lançado

- Adiciona rastreamento `--fallback-engine`/`--fallback-candidate`, contabilização `started_unknown` em timeout/encerramento de worker, metadados de auditoria completa (`mode`, `sampling_rule`) e indexação SHA-256 de evidências com `python -m pdfbench archive`.
- Adiciona tempos opcionais das etapas nativas por trabalho ao protocolo do worker e ao benchmark.
- Adiciona carga aberta com semente, auditoria de PDF com dois leitores e comparação pareada de custo e latência para M5.
- Adiciona os recursos de documentos reais: imagens PNG/JPEG (canal alfa `/SMask`), cache endereçado por conteúdo (`AssetCache`), `@font-face` e resolução relativa de folhas de estilo/assets via `AuthorizedFileResolver::with_directory` (`pdf-worker --native --allow-asset-dir DIR`), mantendo `DenyAllResolver` como padrão.
- Implementa renderização SVG vetorial para `<svg>` inline e arquivos SVG externos (`rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, transformações, `clipPath`, `linearGradient`/`radialGradient`, `<use>`, `text`/`tspan`).
- Implementa layout e seletores para documentos longos: `orphans`/`widows`, `display: inline-block`, multicolunas (`column-count`/`column-width`/`column-gap`/`column-rule`), listas (`ul`/`ol`/`li`/`dl`), `caption`, `border-spacing`, `colspan`/`rowspan` por seção, combinadores CSS (` `, `>`, `+`, `~`), seletores de atributo e estruturais, `text-align: justify`, `border-radius`, bordas `dashed`/`dotted`/`double` e `opacity`.
- Implementa anotações de link PDF internas (`#id` via `/Dest`) e externas (`https://`/`http://`/`mailto:` via `/URI`), marcadores `/Outlines` hierárquicos por cabeçalhos, metadados `/Info` (`subject`, `keywords`, `author`) e itálico oblíquo sintético (`-12 deg`) na ausência de face itálica nativa.
- Adiciona o catálogo versionado de documentos reais (`corpus/real/catalog.json`), gate congelado de validação (`tests/real_document_validation.py` + `tests/real_document_thresholds.json`), integração no CI, atualização de `coverage_matrix()` e matriz de conformidade nos três idiomas (`docs/compatibility.md`). Textos árabes RTL seguem rejeitados no modo estrito com `bidi-rtl-unsupported` até o suporte bidi de compatibilidade web.
- Repete cabeçalhos de tabela e divide linhas altas do corpo entre linhas de texto das células. Informa erro de recurso não suportado quando o cabeçalho ou uma linha de texto indivisível não cabe.
- Blocos e limites entre linhas do corpo aceitam `break-before` e `break-after` com `page`, `avoid` ou `avoid-page`. Blocos e tabelas aceitam `break-inside: avoid`. Também são aceitos os aliases legados `page-break-*` e um único combinador de irmãos adjacentes (`A + B`).
- A biblioteca Rust oferece `Engine::render_profiled` para medir as etapas e o processamento de texto do documento. O argumento `measurement_cache` ativa ou desativa, para comparação, o cache de largura limitado a cada renderização. Renderizações normais usam o cache.
