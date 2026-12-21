# Resiliência e Integração de Produção

[English](en/resilience-production.md) · **Português (Brasil)** · [Español](es/resilience-production.md)

Este guia descreve os controles do marco M6 de segurança, isolamento, limites, fuzzing contínuo, protocolo de sessão, operação, modo binário determinístico, redação de privacidade por design e publicação implementados em `render-core`, `pdf-worker`, `ferrink-cli` e `bench/release.py`.

## Modelo de Ameaças e Isolamento

- **Negação por padrão de recursos externos:** `RenderOptions::default()` usa `DenyAllResolver`, bloqueando rede (`http://`, `https://`, `ftp://`) e leituras arbitrárias em disco.
- **Política de URL e SSRF (`render_core::security`):** `UrlSecurityPolicy` (`DenyAll` por padrão, ou `RestrictedHttp`) bloqueia loopback (`127.0.0.0/8`, `::1`), faixas privadas RFC 1918, link-local e metadados de nuvem (`169.254.0.0/16`, `fe80::/10`), CGNAT (`100.64.0.0/10`), endereços não especificados/multicast/reservados, IPv6 mapeado para IPv4 (`::ffff:0:0/96`), IPs numéricos ofuscados (decimal, hexadecimal, octal, forma curta), truques de userinfo (`user@host`), downgrade/excesso de redirecionamentos e DNS rebinding.
- **Arquivos locais autorizados (`AuthorizedFileResolver`):** rejeita bytes nulos, contrabarras, traversal codificado em porcentagem (`%2e`, `%2f`, `%5c`, `%00`), componentes `..`, autoridades remotas `file://host/...`, symlinks que escapam de `base_dir` e arquivos não regulares.
- **Isolamento de cache por tenant/job:** definir `RenderOptions.tenant_id` ou chamar `Engine::render_isolated` isola o `AssetCache` por job/tenant para que imagens e fontes decodificadas nunca sejam compartilhadas entre tenants.
- **Sandbox de SO (`pdf-worker --sandbox`):** limpa o ambiente (`env_clear()`), isola um `TMPDIR` `0700` por job, aplica `prlimit` (`--cpu`, `--as`, `--fsize`, `--nofile`, `--core=0`) e `setpriv --no-new-privs`, e ativa namespaces de rede e montagem via `bwrap --unshare-net` (ou fallback `unshare -r -n`). Passe `--require-net-ns` para falhar fechado se namespaces de usuário não privilegiados estiverem indisponíveis no kernel.

`--require-net-ns` exige isolamento de rede, não namespace de montagem. O fallback `unshare` não isola o sistema de arquivos; o relatório registra se a verificação de montagem com `bwrap` foi executada. A entrada padrão do sandbox é limitada a 32 MiB antes de iniciar o filho; o prazo de relógio cobre tanto a leitura da entrada quanto a execução do filho.

## Limites de Recursos e Fuzzing Contínuo

Cada renderização aplica `RenderLimits` (`max_input_bytes`, `max_dom_nodes`, `max_dom_depth`, `max_css_bytes`, `max_pages`, `max_glyphs`, `max_pdf_bytes`, `max_resource_bytes`, `max_image_pixels`, `max_decoded_image_bytes`, `max_images`, `max_fonts`, `max_svg_nodes`, `max_table_cells` e `deadline_ms`), incluindo limites de expansão `<use>` em SVG, teto da grade de ocupação de tabelas (`rows * columns <= max_table_cells`) e proteção contra bombas de descompressão PNG/JPEG. `CancelToken` propaga cancelamento cooperativo e prazos por todos os 8 estágios do pipeline, inclusive nos loops de layout e paginação (`ErrorCode::Cancelled` e `ErrorCode::DeadlineExceeded`).

Prazos externos de relógio de parede e tetos de memória são aplicados por `pdf-worker --sandbox --wall-timeout-ms N --memory-bytes N`, que encerra (`SIGKILL`) e coleta processos travados ou sobrecarregados sem prejudicar o job seguinte.

O fuzzing contínuo cobre 5 alvos `cargo-fuzz` em [fuzz/](../fuzz/README.md) (`fuzz_html_render`, `fuzz_css_styles`, `fuzz_svg_vector`, `fuzz_table_pagination` e `fuzz_asset_decoders`), corpus semente versionados sem PII (`fuzz/corpus/`), regressões minimizadas (`fuzz/regressions/` reproduzidas em todo `cargo test --locked --workspace` via `crates/core/engine/tests/fuzz_regressions.rs`), artefatos de integração OSS-Fuzz (`fuzz/oss-fuzz/`) e CI nightly agendado/manual ([fuzz.yml](../.github/workflows/fuzz.yml)).

## Protocolo de Sessão (`--session`) e Recuperação de Erros

O protocolo padrão de benchmark (somente comprimento) permanece inalterado para os consumidores atuais de benchmark. O protocolo de sessão persistente (`--session`, versão `1`) substitui a nomenclatura pré-lançamento `v2` e adiciona:

