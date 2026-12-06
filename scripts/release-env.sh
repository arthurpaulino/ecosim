# Shared pins and local cache paths for setup-release.sh and release.sh.
release_godot_version=4.7.2
release_zig_version=0.14.1
release_zigbuild_version=0.24.0
release_tools="$PWD/target/release-tools"
export PATH="$release_tools/bin:$release_tools/zig-x86_64-linux-$release_zig_version:$PATH"
export CARGO_ZIGBUILD_CACHE_DIR="$release_tools/cache/zigbuild"
export ZIG_GLOBAL_CACHE_DIR="$release_tools/cache/zig"
