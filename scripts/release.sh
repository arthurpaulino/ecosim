#!/usr/bin/env bash
# Compile and export cross-platform EcoSim Studio desktop packages locally on x86-64 Linux.
set -euo pipefail
cd "$(dirname "$0")/.."
release_root="$PWD"
source scripts/release-env.sh
release_label=""
selection=all
while [[ $# -gt 0 ]]; do
  case "$1" in
    --label|--platform)
      [[ $# -ge 2 ]] || { echo "$1 needs a value." >&2; exit 1; }
      if [[ "$1" == --label ]]; then release_label="$2"; else selection="$2"; fi
      shift 2 ;;
    -h|--help)
      echo 'Usage: bash scripts/release.sh [--platform all|linux|windows|macos] [--label v0.1.0]'
      echo 'Builds locally on x86-64 Linux. Run bash scripts/setup-release.sh once first.'
      echo 'Uses GODOT_BIN or the same Godot discovery as scripts/run.sh.'
      exit 0 ;;
    *) echo "Unknown option: $1" >&2; exit 1 ;;
  esac
done
[[ "$(uname -s)-$(uname -m)" == Linux-x86_64 ]] || {
  echo 'Run this release pipeline on x86-64 Linux.' >&2; exit 1;
}
case "$selection" in
  all) platforms=(linux windows macos) ;;
  linux|windows|macos) platforms=("$selection") ;;
  *) echo 'Choose all, linux, windows or macos.' >&2; exit 1 ;;
esac
for tool in cargo cargo-zigbuild zig zip unzip file sha256sum; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "Missing $tool. Run: bash scripts/setup-release.sh" >&2; exit 1;
  }
done
[[ "$(zig version)" == "$release_zig_version" &&
   "$(cargo-zigbuild --version)" == "cargo-zigbuild $release_zigbuild_version" ]] || {
  echo 'Release tools differ from the pinned versions. Run bash scripts/setup-release.sh.' >&2; exit 1;
}
if [[ "$selection" == all || "$selection" == windows ]]; then
  command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1 || {
    echo 'Install gcc-mingw-w64-x86-64-posix first.' >&2; exit 1;
  }
fi
godot_bin="$(./scripts/run.sh --print-godot)"
godot_bin="$(cd "$(dirname "$godot_bin")" && pwd)/$(basename "$godot_bin")"
godot_version="$("$godot_bin" --version)"
[[ "$godot_version" == "$release_godot_version.stable."* ]] || {
  echo "Release builds require Godot $release_godot_version stable; found $godot_version." >&2; exit 1;
}
if [[ -d "$release_tools/data/godot/export_templates/$release_godot_version.stable" ]]; then
  export XDG_DATA_HOME="$release_tools/data"
fi
revision="$(git rev-parse HEAD)"
dirty=false
[[ -z "$(git status --porcelain)" ]] || dirty=true
if [[ -z "$release_label" ]]; then
  release_label="${revision:0:7}"
  if [[ "$dirty" == true ]]; then release_label+=-dirty; fi
fi
if [[ ! "$release_label" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$ ]]; then
  echo 'Use a short label containing letters, numbers, dots, - or _.' >&2; exit 1;
fi

logs="$release_root/target/release-export"
mkdir -p "$logs" "$release_root/exports"
stage="$(mktemp -d "$logs/stage.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
project="$stage/project"
mkdir -p "$project/bin"
tar -C frontend/godot --exclude='./.godot' --exclude='./bin' --exclude='./export' \
  --exclude='./exports' --exclude='./override.cfg' --exclude='*.log' -cf - . |
  tar -C "$project" -xf -

# Godot needs the host library while importing foreign exports too.
# Target glibc 2.31 for broad Linux portability.
export CARGO_PROFILE_RELEASE_DEBUG=0
build_args=(--release --locked -p ecosim-godot)
cargo_target="${CARGO_TARGET_DIR:-target}"
cargo zigbuild "${build_args[@]}" --target x86_64-unknown-linux-gnu.2.31
cp -p "$cargo_target/x86_64-unknown-linux-gnu/release/libecosim_godot.so" "$project/bin/"

checked_godot() {
  local executable="$1" log="$2" directory="$3"
  shift 3
  rm -f "$log"
  echo "Checking $(basename "$log")..."
  if ! (cd "$directory" && timeout 180 "$executable" --headless \
      --audio-driver Dummy --log-file "$log" "$@") > "$log.console" 2>&1; then
    cat "$log.console" >&2
    return 1
  fi
  if [[ ! -f "$log" ]] || grep -Eq 'SCRIPT ERROR:|ERROR:' "$log" "$log.console"; then
    cat "$log.console" >&2
    echo "Godot failed; see $log" >&2
    return 1
  fi
}
checked_godot "$godot_bin" "$logs/import.log" "$project" --editor --import

