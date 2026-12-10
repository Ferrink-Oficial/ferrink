# Pipeline de desarrollo

El pipeline ejecuta **hasta tres rondas por tarea** por defecto: crea una rama y un worktree aislados desde un HEAD limpio, usa Codex para implementar, ejecuta formato, Clippy y pruebas Rust, y pide a `agy` una revisión independiente del diff preparado. Conserva evidencias, corrige hallazgos y fallos de checks en nuevas rondas y termina en `ready_for_integration` solo después de checks y revisión estructurada sin hallazgos. No integra PR, no hace merge ni cierra hitos automáticamente; todavía no hay cola, integración automática, benchmark completo de fidelidad nativa ni operación distribuida. La existencia del pipeline no demuestra que los fundamentos estén completos.

## Requisitos

Python 3 con `venv` y `pip`, Git, Rust y los CLI oficiales `codex` y `agy` autenticados; compruebe los modelos con `agy models`. La revisión usa por defecto `gemini-4-neon-medium`; `--high-impact` selecciona `gemini-4-neon-high`. Se aplican los límites y la disponibilidad de las suscripciones. El checkout debe estar limpio y el archivo de tarea debe ser accesible.

El usuario autorizó `--dangerously-skip-permissions` para `agy`: permite comandos y cambios sin confirmación y **no aísla la máquina**. Una instrucción textual de solo lectura no es una barrera de seguridad. Use un entorno controlado, credenciales mínimas y ningún archivo sensible; aislar también red y procesos requiere infraestructura externa. El pipeline comprueba cambios rastreados y archivos no ignorados, pero no detecta todos los cambios externos, archivos ignorados, refs ni efectos de red. Los comandos Cargo ejecutan scripts de build, macros y pruebas del código generado directamente, sin sandbox: aísle todo el ciclo a nivel de sistema operativo antes de procesar código no confiable. Los artefactos pueden contener código y logs privados.

## Ejecutar

```bash
python3 tools/agents/run_m1.py --task tools/agents/tasks/m1/01-font-metrics.md
# Para una revisión de alto impacto:
python3 tools/agents/run_m1.py --task tools/agents/tasks/m1/01-font-metrics.md --high-impact
```

El ciclo usa las credenciales existentes en los CLI e inicia procesos reales, consumiendo cuota y recursos de la máquina. No lo use en un árbol con cambios sin guardar. Para observar una ejecución larga se puede iniciar en `tmux`; tmux es opcional y no determina el estado de la ejecución.

Cada ejecución guarda `.automation-runs/<id>/result.json`; cada ronda conserva prompts, logs, `change.patch`, respuesta JSON y stderr de `agy`. Estos artefactos son locales y Git los ignora. El worktree permanece en `~/.codex/worktrees/<id>/<repo>` y la rama en `automation/<id>`; no se eliminan automáticamente para conservar evidencias. Se registran el SHA base, hashes de la tarea y del diff, modelo y estado. El cambio queda preparado en el worktree para una revisión reproducible. Conserve e inspeccione los archivos antes de eliminar un worktree.

La ejecución crea un entorno virtual local nuevo por ronda e instala las dependencias de `requirements.txt` en cada ronda antes de las pruebas Python. Esto requiere acceso a las dependencias; los scripts de instalación también ejecutan código y deben usar el mismo aislamiento externo. Use `--max-rounds` para ajustar el límite (1 a 10; valor por defecto 3).

## Estados y decisión

`environment_failed`, `implementation_failed`, `no_changes`, `no_progress`, `review_findings_remain`, `checks_failed`, `review_failed`, `review_incomplete`, `implementation_changed_worktree`, `environment_changed_worktree`, `review_changed_worktree`, `checks_changed_worktree`, `model_unavailable`, `unexpected_head_change` y `error` bloquean el ciclo. Una revisión `SUCCESS` se rechaza si está vacía, incompleta, bloqueada, tiene acciones denegadas o diagnósticos de denegación, o informa un hash distinto del diff. El informe estructurado debe declarar un veredicto coherente, verificaciones y limitaciones. Se comprueban hash del diff, HEAD, rama y estado del checkout principal después de los checks y de nuevo después de la revisión, incluso si esta falla; también se comprueban cambios sin preparar y archivos no ignorados. `ready_for_integration` indica que terminaron los checks y la revisión estructurada sin hallazgos; **no garantiza corrección completa ni integra cambios**. Un integrador debe examinar el informe y las evidencias, evaluar las limitaciones y ejecutar los demás gates necesarios antes de integrar.

El backlog inicial está en [tasks/m1/backlog.md](../../tools/agents/tasks/m1/backlog.md). Cada tarea necesita criterios verificables y enlaces al roadmap; la tarea inicial de métricas no permite sustituir la medición real por un límite arbitrario de caracteres.

## Validación del pipeline

```bash
python3 -m unittest discover -s tests -p test_automation.py -v
```

Las pruebas simulan los ejecutores con repositorios Git y worktrees temporales; cubren éxito pendiente de revisión, revisión vacía, permisos denegados y cambios no autorizados por el revisor. No sustituyen una ejecución real completa con cuentas autenticadas. La CI ejecuta estas pruebas en la suite Python. Los gates del motor deben ampliarse a validación estructural/visual independiente, Unicode y fuentes incrustadas, según [fundamentos y texto](roadmap/foundations-invoice-pagination.md#fundamentos-y-texto).
