#!/usr/bin/env bash
set -euo pipefail
shopt -s inherit_errexit
cd "$(dirname "$0")/.."
release_bridge="${CARGO_TARGET_DIR:-target}/release/libecosim_godot.so"
viewer_bridge=frontend/godot/bin/libecosim_godot.so
receipt="$viewer_bridge.sha256"

# Hash relative names and contents so a host and a container can share a release.
# Include data compiled into the bridge and the engine.
input_files() {
  {
    printf '%s\0' Cargo.lock Cargo.toml rust-toolchain.toml crates/engine/Cargo.toml \
      crates/godot_bridge/Cargo.toml data/{living,flight-meadow,courtyard-july,courtyard,species-library,regional-calibration}.json
    find -L crates/engine/src crates/godot_bridge/src -type f -print0
    for path in crates/{engine,godot_bridge}/build.rs .cargo/config{,.toml}; do
      if [[ -f $path ]]; then printf '%s\0' "$path"; fi
    done
  } | LC_ALL=C sort -zu | xargs -0 sha256sum --
}

digest() {
  sha256sum < "$1" | cut -d' ' -f1
}

input_digest() {
  {
    input_files
    # Cargo home and target directory names differ across mounts. Only the
    # configuration contents and compilation settings affect this check.
    for config in "${CARGO_HOME:-$HOME/.cargo}"/config{,.toml}; do
      if [[ -f $config ]]; then sha256sum < "$config"; fi
    done
    for key in RUSTFLAGS CARGO_ENCODED_RUSTFLAGS RUSTUP_TOOLCHAIN RUSTC \
      RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER CARGO_BUILD_RUSTFLAGS CARGO_BUILD_TARGET \
      ${!CARGO_PROFILE_RELEASE_@} ${!CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_@}; do
      if [[ -v $key ]]; then printf '%s=%s\0' "$key" "${!key}"; fi
    done
  } | sha256sum | cut -d' ' -f1
}

case "$#:${1:-}" in
  0:) mode=build ;;
  1:--if-needed) mode=auto ;;
  1:--no-build) mode=reuse ;;
  *) echo 'Usage: build-viewer.sh [--if-needed | --no-build]' >&2; exit 2 ;;
esac

mkdir -p frontend/godot/bin
# Serialize staging and receipt publication across launches from either mount.
exec 9>frontend/godot/bin/.publish.lock
flock 9
source_bridge=$release_bridge
if [[ $mode != build && ! -f $release_bridge ]]; then source_bridge=$viewer_bridge; fi

if [[ $mode != reuse ]]; then
  inputs=$(input_digest)
  if [[ $mode == auto && -r $receipt ]] && read -r recorded_inputs recorded_bridge < "$receipt" &&
     [[ $inputs == "$recorded_inputs" && $recorded_bridge =~ ^[0-9a-f]{64}$ ]]; then
    for candidate in "$viewer_bridge" "$release_bridge"; do
      if [[ -r $candidate && $(digest "$candidate") == "$recorded_bridge" ]]; then
        source_bridge=$candidate
        mode=reuse
        break
      fi
    done
  fi
  if [[ $mode != reuse ]]; then
    cargo build --release --locked -p ecosim-godot
    source_bridge=$release_bridge
  fi
fi

if [[ ! -r $source_bridge ]]; then
  echo "Missing release bridge at $source_bridge. Run ./scripts/build-viewer.sh." >&2
  exit 1
fi
stage=$(mktemp -d frontend/godot/bin/.publish.XXXXXX)
trap 'rm -rf "$stage"' EXIT
if [[ $source_bridge != "$viewer_bridge" ]] && ! cmp -s "$source_bridge" "$viewer_bridge"; then
  install -m 644 "$source_bridge" "$stage/bridge"
  mv -f "$stage/bridge" "$viewer_bridge"
fi
if [[ $mode != reuse ]]; then
  # Edits during a build must be checked again on the next launch.
  if [[ $(input_digest) == "$inputs" ]]; then
    printf '%s %s\n' "$inputs" "$(digest "$viewer_bridge")" > "$stage/receipt"
    mv -f "$stage/receipt" "$receipt"
  fi
fi
# Register the extension before standalone Godot parses the main scene.
mkdir -p frontend/godot/.godot
extensions=frontend/godot/.godot/extension_list.cfg
if ! grep -Fxqs res://ecosim.gdextension "$extensions"; then
  printf '%s\n' res://ecosim.gdextension > "$stage/extensions"
  mv -f "$stage/extensions" "$extensions"
fi
