# Resiliencia e Integración de Producción

[English](../en/resilience-production.md) · [Português (Brasil)](../resilience-production.md) · **Español**

Esta guía describe los controles del hito M6 de seguridad, aislamiento, límites, fuzzing continuo, protocolo de sesión, operación, modo binario determinista, redacción de privacidad por diseño y publicación implementados en `render-core`, `pdf-worker`, `ferrink-cli` y `bench/release.py`.

## Modelo de Amenazas y Aislamiento

- **Denegación por defecto de recursos externos:** `RenderOptions::default()` utiliza `DenyAllResolver`, bloqueando red (`http://`, `https://`, `ftp://`) y lecturas arbitrarias en disco.
- **Política de URL y SSRF (`render_core::security`):** `UrlSecurityPolicy` (`DenyAll` por defecto, o `RestrictedHttp`) bloquea loopback (`127.0.0.0/8`, `::1`), rangos privados RFC 1918, link-local y metadatos en la nube (`169.254.0.0/16`, `fe80::/10`), CGNAT (`100.64.0.0/10`), direcciones no especificadas/multicast/reservadas, IPv6 mapeado a IPv4 (`::ffff:0:0/96`), IPs numéricos ofuscados (decimal, hexadecimal, octal, forma corta), trucos de userinfo (`user@host`), degradación/exceso de redirecciones y DNS rebinding.
- **Archivos locales autorizados (`AuthorizedFileResolver`):** rechaza bytes nulos, barras invertidas, traversal codificado en porcentaje (`%2e`, `%2f`, `%5c`, `%00`), componentes `..`, autoridades remotas `file://host/...`, enlaces simbólicos que escapan de `base_dir` y archivos no regulares.
- **Aislamiento de caché por inquilino/trabajo:** configurar `RenderOptions.tenant_id` o llamar a `Engine::render_isolated` aísla `AssetCache` por trabajo/inquilino para que imágenes y fuentes decodificadas nunca se compartan entre inquilinos.
- **Sandbox del SO (`pdf-worker --sandbox`):** limpia el entorno (`env_clear()`), aísla un `TMPDIR` `0700` por trabajo, aplica `prlimit` (`--cpu`, `--as`, `--fsize`, `--nofile`, `--core=0`) y `setpriv --no-new-privs`, y habilita namespaces de red y montaje mediante `bwrap --unshare-net` (o respaldo `unshare -r -n`). Pase `--require-net-ns` para fallar cerrado si los namespaces de usuario sin privilegios no están disponibles en el kernel.

`--require-net-ns` exige aislamiento de red, no un namespace de montaje. El fallback `unshare` no aísla el sistema de archivos; el informe registra si se ejecutó la comprobación de montaje con `bwrap`. La entrada estándar del sandbox se limita a 32 MiB antes de iniciar el hijo; el plazo cubre tanto la lectura de la entrada como la ejecución del hijo.

## Límites de Recursos y Fuzzing Continuo

Cada renderizado aplica `RenderLimits` (`max_input_bytes`, `max_dom_nodes`, `max_dom_depth`, `max_css_bytes`, `max_pages`, `max_glyphs`, `max_pdf_bytes`, `max_resource_bytes`, `max_image_pixels`, `max_decoded_image_bytes`, `max_images`, `max_fonts`, `max_svg_nodes`, `max_table_cells` y `deadline_ms`), incluyendo límites de expansión `<use>` en SVG, tope de la cuadrícula de ocupación de tablas (`rows * columns <= max_table_cells`) y protección contra bombas de descompresión PNG/JPEG. `CancelToken` propaga cancelación cooperativa y fechas límite por las 8 etapas del pipeline, incluidos los bucles de diseño y paginación (`ErrorCode::Cancelled` y `ErrorCode::DeadlineExceeded`).

Las fechas límite externas de reloj de pared y los límites de memoria se aplican mediante `pdf-worker --sandbox --wall-timeout-ms N --memory-bytes N`, que termina (`SIGKILL`) y recolecta procesos colgados o sobrecargados sin perjudicar el siguiente trabajo.

