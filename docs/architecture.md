# Arquitetura do motor e do serviço

O repositório reúne o benchmark de referência e o workspace Rust. `render-core` define a chamada persistente de renderização e o tipo PDF. `pdf-worker` implementa o transporte, com um modo delegado e um protótipo nativo de texto simples. O protótipo ainda não suporta CSS nem os documentos do corpus. O motor nativo deve preservar esse protocolo e pode acrescentar entradas por bytes e um resolvedor de assets quando precisar operar sem acesso direto ao sistema de arquivos.

## Primeiro caminho nativo

1. Aceitar o subconjunto de HTML e CSS necessário para uma fatura, a tabela de 240 linhas e a tabela de 1.200 linhas. Registrar a cobertura por recurso, incluindo seleção CSS, estilos computados, configuração de página e herança de fontes.
2. Usar `html5ever` para HTML e `cssparser` para sintaxe CSS. Manter inicialmente o Pango e as fontes fixadas na referência para medir o efeito do layout e da paginação.
3. Separar estilos computados, caixas, fragmentos de página e operações de desenho. Medir linhas de tabelas com largura resolvida e reaproveitar o resultado durante a fragmentação. Preservar o estado da próxima linha, cabeçalhos, células que cruzam a quebra e as passagens exigidas por contadores globais.
4. Exercitar `krilla` como emissor PDF com fontes incorporadas, mapas de caracteres e links. Avaliar bibliotecas de SVG e texto em Rust quando a cobertura e o perfil justificarem.
5. Rodar o candidato pelo protocolo atual e medir o PDF completo. Instrumentar as etapas para localizar gastos com HTML/CSS, texto, layout, paginação e emissão.

O [benchmark inicial](../baseline/README.md) mede fatura, tabelas, imagens e carga mista. A fatura protege o caminho curto e a memória. As tabelas longas verificam se o novo algoritmo reduz o trabalho de paginação. Cada recurso novo precisa de um documento de referência e de um caso junto a uma quebra de página quando a fragmentação puder afetá-lo.

## Serviço no Azure

A API persiste HTML e assets imutáveis no Blob Storage e entrega o trabalho à fila. O contrato associa a versão do template a um motor homologado e à versão das fontes e dos assets. Workers Rust, WeasyPrint e Chromium podem compartilhar o contrato e o armazenamento. A fila pode separar classes curtas e longas quando a medição de ponta a ponta indicar contenção.

O worker salva o PDF com escrita condicional em uma chave por cliente e trabalho, registra a especificação imutável e confirma a mensagem após a publicação. Uma nova tentativa reutiliza o PDF existente apenas quando a especificação coincide. A função de compatibilidade precisa identificar recursos fora da cobertura e o contrato decide se outro motor pode ser usado. Para HTML recebido de clientes, o worker precisa impor limites de entrada, CPU, memória e tempo, além de resolver recursos dentro de um conjunto autorizado para o trabalho.

Para HTML/CSS homologado, o serviço pode promover Rust depois do gate de custo e fidelidade. WeasyPrint cobre os templates aprovados para CSS paginado. Chromium atende templates que exigem JavaScript ou a impressão do navegador. O modelo de execução pode escalar a zero no Container Apps, com identidade gerenciada para acesso ao Blob Storage e à fila.

[Protocolo do worker](worker-protocol.md) · [Gates e publicação](quality.md)
