# Esteira de desenvolvimento

A esteira executa **até três rodadas por tarefa** por padrão: cria branch e worktree isolados a partir do HEAD limpo, usa Codex para implementar, executa formatação, Clippy e testes Rust, e chama `agy` para revisão independente do diff staged. Preserva evidências e corrige achados e falhas de checks em novas rodadas e termina em `ready_for_integration` somente após checks e revisão sem achados. Não integra PR, não faz merge nem fecha milestones automaticamente; não há ainda fila, integração automática, benchmark de fidelidade completo ou operação distribuída. A existência da esteira não comprova as fundações.

## Pré-requisitos

Python 3 com `venv` e `pip`, Git, Rust e os CLIs oficiais `codex` e `agy` autenticados; confira modelos disponíveis com `agy models`. A revisão padrão usa `gemini-4-neon-medium`; `--high-impact` seleciona `gemini-4-neon-high`. Limites de assinatura e disponibilidade se aplicam. O checkout deve estar limpo; a tarefa deve estar acessível no caminho informado.

O usuário autorizou `--dangerously-skip-permissions` para o `agy`: essa opção permite comandos e alterações sem confirmação e **não isola a máquina**. A instrução textual de somente leitura não é uma proteção. Use ambiente controlado, com credenciais mínimas e sem arquivos sensíveis; isolar também rede e processos depende da infraestrutura externa. A esteira verifica alterações rastreadas e arquivos não ignorados, mas não consegue detectar todas as alterações externas, em arquivos ignorados, refs ou efeitos de rede. Os comandos Cargo executam build scripts, macros e testes do código gerado diretamente no ambiente, sem sandbox: aplique isolamento do sistema operacional ao ciclo inteiro antes de processar código não confiável. Artefatos podem conter código e logs privados.

## Executar

```bash
python3 tools/agents/run_m1.py --task tools/agents/tasks/m1/01-font-metrics.md
# Para revisão de alto impacto:
python3 tools/agents/run_m1.py --task tools/agents/tasks/m1/01-font-metrics.md --high-impact
```

O ciclo utiliza credenciais já existentes nos CLIs e inicia processos reais, consumindo cota e potencialmente recursos da máquina. Não use numa árvore com alterações não salvas. Para acompanhar uma execução longa é possível iniciá-la dentro de `tmux`; o tmux é opcional e não determina o estado da execução.

Cada execução grava `.automation-runs/<id>/result.json`, e cada rodada grava prompts, logs operacionais, `change.patch` e a resposta JSON e stderr do `agy`. Esses artefatos são locais e ignorados pelo Git. O worktree permanece em `~/.codex/worktrees/<id>/<repo>` e a branch em `automation/<id>`; não é removido automaticamente, para preservar evidências. O SHA-base, hash da tarefa, hash do diff, modelo e estado são registrados. A alteração é staged no worktree para permitir revisão reprodutível. Preserve e inspecione os arquivos antes de remover um worktree.

A execução cria um ambiente virtual local novo por rodada e instala as dependências de `requirements.txt` em cada rodada antes das verificações Python. Isso exige acesso às dependências; scripts de instalação também executam código e devem ficar sob o mesmo isolamento externo. Use `--max-rounds` para ajustar o limite (1 a 10; padrão 3).

## Estados e decisão

`environment_failed`, `implementation_failed`, `no_changes`, `no_progress`, `review_findings_remain`, `checks_failed`, `review_failed`, `review_incomplete`, `implementation_changed_worktree`, `environment_changed_worktree`, `review_changed_worktree`, `checks_changed_worktree`, `model_unavailable`, `unexpected_head_change` e `error` bloqueiam o ciclo. Revisão com status `SUCCESS` é rejeitada quando vazia, incompleta, bloqueada, com ações negadas, diagnóstico de negação ou hash observado diferente do diff. O parecer estruturado deve declarar veredito consistente, verificações e limitações. O hash de diff, o HEAD, a branch e o estado do checkout principal são conferidos após os checks e novamente após a revisão, inclusive quando esta falha; alterações unstaged e arquivos não ignorados também são verificadas. `ready_for_integration` indica que checks e revisão estruturada terminaram sem achados; isso **não garante correção completa nem integra alterações**. Um integrador deve verificar o parecer e as evidências, avaliar as limitações e executar outros gates necessários antes de integrar.

O primeiro backlog está em [tasks/m1/backlog.md](../tools/agents/tasks/m1/backlog.md). Cada tarefa precisa de critérios verificáveis e links ao roadmap; a tarefa inicial de métricas não permite substituir medição real por limite arbitrário de caracteres.

## Validação da esteira

```bash
python3 -m unittest discover -s tests -p test_automation.py -v
```

Os testes simulam os executores com Git e worktrees temporários; cobrem sucesso pendente de revisão, revisão vazia, permissão negada e alterações não autorizadas pelo revisor. Eles não substituem uma execução real completa com as contas autenticadas. CI executa esses testes como parte da suíte Python. Para o motor, é necessário ampliar os gates para validação estrutural/visual independente, Unicode e fontes incorporadas, conforme [fundamentos e texto](roadmap/foundations-invoice-pagination.md#fundamentos-e-texto).
