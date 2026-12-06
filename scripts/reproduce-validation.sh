#!/usr/bin/env bash
# Deterministically reproduce EcoSim's CPU performance benchmarks and empirical
# validation tables into a single checksummed output directory.
#
# Usage: bash scripts/reproduce-validation.sh [OUT_DIR]
set -euo pipefail
cd "$(dirname "$0")/.."

out_dir="${1:-target/validation-bundle}"
rm -rf "$out_dir"
mkdir -p "$out_dir"

echo "==> Recording build and repository provenance"
{
  echo "EcoSim Reproducibility Bundle"
  echo "Timestamp (UTC): $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "Git revision:    $(git rev-parse HEAD 2>/dev/null || echo unknown)"
  echo "Git dirty:       $([ -z "$(git status --porcelain 2>/dev/null || true)" ] && echo no || echo yes)"
  echo "Rustc:           $(rustc --version)"
  echo "Cargo:           $(cargo --version)"
  echo "Host:            $(uname -srm)"
} | tee "$out_dir/PROVENANCE.txt"

echo "==> Running pure-Rust CPU performance benchmarks"
cargo bench --locked -p ecosim --bench living_forward > "$out_dir/cpu-living-forward.json"
cargo bench --locked -p ecosim --bench timeline_seek > "$out_dir/cpu-timeline-seek.json"

echo "==> Building release headless CLI"
cargo build --release --locked -p nature
nature="${CARGO_TARGET_DIR:-target}/release/nature"

echo "==> Running unified empirical validation suite"
"$nature" validate --json > "$out_dir/empirical-validation.json"
"$nature" validate --markdown > "$out_dir/empirical-validation.md"
"$nature" scoreboard --json > "$out_dir/empirical-scoreboard.json"
"$nature" scoreboard --markdown > "$out_dir/empirical-scoreboard.md"
"$nature" bio-accuracy > "$out_dir/bio-accuracy.json"
"$nature" reliability --json > "$out_dir/uscrn-reliability.json"
"$nature" models > "$out_dir/active-models.txt"

echo "==> Writing SHA-256 manifest"
(cd "$out_dir" && sha256sum *.json *.md *.txt > SHA256SUMS.txt)

echo "==> Validation bundle ready in $out_dir"
cat "$out_dir/empirical-validation.md"
