#!/usr/bin/env bash
# Regenerate the LLM-parseable doc corpus for every root-workspace crate plus
# the standalone cargo-revendor utility.
#
#   [MINIEXTENDR_ROOT=<miniextendr checkout>] ./generate-miniextendr-docs.sh [nightly-toolchain]
#
# MINIEXTENDR_ROOT defaults to the parent of this directory.
#
# Outputs to generated/ beside this script (gitignored; see README.md):
#   <crate>.md                     — single-file API digest (rustdoc_megadoc.py)
#   <crate>-impl-inventory.md      — every trait impl grouped by trait + span
#   macro-attribute-inventory.md  — proc macros and options by placement
#   conversion-impl-inventory.md   — conversion traits only, the dedup-audit view
#
# Requires an installed nightly toolchain (nightly by default) and
# Python 3.10+ (no third-party deps for the local-crate path). R-package and
# cross-package crates are fixture surfaces rather than framework API crates.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${MINIEXTENDR_ROOT:-$HERE/..}" && pwd)"
if [ ! -d "$ROOT/miniextendr-api" ]; then
  echo "error: $ROOT is not a miniextendr checkout; set MINIEXTENDR_ROOT" >&2
  exit 1
fi
GEN="$HERE/generated"
mkdir -p "$GEN"

DOC_TOOLCHAIN="${1:-nightly}"
# RUSTDOCFLAGS, DOC_FLAGS, cargo_target_dir, doc_api_full
# shellcheck source=rustdoc-json.sh
. "$HERE/rustdoc-json.sh"

cd "$ROOT"

ROOT_TARGET="$(cargo_target_dir)"
REVENDOR_TARGET="$(cd "$ROOT/cargo-revendor" && cargo_target_dir)"

doc_api_full

echo ">> cargo doc (macros, engine, lint, cli)"
cargo "+$DOC_TOOLCHAIN" doc "${DOC_FLAGS[@]}" \
  -p miniextendr-macros -p miniextendr-engine -p miniextendr-lint -p miniextendr-cli

echo ">> cargo doc (bench, all features)"
cargo "+$DOC_TOOLCHAIN" doc "${DOC_FLAGS[@]}" -p miniextendr-bench --all-features

echo ">> cargo doc (cargo-revendor — standalone workspace)"
(cd "$ROOT/cargo-revendor" && cargo "+$DOC_TOOLCHAIN" doc "${DOC_FLAGS[@]}")

# json basename -> output basename  (cli's lib crate is named `miniextendr`)
gen() {
  local json="$1" out="$2"
  python3 "$HERE/rustdoc_megadoc.py"        "$ROOT_TARGET/doc/${json}.json" "$GEN/${out}.md" >/dev/null
  python3 "$HERE/rustdoc_impl_inventory.py" "$ROOT_TARGET/doc/${json}.json" \
    --source-label "target/doc/${json}.json" \
    --out "$GEN/${out}-impl-inventory.md" >/dev/null
  echo "   ${out}.md + ${out}-impl-inventory.md"
}

# like gen() but for the cargo-revendor standalone workspace (separate target/)
gen_revendor() {
  local json="$1" out="$2"
  python3 "$HERE/rustdoc_megadoc.py"        "$REVENDOR_TARGET/doc/${json}.json" "$GEN/${out}.md" >/dev/null
  python3 "$HERE/rustdoc_impl_inventory.py" "$REVENDOR_TARGET/doc/${json}.json" \
    --source-label "cargo-revendor/target/doc/${json}.json" \
    --out "$GEN/${out}-impl-inventory.md" >/dev/null
  echo "   ${out}.md + ${out}-impl-inventory.md"
}

echo ">> rendering markdown"
gen miniextendr_api    miniextendr-api
gen miniextendr_macros miniextendr-macros
gen miniextendr_engine miniextendr-engine
gen miniextendr_bench  miniextendr-bench
gen miniextendr_lint   miniextendr-lint
gen miniextendr        miniextendr-cli
gen_revendor cargo_revendor cargo-revendor

python3 "$HERE/rustdoc_macro_inventory.py" "$ROOT_TARGET/doc/miniextendr_macros.json" \
  --repo "$ROOT" --out "$GEN/macro-attribute-inventory.md"
echo "   macro-attribute-inventory.md"

# Conversion-only inventory — the dedup-audit lens.
python3 "$HERE/rustdoc_impl_inventory.py" "$ROOT_TARGET/doc/miniextendr_api.json" \
  --traits TryFromSexp,IntoR,Coerce,TryCoerce,IntoRAs,RSerializeNative,RDeserializeNative,IntoRAltrep,RegisterAltrep,AltrepSerialize \
  --source-label "target/doc/miniextendr_api.json" \
  --out "$GEN/conversion-impl-inventory.md" >/dev/null
echo "   conversion-impl-inventory.md"

# Manual-vs-macro lens — hand-rolled impls a macro could absorb.
python3 "$HERE/rustdoc_manual_vs_macro.py" "$ROOT_TARGET/doc/miniextendr_api.json" \
  --traits TryFromSexp,IntoR,IntoRAs,Coerce,TryCoerce,IntoRAltrep,RegisterAltrep \
  --source-label "target/doc/miniextendr_api.json" \
  --out "$GEN/conversion-manual-vs-macro.md" >/dev/null
echo "   conversion-manual-vs-macro.md"
echo ">> done -> $GEN"
