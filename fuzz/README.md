# Ferrink Fuzzing Suite

Initial local fuzzing targets for `ferrink` using [`cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html) (`libFuzzer`).
Deterministic adversarial smoke seeds also run on every `cargo test --locked --workspace` run via `crates/core/engine/tests/hardening_inspect.rs`.

## Targets

- `fuzz_html_render` — full HTML-to-PDF pipeline in both `Strict` and `Compatible` modes under bounded `RenderLimits`.
- `fuzz_css_styles` — CSS stylesheet, `@page`, string/comment stripping, and selector parsing.
- `fuzz_svg_vector` — inline vector SVG shapes, paths, transforms, gradients, and `<use>` cycle bounds.
- `fuzz_table_pagination` — table `colspan`/`rowspan`, repeated `thead`, and small-page pagination boundaries.

Continuous fuzzing is planned and is not configured in CI.

## Running locally (requires Rust nightly and `cargo-fuzz`)

```bash
cargo +nightly fuzz run fuzz_html_render -- -max_total_time=60
cargo +nightly fuzz run fuzz_css_styles -- -max_total_time=60
cargo +nightly fuzz run fuzz_svg_vector -- -max_total_time=60
cargo +nightly fuzz run fuzz_table_pagination -- -max_total_time=60
```
