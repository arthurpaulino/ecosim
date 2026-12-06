#!/usr/bin/env bash
# Run the full local headless CI checks (mirrors .github/workflows/ci.yml).
set -euo pipefail
cd "$(dirname "$0")/.."

echo "==> Checking formatting"
cargo fmt --all --check

echo "==> Running strict release Clippy"
cargo clippy --release --locked --workspace --all-targets -- -D warnings

echo "==> Running full release workspace tests & doctests"
cargo test --release --locked --workspace
cargo test --release --locked --doc -p ecosim

echo "==> Checking CPU benchmark suite compilation"
cargo bench --locked --no-run -p ecosim

echo "==> Running unified empirical validation suite"
out_dir=$(mktemp -d)
trap 'rm -rf "$out_dir"' EXIT
cargo run --release --locked -p nature -- validate --json > "$out_dir/validation.json"
cargo run --release --locked -p nature -- validate --markdown | tee "$out_dir/validation.md"

echo "==> Checking headless dependency direction"
cargo tree --locked -p nature --prefix none --format '{p}' > "$out_dir/nature-deps.txt"
if grep -Eq '^(godot|godot-core|ecosim-godot) v' "$out_dir/nature-deps.txt"; then
    echo "ERROR: headless CLI depends on Godot crates" >&2
    exit 1
fi

echo "==> Local CI checks passed"
