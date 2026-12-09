# Registro de alterações

## Não lançado

- Repete cabeçalhos de tabela e divide linhas altas do corpo entre linhas de texto das células. Informa erro de recurso não suportado quando o cabeçalho ou uma linha de texto indivisível não cabe.
- Blocos e limites entre linhas do corpo aceitam `break-before` e `break-after` com `page`, `avoid` ou `avoid-page`. Blocos e tabelas aceitam `break-inside: avoid`. Também são aceitos os aliases legados `page-break-*` e um único combinador de irmãos adjacentes (`A + B`).
- A biblioteca Rust oferece `Engine::render_profiled` para medir as etapas e o processamento de texto do documento. O argumento `measurement_cache` ativa ou desativa, para comparação, o cache de largura limitado a cada renderização. Renderizações normais usam o cache.
