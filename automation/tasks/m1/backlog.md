# Decomposição inicial de M1

Cada item precisa de issue e critérios completos antes da execução; a lista não substitui o marco. A ordenação indica dependências, não prazos.

1. **Métricas reais de texto:** `01-font-metrics.md`; medir glifos, quebra por largura, fronteiras e PDFs independentes.
2. **Entrada e erros:** API para bytes, encoding, opções e erros estruturados; fontes de erro e diagnóstico de recursos desconhecidos.
3. **Pipeline intermediário:** separar parsing, representação de estilos, layout, fragmentação, desenho e emissão com contratos e testes de integração.
4. **Seleção de fontes:** fontes fixadas, famílias, fallback, estilo e peso, licença e diagnóstico de glyph ausente.
5. **Unicode e shaping:** texto acentuado e combinações, ligaduras, mapeamento Unicode e casos negativos conforme o marco; bidi abrangente depende de M8.
6. **PDF e fontes:** incorporar fontes e ToUnicode; validar estrutura, páginas, extração e objetos com leitores independentes.
7. **Segurança e determinismo:** entrada autorizada, negar assets externos por padrão, limites, isolamento entre jobs e testes reproduzíveis.
8. **Gate integrado:** fixtures, referências, testes micro/macro e CI que validam o motor nativo; comprovar critérios e dependências em `docs/roadmap/m1-m3.md`.

Itens têm dependências cruzadas. Refinar a decomposição sem eliminar requisitos do M1; não considerar o marco concluído apenas pela existência desta lista.
