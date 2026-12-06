#!/usr/bin/env bash
# Capture a rendered still frame using Mesa llvmpipe software OpenGL under Xvfb.
# Usage: scripts/capture-frame.sh [OUTPUT_PNG [SCENARIO_JSON]]
set -euo pipefail
cd "$(dirname "$0")/.."

out_png="${1:-/tmp/ecosim-regression-garden.png}"
scenario="${2:-$PWD/data/living.json}"
mkdir -p "$(dirname "$out_png")"

godot_bin=$(./scripts/run.sh --print-godot)
./scripts/build-viewer.sh

tmp_home=$(mktemp -d)
trap 'rm -rf "$tmp_home"' EXIT
export XDG_CONFIG_HOME="$tmp_home/config" XDG_DATA_HOME="$tmp_home/data" XDG_CACHE_HOME="$tmp_home/cache"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME"

out_abs="$(cd "$(dirname "$out_png")" && pwd)/$(basename "$out_png")"
ECOSIM_CAPTURE_OUT="$out_abs" \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env LIBGL_ALWAYS_SOFTWARE=1 \
  "$godot_bin" --rendering-driver opengl3 --windowed --resolution 1280x720 \
  --path frontend/godot --script res://tests/capture_regression_frame.gd \
  -- --scenario "$scenario"
