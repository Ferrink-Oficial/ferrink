# M1.1 — Medição real da largura de texto

Objetivo: substituir a quebra baseada em contagem fixa de bytes por medição de avanços de glifos reais para o caminho nativo existente, preservando os limites explicitados na documentação. Não incorporar a heurística experimental de 50 caracteres como solução definitiva.

Critérios: texto usa largura disponível e métricas de fonte reproduzíveis; palavras e sequências que excedem a linha fazem progresso sem perda ou duplicação; casos de fronteira, caracteres largos e estreitos, espaços e texto acentuado têm testes; saída PDF é validada independentemente; documentar limitações da fonte, extração e Unicode. Não declarar M1 concluído ou suporte completo a shaping e Unicode. Manter compatibilidade do protocolo. Consultar docs/roadmap/m1-m3.md e docs/roadmap/validacao.md.
