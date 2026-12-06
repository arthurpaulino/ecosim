#!/usr/bin/env bash
# Exercise the launcher's decisions across two mount names without compiling test libraries.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
project="$work/host checkout"
mkdir -p "$project"/{scripts,crates/{engine,godot_bridge}/src,data} "$work/tools"
cp scripts/{run,build-viewer}.sh "$project/scripts/"
cd "$project"
touch Cargo.{toml,lock} rust-toolchain.toml crates/{engine,godot_bridge}/Cargo.toml \
  data/{living,flight-meadow,courtyard-july,courtyard,species-library,regional-calibration}.json crates/engine/src/lib.rs crates/godot_bridge/src/lib.rs
export PATH="$work/tools:$PATH" GODOT_BIN="$work/tools/godot" CARGO_TARGET_DIR=target
export CARGO_HOME="$work/host cargo" BUILD_LOG="$work/builds"
cat > "$work/tools/cargo" <<'CARGO'
#!/bin/sh
set -eu
test "$*" = 'build --release --locked -p ecosim-godot'
echo build >> "$BUILD_LOG"
mkdir -p target/release
cp "$BUILD_LOG" target/release/libecosim_godot.so
CARGO
cat > "$GODOT_BIN" <<'GODOT'
#!/bin/sh
if [ "$1" = --version ]; then echo 4.7.2; exit; fi
test "$*" = '--path frontend/godot --headless' && test -s frontend/godot/bin/libecosim_godot.so
GODOT
chmod +x "$GODOT_BIN" "$work/tools/cargo"

launch() {
  ./scripts/run.sh --headless
  [[ $(wc -l < "$BUILD_LOG") -eq $1 ]]
}

launch 1
cd "$work"
mv "$project" 'container checkout'
cd 'container checkout'
export CARGO_HOME="$work/container cargo"
touch crates/engine/src/lib.rs frontend/godot/world.gd
launch 1
echo 'source edit' >> crates/engine/src/lib.rs
launch 2
echo 'edited bridge' >> crates/godot_bridge/src/lib.rs
launch 3
echo 'new embedded meadow' >> data/flight-meadow.json
launch 4
echo 'broken staging copy' > frontend/godot/bin/libecosim_godot.so
launch 4
cmp frontend/godot/bin/libecosim_godot.so target/release/libecosim_godot.so
rm target/release/libecosim_godot.so
launch 4
echo "new calibration evidence" >> data/regional-calibration.json
launch 5
echo 'Shared viewer reuse, invalidation and staging recovery passed.'
