# Pipeline de desarrollo para M1

La primera versión ejecuta **un ciclo por tarea**: crea una rama y un worktree aislados desde un HEAD limpio, usa Codex para implementar, ejecuta formato, Clippy y pruebas Rust, y pide a `agy` una revisión independiente del diff preparado. Conserva evidencias y termina en `review_required` para que un integrador examine los hallazgos. No integra PR, no hace merge ni cierra hitos automáticamente; todavía no hay cola, reintentos, adjudicación automática, benchmark de fidelidad nativa ni operación distribuida. La existencia del pipeline no demuestra que M1 esté completo.

## Requisitos

Python 3, Git, Rust y los CLI oficiales `codex` y `agy` autenticados; compruebe los modelos con `agy models`. La revisión usa por defecto `gemini-4-neon-medium`; `--high-impact` selecciona `gemini-4-neon-high`. Se aplican los límites y la disponibilidad de las suscripciones. El checkout debe estar limpio y el archivo de tarea debe ser accesible.

El usuario autorizó `--dangerously-skip-permissions` para `agy`: permite comandos y cambios sin confirmación y **no aísla la máquina**. Una instrucción textual de solo lectura no es una barrera de seguridad. Use un entorno controlado, credenciales mínimas y ningún archivo sensible; aislar también red y procesos requiere infraestructura externa. El pipeline comprueba cambios rastreados y archivos no ignorados, pero no detecta todos los cambios externos, archivos ignorados, refs ni efectos de red. Los comandos Cargo ejecutan scripts de build, macros y pruebas del código generado directamente, sin sandbox: aísle todo el ciclo a nivel de sistema operativo antes de procesar código no confiable. Los artefactos pueden contener código y logs privados.

## Ejecutar

```bash
python3 automation/run_m1.py --task automation/tasks/m1/01-font-metrics.md
# Para una revisión de alto impacto:
python3 automation/run_m1.py --task automation/tasks/m1/01-font-metrics.md --high-impact
```

El ciclo usa las credenciales existentes en los CLI e inicia procesos reales, consumiendo cuota y recursos de la máquina. No lo use en un árbol con cambios sin guardar. Para observar una ejecución larga se puede iniciar en `tmux`; tmux es opcional y no determina el estado de la ejecución.

Cada ejecución guarda `.automation-runs/<id>/result.json`, prompts, logs, `change.patch`, la respuesta JSON y stderr de `agy`. Estos artefactos son locales y Git los ignora. El worktree permanece en `~/.codex/worktrees/<id>/<repo>` y la rama en `automation/<id>`; no se eliminan automáticamente para conservar evidencias. Se registran el SHA base, hashes de la tarea y del diff, modelo y estado. El cambio queda preparado en el worktree para una revisión reproducible. Conserve e inspeccione los archivos antes de eliminar un worktree.

## Estados y decisión

`implementation_failed`, `no_changes`, `checks_failed`, `review_failed`, `review_changed_worktree`, `checks_changed_worktree`, `model_unavailable`, `unexpected_head_change` y `error` bloquean el ciclo. Una revisión `SUCCESS` se rechaza si está vacía, tiene acciones denegadas o diagnósticos de denegación. Se comprueban hash del diff, HEAD, rama y estado del checkout principal después de los checks y de nuevo después de la revisión, incluso si esta falla; también se comprueban cambios sin preparar y archivos no ignorados. `review_required` solo indica que terminaron el proceso y los checks mínimos: el informe puede contener problemas graves y **no es una aprobación**. Un integrador debe examinar el texto, resolver hallazgos, repetir los gates pertinentes y obtener una nueva revisión del diff final antes de integrar.

El backlog inicial está en [tasks/m1/backlog.md](../../automation/tasks/m1/backlog.md). Cada tarea necesita criterios verificables y enlaces al roadmap; la tarea inicial de métricas no permite sustituir la medición real por un límite arbitrario de caracteres.

## Validación del pipeline

```bash
python3 -m unittest discover -s tests -p test_automation.py -v
```

Las pruebas simulan los ejecutores con repositorios Git y worktrees temporales; cubren éxito pendiente de revisión, revisión vacía, permisos denegados y cambios no autorizados por el revisor. No sustituyen una ejecución real completa con cuentas autenticadas. La CI ejecuta estas pruebas en la suite Python. Los gates del motor deben ampliarse a validación estructural/visual independiente, Unicode y fuentes incrustadas, según [M1](../roadmap/m1-m3.md#m1--fundamentos-e-texto) (portugués).