El fuzzing continuo cubre 5 objetivos `cargo-fuzz` en [fuzz/](../../fuzz/README.md) (`fuzz_html_render`, `fuzz_css_styles`, `fuzz_svg_vector`, `fuzz_table_pagination` y `fuzz_asset_decoders`), corpus semilla versionados sin PII (`fuzz/corpus/`), regresiones minimizadas (`fuzz/regressions/` reproducidas en cada `cargo test --locked --workspace` mediante `crates/core/engine/tests/fuzz_regressions.rs`), archivos de integración OSS-Fuzz (`fuzz/oss-fuzz/`) y CI nightly programado/manual ([fuzz.yml](../../.github/workflows/fuzz.yml)).

## Protocolo de Sesión (`--session`) y Recuperación de Errores

El protocolo predeterminado del benchmark (solo longitud) permanece sin cambios para los consumidores actuales de benchmark. El protocolo de sesión persistente (`--session`, versión `1`) reemplaza la nomenclatura previa al lanzamiento `v2` y añade:

- Handshake versionado `hello` / `hello_ack` y comprobaciones `ping` / `pong`.
- Correlación por `job_id`, admitiendo `path` (absoluto) o `html_base64`, además de `deadline_ms`, `tenant_id`, `idempotency_key`, `deterministic` y `limits` acotados por el worker (incluido `max_table_cells`).
- Backpressure no bloqueante (`status: "rejected"`, `code: "overloaded"`, `retryable: true`) cuando `in_flight >= --max-in-flight`.
- Cancelación activa de trabajos (`{"type":"cancel","job_id":"..."}`).
- Aislamiento de errores por trabajo: entradas inválidas, funciones estrictas no soportadas o caídas del delegado devuelven errores estructurados `result` (`code`, `stage`, `message`, `retryable`) sin terminar el worker.

Consulte [worker-protocol.md](worker-protocol.md) para más detalles del framing.

## Operación: Observabilidad, Idempotencia y Publicación Atómica

- **Registros sanitizados y métricas (`pdf-worker --session --log-json --metrics-file PATH --metrics-prometheus-file PATH`):** emite registros JSON en `stderr` con `trace_id`, `span_id`, `job_id` y `tenant_hash`. `ferrink_worker::observability::sanitize_log_text` delega en `render_core::security::sanitize_for_log`, ocultando tokens `Bearer`, JWTs, cadenas de consulta, userinfo de URL, cargas `data:`, correos electrónicos, CPF, SSN, tarjetas válidas según Luhn y contenido HTML/XML. Las métricas se exportan en JSON y formato de texto Prometheus.
- **Publicación atómica, reintentos e idempotencia (`ferrink_worker::ops::JobStore`):** vincula `(tenant_id, idempotency_key)` a un `JobSpec` inmutable mediante SHA-256 usando archivos de bloqueo exclusivos (`create_new`), detección de bloqueos obsoletos con soporte para procesos zombi en Linux, limpieza de `.tmp` huérfanos, `sync_all()` y `rename()` atómico tanto para el artefacto PDF como para el manifiesto de confirmación `.json`. Las entregas duplicadas con igual `spec_hash` devuelven `IdempotentHit`; las especificaciones modificadas devuelven `IdempotencyConflict` con claves sanitizadas. Los fallos recuperables se reintentan hasta `--ops-max-attempts N`.

## Modo Binario Determinista y Privacidad por Diseño (LGPD/GDPR)