- Handshake versionado `hello` / `hello_ack` e verificação `ping` / `pong`.
- Correlação por `job_id`, aceitando `path` (absoluto) ou `html_base64`, além de `deadline_ms`, `tenant_id`, `idempotency_key`, `deterministic` e `limits` limitados pelo worker (incluindo `max_table_cells`).
- Backpressure não bloqueante (`status: "rejected"`, `code: "overloaded"`, `retryable: true`) quando `in_flight >= --max-in-flight`.
- Cancelamento ativo de job (`{"type":"cancel","job_id":"..."}`).
- Isolamento de erro por job: entradas inválidas, recursos estritos não suportados ou falhas do delegate retornam erros estruturados `result` (`code`, `stage`, `message`, `retryable`) sem encerrar o worker.

Consulte [worker-protocol.md](worker-protocol.md) para detalhes do framing.

## Operação: Observabilidade, Idempotência e Publicação Atômica

- **Logs sanitizados e métricas (`pdf-worker --session --log-json --metrics-file PATH --metrics-prometheus-file PATH`):** emite logs JSON em `stderr` com `trace_id`, `span_id`, `job_id` e `tenant_hash`. `ferrink_worker::observability::sanitize_log_text` delega para `render_core::security::sanitize_for_log`, ocultando tokens `Bearer`, JWTs, query strings, userinfo de URL, payloads `data:`, e-mails, CPFs, SSNs, cartões válidos por Luhn e conteúdo HTML/XML. Métricas são exportadas em JSON e texto Prometheus.
- **Publicação atômica, retries e idempotência (`ferrink_worker::ops::JobStore`):** vincula `(tenant_id, idempotency_key)` a um `JobSpec` imutável via SHA-256 usando arquivos de trava exclusivos (`create_new`), detecção de trava obsoleta com suporte a zumbis no Linux, limpeza de `.tmp` órfãos, `sync_all()` e `rename()` atômico para o artefato PDF e o manifesto de commit `.json`. Entregas duplicadas com mesmo `spec_hash` retornam `IdempotentHit`; especificações alteradas retornam `IdempotencyConflict` com chaves sanitizadas. Falhas recuperáveis são reexecutadas até `--ops-max-attempts N`.

## Modo Binário Determinístico e Privacidade por Design (LGPD/GDPR)

- **Modo determinístico opcional (`RenderOptions::deterministic = true` / `--deterministic`):** remove `/CreationDate` e `/ModDate` voláteis, normaliza `/Producer` e `/Creator` para `(Ferrink)` (preservando `/Title`, `/Author`, `/Subject`, `/Keywords` declarados no documento), atribui nomes de recursos PDF (`F0..`, `Im0..`, `GS0..`) em ordem canônica de chaves `BTreeMap`, incorpora subsets TrueType determinísticos em Rust puro (`crates/core/engine/src/font_subset.rs`, prefixo ISO 32000-1 §9.6.4 `[A-Z]{6}+` derivado do SHA-256 dos bytes da fonte e GIDs retidos) e deriva `/ID` do SHA-256 do corpo do PDF.
- **Privacidade por design e execução offline padrão:** zero acesso de rede ou telemetria por padrão; erros/logs padrão do motor, da CLI e do worker redigem credenciais, URIs e PII comum via `render_core::security::sanitize_for_log` e `sanitize_uri_for_log`.
- **Verificação multiplataforma:** [determinism.yml](../.github/workflows/determinism.yml) compara digests SHA-256 de fixtures fixadas entre Linux (`ubuntu-24.04`), Windows (`windows-latest`), macOS (`macos-latest`) e WebAssembly (`wasm32-wasip1`). A verificação local no Linux passa via `tests/determinism_privacy_validation.py`; a aprovação multiplataforma requer CI verde nos 4 alvos.

## Controles de Release, SLOs e Rollout

- **SLOs congelados do piloto:** [release/slo-policy.json](../release/slo-policy.json) fixa taxa mínima de PDF válido (`>= 0.995`), taxa máxima de erro (`<= 0.005`), tetos de p95 por classe, limites de recursos, etapas de canário (`10%`, `50%`, `100%`) e limiares de rollback automático.
- **SBOM e proveniência (`python -m bench.release`):**
  - `generate-sbom`: gera SBOM CycloneDX 1.5 JSON a partir de `Cargo.lock`, `requirements.txt`, `rust-toolchain.toml` e `deny.toml`.
  - `generate-manifest` / `verify-manifest`: vincula SHA-256 do binário `pdf-worker`, SBOM, `Cargo.lock`, `deny.toml`, `slo-policy.json`, commit git e digest `rollback_target`, falhando fechado em qualquer divergência.
  - `rollout`: executa exercício auditado de sombra, canário e rollback automático com injeção de falhas contra subprocessos reais `pdf-worker --session`.
- **Cenário opcional Azure:** a validação do núcleo independe de provedor; quando houver ambiente Azure, os workers executam em sandboxes efêmeros sem credenciais, com escrita condicional e identidade gerenciada restrita conforme [ADR 003 (em inglês)](en/architecture/003-service-and-sdks.md).

## Verificação

```bash
cargo test --locked --workspace
cargo build --locked --release -p ferrink-worker -p ferrink-cli
python tests/resilience_validation.py --output runs/ci/resilience/report.json
python tests/determinism_privacy_validation.py --mode verify-local --output runs/ci/determinism/report.json
```