for platform in "${platforms[@]}"; do
  case "$platform" in
    linux)
      preset=Linux; architecture=x86_64; library=libecosim_godot.so; app='EcoSim' ;;
    windows)
      preset=Windows; architecture=x86_64; library=ecosim_godot.dll; app='EcoSim.exe'
      cargo build "${build_args[@]}" --target x86_64-pc-windows-gnu \
        --config 'target.x86_64-pc-windows-gnu.linker="x86_64-w64-mingw32-gcc"'
      cp -p "$cargo_target/x86_64-pc-windows-gnu/release/$library" "$project/bin/" ;;
    macos)
      preset=macOS; architecture=universal; library=libecosim_godot.dylib; app='EcoSim.app'
      # Reserve Mach-O header space for Godot's library relocation and signing.
      MACOSX_DEPLOYMENT_TARGET=11.0 cargo zigbuild "${build_args[@]}" --target universal2-apple-darwin \
        --config 'target.x86_64-apple-darwin.rustflags=["-C", "link-arg=-Wl,-headerpad_max_install_names", "-C", "link-arg=-Wl,-install_name,@rpath/libecosim_godot.dylib"]' \
        --config 'target.aarch64-apple-darwin.rustflags=["-C", "link-arg=-Wl,-headerpad_max_install_names", "-C", "link-arg=-Wl,-install_name,@rpath/libecosim_godot.dylib"]'
      cp -p "$cargo_target/universal2-apple-darwin/release/$library" "$project/bin/" ;;
  esac
  file "$project/bin/$library"
  package_name="ecosim-studio-$release_label-$platform-$architecture"
  package="$stage/$package_name"
  mkdir -p "$package"
  exported="$package/$app"
  checked_godot "$godot_bin" "$logs/$platform-export.log" "$project" --export-release "$preset" "$exported"
  if [[ ! -e "$exported" || -z "$(find "$package" -name "$library" -type f -print)" ]]; then
    echo "Export is missing its executable or native extension: $platform" >&2; exit 1;
  fi
  if [[ "$platform" == linux ]]; then
    checked_godot "$exported" "$logs/linux-start-screen.log" "$package" --quit-after 5
    checked_godot "$exported" "$logs/linux-meadow.log" "$package" --quit-after 20 -- --scenario "$release_root/data/flight-meadow.json"
  fi
  cp -p "$release_root/LICENSE-MIT" "$release_root/LICENSE-APACHE" "$package/"
  cat > "$package/BUILD.txt" <<EOF
EcoSim Studio
Build: $release_label
Revision: $revision
Uncommitted changes: $dirty
Godot: $godot_version
Platform: $platform-$architecture
License: MIT OR Apache-2.0
EOF
  cat > "$package/README.txt" <<'EOF'
EcoSim Studio

Extract the complete archive, then launch EcoSim (keep the executable, .pck,
and native GDExtension library in the same folder).

From the Start Screen you can:
  - Create a new project from a starter scenario, GIS/CAD/weather import, or
    custom biome & climate wizard (Mata Atlântica, Floresta Amazônica,
    Cerrado, Temperate Urban, Mediterranean).
  - Open an existing .json scenario or deterministic .archive file.
  - Reopen your recent projects directly.

Inside the studio, use the ecosim menu (Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S)
to manage projects, export deterministic archives, CSV time-series, and reports.

Linux: if needed, run `chmod +x EcoSim` before launching.
macOS: builds are ad-hoc signed rather than notarized. For a trusted download,
use System Settings > Privacy & Security > Open Anyway if macOS blocks launch.

Dual-licensed under MIT or Apache-2.0.
Built with Godot Engine: https://godotengine.org/license/
EOF
  if [[ "$platform" == linux ]]; then
    archive="$package_name.tar.gz"
    tar -C "$stage" -czf "$stage/$archive" "$package_name"
  else
    archive="$package_name.zip"
    # Unix zip stores executable permissions; -y preserves bundle symlinks.
    (cd "$stage" && zip -qry "$archive" "$package_name")
    unzip -tq "$stage/$archive"
  fi
  mv -f "$stage/$archive" "$release_root/exports/$archive"
  (cd "$release_root/exports" && sha256sum "$archive" > "$archive.sha256")
  echo "Ready: exports/$archive"
  du -h "$release_root/exports/$archive"
done
