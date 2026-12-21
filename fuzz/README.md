# Ferrink Fuzzing Suite

Fuzzing targets for `ferrink` and `render-core` using [`cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html) (`libFuzzer`), structured for local runs, scheduled GitHub Actions continuous fuzzing, and OSS-Fuzz integration.

Every file under `corpus/<target>/` and `regressions/<target>/` is also replayed deterministically on stable Rust during every `cargo test --locked --workspace` via `crates/core/engine/tests/fuzz_regressions.rs`.

## Targets

- `fuzz_html_render` — full HTML-to-PDF pipeline in `Strict` and `Compatible` (`deterministic = true`) modes under bounded `RenderLimits` including `max_table_cells`.
- `fuzz_css_styles` — CSS stylesheet, `@page`, string/comment stripping, and selector parsing.
- `fuzz_svg_vector` — inline vector SVG shapes, paths, transforms, gradients, and `<use>` cycle/expansion bounds.
- `fuzz_table_pagination` — table `colspan`/`rowspan`, nested tables, repeated `thead`, `max_table_cells`, and small-page pagination boundaries.
- `fuzz_asset_decoders` — raw-byte PNG/JPEG decoding, RFC 2397 `data:` URI parsing, TrueType/OpenType font parsing, and deterministic TrueType subsetting.

## Directory layout

- `fuzz_targets/` — `libFuzzer` entry points for all 5 targets.
- `corpus/<target>/` — curated synthetic non-PII seed inputs.
- `regressions/<target>/` — minimized adversarial regression inputs (replayed on stable Rust in CI).
- `dictionaries/<target>.dict` — libFuzzer syntax dictionaries.
- `oss-fuzz/` — OSS-Fuzz `project.yaml`, `Dockerfile`, and `build.sh`.

## Running locally (requires Rust nightly and `cargo-fuzz`)

```bash
cargo +nightly fuzz run fuzz_html_render corpus/fuzz_html_render regressions/fuzz_html_render -- -dict=dictionaries/fuzz_html_render.dict -max_total_time=60
cargo +nightly fuzz run fuzz_css_styles corpus/fuzz_css_styles regressions/fuzz_css_styles -- -dict=dictionaries/fuzz_css_styles.dict -max_total_time=60
cargo +nightly fuzz run fuzz_svg_vector corpus/fuzz_svg_vector regressions/fuzz_svg_vector -- -dict=dictionaries/fuzz_svg_vector.dict -max_total_time=60
cargo +nightly fuzz run fuzz_table_pagination corpus/fuzz_table_pagination regressions/fuzz_table_pagination -- -dict=dictionaries/fuzz_table_pagination.dict -max_total_time=60
cargo +nightly fuzz run fuzz_asset_decoders corpus/fuzz_asset_decoders regressions/fuzz_asset_decoders -- -max_total_time=60
```

## Continuous fuzzing in CI

`.github/workflows/fuzz.yml` runs all 5 targets on a weekly schedule and via manual `workflow_dispatch`, uploading crash artifacts on failure. Replay minimized regressions locally with:

```bash
cargo test --locked -p render-core --test fuzz_regressions
```
