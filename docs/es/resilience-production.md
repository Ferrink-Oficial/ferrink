# Resiliencia e Integración de Producción

[English](../en/resilience-production.md) · [Português (Brasil)](../resilience-production.md) · **Español**

Esta guía describe los controles del hito M6 de seguridad, aislamiento, límites, Protocolo v2, operación y publicación implementados en `render-core`, `pdf-worker` y `bench/release.py`.

## Modelo de Amenazas y Aislamiento

- **Denegación por defecto de recursos externos:** `RenderOptions::default()` utiliza `DenyAllResolver`, bloqueando red (`http://`, `https://`, `ftp://`) y lecturas arbitrarias en disco.
- **Política de URL y SSRF (`render_core::security`):** `UrlSecurityPolicy` (`DenyAll` por defecto, o `RestrictedHttp`) bloquea loopback (`127.0.0.0/8`, `::1`), rangos privados RFC 1918, link-local y metadatos en la nube (`169.254.0.0/16`, `fe80::/10`), CGNAT (`100.64.0.0/10`), direcciones no especificadas/multicast/reservadas, IPv6 mapeado a IPv4 (`::ffff:0:0/96`), IPs numéricos ofuscados (decimal, hexadecimal, octal, forma corta), trucos de userinfo (`user@host`), degradación/exceso de redirecciones y DNS rebinding.
- **Archivos locales autorizados (`AuthorizedFileResolver`):** rechaza bytes nulos, barras invertidas, traversal codificado en porcentaje (`%2e`, `%2f`, `%5c`, `%00`), componentes `..`, autoridades remotas `file://host/...`, enlaces simbólicos que escapan de `base_dir` y archivos no regulares.
- **Aislamiento de caché por inquilino/trabajo:** configurar `RenderOptions.tenant_id` o llamar a `Engine::render_isolated` aísla `AssetCache` por trabajo/inquilino para que imágenes y fuentes decodificadas nunca se compartan entre inquilinos.
- **Sandbox del SO (`pdf-worker --sandbox`):** limpia el entorno (`env_clear()`), aísla un `TMPDIR` `0700` por trabajo, aplica `prlimit` (`--cpu`, `--as`, `--fsize`, `--nofile`, `--core=0`) y `setpriv --no-new-privs`, y habilita namespaces de red y montaje mediante `bwrap --unshare-net` (o respaldo `unshare -r -n`). Pase `--require-net-ns` para fallar cerrado si los namespaces de usuario sin privilegios no están disponibles en el kernel.

`--require-net-ns` exige aislamiento de red, no un namespace de montaje. El fallback `unshare` no aísla el sistema de archivos; el informe registra si se ejecutó la comprobación de montaje con `bwrap`. La entrada estándar del sandbox se limita a 32 MiB antes de iniciar el hijo; el plazo cubre tanto la lectura de la entrada como la ejecución del hijo.

## Límites de Recursos y Cancelación Cooperativa

Cada renderizado aplica `RenderLimits` (`max_input_bytes`, `max_dom_nodes`, `max_dom_depth`, `max_css_bytes`, `max_pages`, `max_glyphs`, `max_pdf_bytes`, `max_resource_bytes`, `max_image_pixels`, `max_decoded_image_bytes`, `max_images`, `max_fonts`, `max_svg_nodes` y `deadline_ms`), incluyendo límites de expansión `<use>` en SVG y protección contra bombas de descompresión PNG. `CancelToken` propaga cancelación cooperativa y fechas límite por las 8 etapas del pipeline (`ErrorCode::Cancelled` y `ErrorCode::DeadlineExceeded`).

Las fechas límite externas de reloj de pared se aplican mediante `pdf-worker --sandbox --wall-timeout-ms N`, que termina (`SIGKILL`) y recolecta procesos colgados o sobrecargados sin perjudicar el siguiente trabajo.

## Protocolo v2 y Recuperación de Errores

El Protocolo v1 (`--protocol v1`, por defecto) permanece sin cambios para los consumidores actuales de benchmark. El Protocolo v2 (`--protocol v2`) añade:

- Handshake versionado `hello` / `hello_ack` y comprobaciones `ping` / `pong`.
- Correlación por `job_id`, admitiendo `path` (absoluto) o `html_base64`, además de `deadline_ms`, `tenant_id`, `idempotency_key` y `limits` acotados por el worker.
- Backpressure no bloqueante (`status: "rejected"`, `code: "overloaded"`, `retryable: true`) cuando `in_flight >= --max-in-flight`.
- Cancelación activa de trabajos (`{"type":"cancel","job_id":"..."}`).
- Aislamiento de errores por trabajo: entradas inválidas, funciones estrictas no soportadas o caídas del delegado devuelven errores estructurados `result` (`code`, `stage`, `message`, `retryable`) sin terminar el worker.

Consulte [worker-protocol.md](worker-protocol.md) para más detalles del framing.

## Operación: Observabilidad, Idempotencia y Publicación Atómica

- **Registros sanitizados y métricas (`pdf-worker --log-json --metrics-file PATH`):** emite registros JSON en `stderr` con `trace_id`, `span_id`, `job_id` y `tenant_hash`. `sanitize_log_text` oculta tokens `Bearer`, cadenas de consulta, credenciales y contenido HTML/XML. Las métricas se exportan en JSON y formato de texto Prometheus.
- **Publicación atómica e idempotencia (`ferrink_worker::ops::JobStore`):** vincula `(tenant_id, idempotency_key)` a un `JobSpec` inmutable mediante SHA-256 usando archivos de bloqueo exclusivos (`create_new`), `sync_all()` y `rename()` atómico tanto para el artefacto PDF como para el manifiesto de confirmación `.json`. Las entregas duplicadas con igual `spec_hash` devuelven `IdempotentHit`; las especificaciones modificadas devuelven `IdempotencyConflict`. Los fallos recuperables se reintentan hasta `max_attempts`.

## Controles de Publicación, SLOs y Despliegue

- **SLOs congelados del piloto:** [release/slo-policy.json](../../release/slo-policy.json) fija la tasa mínima de PDF válido (`>= 0.995`), tasa máxima de error (`<= 0.005`), techos de p95 por clase, límites de recursos, pasos de canario (`10%`, `50%`, `100%`) y umbrales de rollback automático.
- **SBOM y procedencia (`python -m bench.release`):**
  - `generate-sbom`: genera un SBOM CycloneDX 1.5 JSON desde `Cargo.lock`, `requirements.txt`, `rust-toolchain.toml` y `deny.toml`.
  - `generate-manifest` / `verify-manifest`: vincula el SHA-256 del binario `pdf-worker`, SBOM, `Cargo.lock`, `deny.toml`, `slo-policy.json`, commit git y digest `rollback_target`, fallando cerrado ante cualquier discrepancia.
  - `rollout`: ejecuta un ejercicio auditado en sombra, canario y rollback automático con inyección de fallos contra subprocesos reales `pdf-worker`.
- **Escenario opcional en Azure:** la validación del núcleo no depende de ningún proveedor; cuando exista entorno Azure, los workers se ejecutan en sandboxes efímeros sin credenciales, con escritura condicional e identidad administrada restringida según [ADR 003](architecture/003-service-and-sdks.md).

## Verificación

```bash
cargo test --locked --workspace
cargo build --locked --release -p ferrink-worker
python tests/resilience_validation.py --output runs/ci/resilience/report.json --require-net-ns
```