- **Modo determinista opcional (`RenderOptions::deterministic = true` / `--deterministic`):** elimina `/CreationDate` y `/ModDate` volátiles, normaliza `/Producer` y `/Creator` a `(Ferrink)` (conservando `/Title`, `/Author`, `/Subject`, `/Keywords` declarados en el documento), asigna nombres de recursos PDF (`F0..`, `Im0..`, `GS0..`) en orden canónico de claves `BTreeMap`, incrusta subconjuntos TrueType deterministas en Rust puro (`crates/core/engine/src/font_subset.rs`, prefijo ISO 32000-1 §9.6.4 `[A-Z]{6}+` derivado del SHA-256 de los bytes de la fuente y los GID retenidos) y deriva `/ID` del SHA-256 del cuerpo PDF.
- **Privacidad por diseño y ejecución offline por defecto:** cero acceso de red o telemetría por defecto; los errores/registros predeterminados del motor, la CLI y el worker redactan credenciales, URIs y PII común mediante `render_core::security::sanitize_for_log` y `sanitize_uri_for_log`.
- **Verificación multiplataforma:** [determinism.yml](../../.github/workflows/determinism.yml) compara digests SHA-256 de fixtures fijadas entre Linux (`ubuntu-24.04`), Windows (`windows-latest`), macOS (`macos-latest`) y WebAssembly (`wasm32-wasip1`). La ejecución [`51025106528`](https://github.com/Ferrink-Oficial/ferrink/actions/runs/51025106528) verificó digests SHA-256 idénticos en los 4 destinos; la fidelidad textual/estructural/visual se audita por separado en `tests/evidence/pilot-report.json`.

## Controles de Publicación, SLOs y Despliegue

- **SLOs congelados del piloto:** [release/slo-policy.json](../../release/slo-policy.json) fija la tasa mínima de PDF válido (`>= 0.995`), tasa máxima de error (`<= 0.005`), techos de p95 por clase, límites de recursos, pasos de canario (`10%`, `50%`, `100%`) y umbrales de rollback automático.
- **SBOM y procedencia (`python -m bench.release`):**
  - `generate-sbom`: genera un SBOM CycloneDX 1.5 JSON desde `Cargo.lock`, `requirements.txt`, `rust-toolchain.toml` y `deny.toml`.
  - `generate-manifest` / `verify-manifest`: vincula el SHA-256 del binario `pdf-worker`, SBOM, `Cargo.lock`, `deny.toml`, `slo-policy.json`, commit git y digest `rollback_target`, fallando cerrado ante cualquier discrepancia.
  - `rollout`: ejecuta un ejercicio auditado en sombra, canario y rollback automático con inyección de fallos contra subprocesos reales `pdf-worker --session`.
- **Piloto controlado del corpus real (`tools/validation/pilot.py`):** ejercita las 6 plantillas de `tests/corpus/real/catalog.json` más las 4 fixtures deterministas en sombra, canario (`10%`, `50%`, `100%`), rollback por inyección de fallos (con validación estructural de la recuperación), logs JSON sanitizados, métricas Prometheus/JSON, sondas de redacción PII, validación textual (`pypdf` strict + `pypdfium2`) y estructural (`ferrink validate --iso32000 --json` + `qpdf --check` obligatorio), y comparación visual WeasyPrint 70.0 150 DPI (`<= 0.05`, `delta=16`) en las 4 fixtures deterministas. Las comprobaciones completas del corpus real (visual, enlaces, marcadores, imágenes, SVG y metadatos) están en `tests/real_document_validation.py` (`tests/evidence/real-document-evals.json`).
- **Evidencia consolidada de M6 y alcance honesto:** `tests/evidence/resilience-verification.json`, `tests/evidence/pilot-report.json` y `tests/evidence/resilience-local.json` registran la ejecución CI de determinismo [`51025106528`](https://github.com/Ferrink-Oficial/ferrink/actions/runs/51025106528), la ejecución previa al PR `Checks` de resiliencia [`51025106473`](https://github.com/Ferrink-Oficial/ferrink/actions/runs/51025106473), la ejecución inicial de fuzzing [`50947471721`](https://github.com/Ferrink-Oficial/ferrink/actions/runs/50947471721) (corrección del pánico de límite UTF-8 en `data:`) y la ejecución 5/5 en verde posterior a la corrección [`51046253886`](https://github.com/Ferrink-Oficial/ferrink/actions/runs/51046253886), además de la corrección `nix::sys::signal::killpg` en `supervisor.rs` para `procps-ng 4.0.4` en Ubuntu 24.04. Los runners Ubuntu 24.04 hospedados en GitHub restringen namespaces de usuario sin privilegios mediante AppArmor, por lo que `--require-net-ns` permanece desactivado en CI mientras el aislamiento completo de red/montaje con `bwrap` se verifica localmente en `tests/evidence/resilience-local.json`; `qpdf` y `pypdfium2` están habilitados en `.github/workflows/checks.yml`.
- **Escenario opcional en Azure:** la validación del núcleo no depende de ningún proveedor; cuando exista entorno Azure, los workers se ejecutan en sandboxes efímeros sin credenciales, con escritura condicional e identidad administrada restringida según [ADR 003](architecture/003-service-and-sdks.md).

## Verificación

```bash
cargo test --locked --workspace
cargo build --locked --release -p ferrink-worker -p ferrink-cli
python3 tests/resilience_validation.py --output runs/m6/resilience-local.json --require-net-ns
python3 tools/validation/pilot.py --output /tmp/pilot-report.json
python3 tests/determinism_privacy_validation.py --mode verify-local --output runs/ci/determinism/report.json
```


El informe histórico `tests/evidence/pilot-report.json` permanece intacto. El nuevo piloto exige muestras de todas las clases de latencia y registra la fracción realmente muestreada. Con 10 documentos y un mínimo de 5, la etapa solicitada del 10% muestrea el 50%, sin representar tráfico real. `--baseline-worker` permite comparar otro binario local y usarlo para recuperación, con un manifiesto generado y verificado para cada binario. Hashes iguales indican un ejercicio con el mismo binario. Incluso hashes distintos no demuestran despliegue, tráfico, aislamiento de producción ni el gate completo de M6. Los manifiestos generados localmente no son atestaciones externas. Quedan pendientes la revisión humana y la evidencia de despliegue.

### Comparar dos compilaciones locales del worker

Use checkouts Linux limpios y de confianza. Cada compilación usa un directorio de destino vacío de Cargo. Guarde el SHA-256 impreso por separado del worker, el SBOM y el manifiesto. Mantenga ambos checkouts intactos hasta terminar la recuperación. Los binarios distintos requieren ambos conjuntos de archivos y hashes. El piloto verifica la política de SLO común, el commit y las dependencias de cada checkout y ejecuta copias privadas. El manifiesto del candidato apunta a la copia del baseline. La verificación es local y presupone un equipo de compilación de confianza. No hay firma ni atestación externa. Los archivos de dependencias son idénticos en este par, por lo que los SBOM generados por separado tienen el mismo hash.

```sh
work=$(mktemp -d)
git worktree add --detach "$work/old" 74e42cb43030b79a1889bac5e9df22619e2d7128
git worktree add --detach "$work/new" f541c16f649002ceb03e882cce4ab7ba4862177b
cargo build --locked --release --manifest-path "$work/new/Cargo.toml" -p ferrink-cli
old_pin=$(python tools/validation/pilot.py --build-checkout "$work/old" --build-output "$work/baseline")
new_pin=$(python tools/validation/pilot.py --build-checkout "$work/new" --build-output "$work/candidate")
python tools/validation/pilot.py --baseline-worker "$work/baseline/worker" \
  --baseline-build "$work/baseline" --baseline-build-sha256 "$old_pin" \
  --worker "$work/candidate/worker" --candidate-build "$work/candidate" \
  --candidate-build-sha256 "$new_pin" --cli "$work/new/target/release/ferrink" \
  --seed 42 --output "$work/report.json"
```

El piloto local pasó con salida idéntica en las 10 entradas. Las muestras fueron de 5, 5 y 10 documentos. Los 10 fallos inyectados activaron una reversión y el baseline recuperó 10 PDF estructuralmente válidos. El gate de despliegue sigue en falso. La evidencia procede de un equipo compartido y no cubre el gate dedicado de M5.

`tests/evidence/pilot-report-two-builds.json` · Debian 13 x86_64 · 2 vCPU · Rust 1.91.1 · Python 3.12.14 · qpdf 12.2.0 · WeasyPrint 70.0

Reproducción local registrada en `tests/evidence/pilot-report-stratified.json`: `python tools/validation/pilot.py --worker target/debug/pdf-worker --cli target/debug/ferrink --output tests/evidence/pilot-report-stratified.json`. En esta ejecución faltó `qpdf` y el resultado general falló.

El manifiesto local del candidato incluye el hash de la copia del baseline usada para recuperación. El piloto verifica el vínculo, el manifiesto y el candidato antes y después de la recuperación. Esta comprobación no autentica el origen del binario anterior.
