#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

find_godot() {
  local candidates=() candidate binary version
  if [[ -n ${GODOT_BIN:-} ]]; then
    candidates+=("$GODOT_BIN")
  else
    shopt -s nullglob
    candidates+=(godot godot4 Godot
      "$HOME"/apps/godot/Godot_v4.7*-stable_linux.x86_64
      "$HOME"/apps/Godot_v4.7*-stable_linux.x86_64
      "$HOME"/.local/bin/Godot_v4.7*-stable_linux.x86_64
      /opt/godot/Godot_v4.7*-stable_linux.x86_64)
  fi
  for candidate in "${candidates[@]}"; do
    binary=$(command -v "$candidate") || continue
    [[ -f $binary && -x $binary ]] || continue
    version=$("$binary" --version 2>/dev/null) || continue
    if [[ $version == 4.7.* ]]; then
      printf '%s\n' "$binary"
      return 0
    fi
  done
  echo 'Could not find Godot 4.7. Set GODOT_BIN to the path of your Godot executable.' >&2
  return 1
}

godot_bin=$(find_godot)
if [[ ${1:-} == --print-godot ]]; then
  printf '%s\n' "$godot_bin"
  exit 0
fi
if [[ ${1:-} == --no-build ]]; then
  shift
  ./scripts/build-viewer.sh --no-build
else
  ./scripts/build-viewer.sh --if-needed
fi
exec "$godot_bin" --path frontend/godot "$@"
