#!/usr/bin/env bash
# Builds libghostty-vt, the engine under Rancor's terminal, from its published source.
# Needs only Git Bash and about 1 GB of room while it works. What stays is vendor/ghostty-vt-<version>.
set -euo pipefail
v=1.1.0
zig=0.17.0
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/vendor/ghostty-vt-$v"
[ -f "$out/ghostty-vt-static.lib" ] && { echo "already here: $out"; exit 0; }
work="$(mktemp -d)"
trap 'rm -rf "${work:?}"' EXIT
cd "$work"
fetch() { # address, sum
    curl -fsSL --retry 3 -o "${1##*/}" "$1"
    echo "$2  ${1##*/}" | sha256sum -c -
}
from="https://release.files.ghostty.org/libghostty-vt/$v"
fetch "$from/libghostty-vt-$v.tar.gz" e6bc7f1299b57c74c61fbf8d8a05cc102974d0a848731dae568bb7a362eee570
fetch "$from/libghostty-vt-$v-deps.tar.gz" a4165a3ad16193a0740eb77d1b1379d43cfd90f42d42a89bf74ce21794eb5ac8
fetch "https://ziglang.org/download/$zig/zig-x86_64-windows-$zig.zip" b5663f69581dcf391293fbf16c06cb80d81d806545ce618b4d0bab7f0eb8c428
tar -xzf "libghostty-vt-$v.tar.gz"
tar -xzf "libghostty-vt-$v-deps.tar.gz"
# The tar of Windows reads zip files as well, and unlike unzip it is always there.
"$(cygpath "$SYSTEMROOT")/System32/tar.exe" -xf "zig-x86_64-windows-$zig.zip"
here="$(cygpath -m "$work")"
mkdir -p global local
cd "libghostty-vt-$v"
# Each function by itself, so that the linker leaves out what the terminal does not use: more than half of it.
sed -i 's/^        lib.bundle_compiler_rt = true;$/&\n        lib.link_function_sections = true;\n        lib.link_data_sections = true;/' src/build/GhosttyLibVt.zig
grep -q link_function_sections src/build/GhosttyLibVt.zig
ZIG_GLOBAL_CACHE_DIR="$here/global" ZIG_LOCAL_CACHE_DIR="$here/local" "../zig-x86_64-windows-$zig/zig.exe" build \
    --prefix "$here/out" --system "../libghostty-vt-$v-deps" \
    -Doptimize=ReleaseFast -Dcpu=baseline -Dstrip=true -Dtarget=x86_64-windows-msvc
mkdir -p "$out"
cp "$work/out/lib/ghostty-vt-static.lib" LICENSE "$out/"
echo "built: $out"
