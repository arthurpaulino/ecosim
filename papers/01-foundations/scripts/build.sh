#!/usr/bin/env bash
# Reproducibly generate all live metrics, vector figures, and the compiled PDF
# for Paper 1 (`papers/01-foundations/`).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PAPER_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$PAPER_DIR/../.." && pwd)"
BUILD_DIR="$PAPER_DIR/build"
TOOLS_BIN="$REPO_ROOT/target/release-tools/bin"
TYPST_VERSION="0.15.1"
TYPST_SHA256="a6d077d0a95eed5a2eba715b2dae06be954f624ccbf85758a03f389ded33118c"

mkdir -p "$BUILD_DIR/figures" "$TOOLS_BIN"

resolve_typst() {
  if [[ -x "$TOOLS_BIN/typst" ]]; then
    printf '%s\n' "$TOOLS_BIN/typst"
    return 0
  fi
  if command -v typst >/dev/null 2>&1; then
    command -v typst
    return 0
  fi
  if [[ "$(uname -s)-$(uname -m)" != Linux-x86_64 ]]; then
    echo "Install Typst ${TYPST_VERSION} (https://github.com/typst/typst/releases) first." >&2
    exit 1
  fi
  local tmp
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' RETURN
  echo "==> Downloading pinned Typst v${TYPST_VERSION}"
  curl -fL --retry 3 \
    "https://github.com/typst/typst/releases/download/v${TYPST_VERSION}/typst-x86_64-unknown-linux-musl.tar.xz" \
    -o "$tmp/typst.tar.xz"
  printf '%s  %s\n' "$TYPST_SHA256" "$tmp/typst.tar.xz" | sha256sum --check
  tar -xJf "$tmp/typst.tar.xz" -C "$tmp"
  mv "$tmp/typst-x86_64-unknown-linux-musl/typst" "$TOOLS_BIN/typst"
  chmod +x "$TOOLS_BIN/typst"
  printf '%s\n' "$TOOLS_BIN/typst"
}

cd "$REPO_ROOT"
TYPST_BIN="$(resolve_typst)"

if [[ "${ECOSIM_PAPER_SKIP_ENGINE:-0}" != "1" ]]; then
  echo "==> Building release binaries & running empirical validation"
  cargo build --release --locked -p nature
  NATURE="${CARGO_TARGET_DIR:-target}/release/nature"
  "$NATURE" validate --json > "$BUILD_DIR/validation.json"
  "$NATURE" scoreboard --json > "$BUILD_DIR/scoreboard.json"
  "$NATURE" bio-accuracy > "$BUILD_DIR/bio.json"

  echo "==> Running reproducible counterfactual case studies"
  cargo run --release --locked -p ecosim --example paper_case_studies > "$BUILD_DIR/cases.json"

  echo "==> Running CPU throughput benchmark (5 repetitions, SHA-256 verified)"
  cargo bench --locked -p ecosim --bench living_forward > "$BUILD_DIR/bench.json"
fi

echo "==> Rendering publication vector SVG figures"
node "$SCRIPT_DIR/render_figures.mjs"

echo "==> Compiling PDF with $($TYPST_BIN --version)"
"$TYPST_BIN" compile --root "$REPO_ROOT" "$PAPER_DIR/main.typ" "$PAPER_DIR/ecosim-foundations.pdf"

echo "==> Ready: $PAPER_DIR/ecosim-foundations.pdf"
ls -lh "$PAPER_DIR/ecosim-foundations.pdf"
