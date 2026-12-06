#!/usr/bin/env bash
# One-time local Linux cross-compilation toolchain setup for EcoSim Studio releases.
# Does not install system packages.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/release-env.sh
[[ "$(uname -s)-$(uname -m)" == Linux-x86_64 ]] || {
  echo 'Release setup currently supports x86-64 Linux.' >&2; exit 1;
}
for tool in cargo rustup curl tar xz unzip zip sha256sum sha512sum file x86_64-w64-mingw32-gcc; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "Missing $tool. Install Rust and the system tools first; on Ubuntu/Debian:" >&2
    echo '  sudo apt-get install build-essential gcc-mingw-w64-x86-64-posix curl xz-utils unzip zip file' >&2
    exit 1
  fi
done
./scripts/run.sh --print-godot >/dev/null
mkdir -p "$release_tools"
setup_temp="$(mktemp -d "$release_tools/setup.XXXXXX")"
trap 'rm -rf "$setup_temp"' EXIT

if [[ ! -x "$release_tools/zig-x86_64-linux-$release_zig_version/zig" ]]; then
  zig_archive="zig-x86_64-linux-$release_zig_version.tar.xz"
  curl -fL --retry 3 "https://ziglang.org/download/$release_zig_version/$zig_archive" -o "$setup_temp/$zig_archive"
  # Official checksum: https://ziglang.org/download/index.json
  printf '%s  %s\n' 24aeeec8af16c381934a6cd7d95c807a8cb2cf7df9fa40d359aa884195c4716c \
    "$setup_temp/$zig_archive" | sha256sum --check
  tar -xJf "$setup_temp/$zig_archive" -C "$release_tools"
fi
if [[ "$(cargo-zigbuild --version 2>/dev/null || true)" != "cargo-zigbuild $release_zigbuild_version" ]]; then
  cargo install --locked cargo-zigbuild --version "$release_zigbuild_version" \
    --root "$release_tools" --target-dir "$setup_temp/cargo-build"
fi
rustup target add x86_64-pc-windows-gnu x86_64-apple-darwin aarch64-apple-darwin

templates="$release_tools/data/godot/export_templates/$release_godot_version.stable"
template_files=(linux_debug.x86_64 linux_release.x86_64 windows_debug_x86_64.exe
  windows_release_x86_64.exe windows_debug_x86_64_console.exe
  windows_release_x86_64_console.exe macos.zip version.txt)
missing=false
for template in "${template_files[@]}"; do
  [[ -f "$templates/$template" ]] || missing=true
done
if [[ "$missing" == true ]]; then
  template_archive="Godot_v$release_godot_version-stable_export_templates.tpz"
  curl -fL --retry 3 "https://github.com/godotengine/godot-builds/releases/download/$release_godot_version-stable/$template_archive" \
    -o "$setup_temp/$template_archive"
  # Official 4.7.2 release SHA512-SUMS.txt; extract only the desktop templates.
  printf '%s  %s\n' ca4d71c4d7b81dfc15d1a98baa07534aa95b03fdda78a0075b06672e1648d2e5f40980c9adc28d23e1b92e732ee7bf3461997aa804af74ec2fcd7a93ccb84079 \
    "$setup_temp/$template_archive" | sha512sum --check
  members=("${template_files[@]/#/templates/}")
  mkdir -p "$templates"
  unzip -jo "$setup_temp/$template_archive" "${members[@]}" -d "$templates"
fi
echo 'Local release tools ready. Run: bash scripts/release.sh'
