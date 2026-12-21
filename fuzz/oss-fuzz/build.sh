#!/bin/bash -eu
set -euo pipefail

cd "$SRC/ferrink/fuzz"
cargo fuzz build -O

TARGETS=(
  fuzz_html_render
  fuzz_css_styles
  fuzz_svg_vector
  fuzz_table_pagination
  fuzz_asset_decoders
)

for target in "${TARGETS[@]}"; do
  cp "target/x86_64-unknown-linux-gnu/release/$target" "$OUT/$target"

  corpus_dir="$(mktemp -d)"
  if [ -d "corpus/$target" ]; then
    cp -r "corpus/$target"/. "$corpus_dir/"
  fi
  if [ -d "regressions/$target" ]; then
    cp -r "regressions/$target"/. "$corpus_dir/"
  fi
  (cd "$corpus_dir" && zip -q -r "$OUT/${target}_seed_corpus.zip" .)
  rm -rf "$corpus_dir"

  if [ -f "dictionaries/${target}.dict" ]; then
    cp "dictionaries/${target}.dict" "$OUT/${target}.dict"
  fi
done
