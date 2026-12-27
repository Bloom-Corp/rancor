#!/usr/bin/env bash
# Builds libghostty-vt, the engine under Rancor's terminal, from its published source.
# Needs only Git Bash and about 1 GB of room while it works. What stays is vendor/ghostty-vt-<version>.
#   bash tools/ghostty.sh [x64|arm64]      for which computers; without a word those like this one
set -euo pipefail
v=1.1.0
zig=0.17.0
root="$(cd "$(dirname "$0")/.." && pwd)"
for="${1:-${PROCESSOR_ARCHITEW6432:-${PROCESSOR_ARCHITECTURE:-x64}}}"
case "${for,,}" in
    x64 | amd64) cpu=x86_64 out="$root/vendor/ghostty-vt-$v" ;;
    arm64) cpu=aarch64 out="$root/vendor/ghostty-vt-$v-arm64" ;;
    *) echo "x64 or arm64?" >&2; exit 1 ;;
esac
# What this computer itself is; an emulated shell would say something else.
case "$(MSYS_NO_PATHCONV=1 reg query 'HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment' /v PROCESSOR_ARCHITECTURE)" in
    *ARM64*) tool=zig-aarch64-windows-$zig sum=0a59d91fa1cb40cf068e9b0954434ce973500c7a2ea749f1e01af62cdab52d26 ;;
    *) tool=zig-x86_64-windows-$zig sum=b5663f69581dcf391293fbf16c06cb80d81d806545ce618b4d0bab7f0eb8c428 ;;
esac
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
fetch "https://ziglang.org/download/$zig/$tool.zip" "$sum"
tar -xzf "libghostty-vt-$v.tar.gz"
tar -xzf "libghostty-vt-$v-deps.tar.gz"
# The tar of Windows reads zip files as well, and unlike unzip it is always there.
"$(cygpath "$SYSTEMROOT")/System32/tar.exe" -xf "$tool.zip"
here="$(cygpath -m "$work")"
mkdir -p global local
if [ "$cpu" = aarch64 ]; then
    # For other computers than this one Zig has to be told where the C library is.
    pf="$(cygpath "${PROGRAMFILES} (x86)")"
    msvc=
    while read -r vs; do
        for d in "$(cygpath "$vs")"/VC/Tools/MSVC/*/; do
            [ ! -f "${d}lib/arm64/libcmt.lib" ] || msvc="$d"
        done
    done < <("$pf/Microsoft Visual Studio/Installer/vswhere.exe" -products '*' -property installationPath | tr -d '\r')
    [ -n "$msvc" ] || { echo "The ARM64 build tools of Visual Studio are not here." >&2; exit 1; }
    kit="$pf/Windows Kits/10"
    sdk="$(ls -d "$kit"/Lib/*/um/arm64 | sort -V | tail -1 | sed 's|.*/Lib/\([^/]*\)/.*|\1|')"
    {
        echo "include_dir=$(cygpath -w "$kit/Include/$sdk/ucrt")"
        echo "sys_include_dir=$(cygpath -w "${msvc}include")"
        echo "crt_dir=$(cygpath -w "$kit/Lib/$sdk/ucrt/arm64")"
        echo "msvc_lib_dir=$(cygpath -w "${msvc}lib/arm64")"
        echo "kernel32_lib_dir=$(cygpath -w "$kit/Lib/$sdk/um/arm64")"
        echo "gcc_dir="
        echo "darwin_sdk_dir="
    } > libc.txt
    export ZIG_LIBC="$here/libc.txt"
fi
cd "libghostty-vt-$v"
# Each function by itself, so that the linker leaves out what the terminal does not use: more than half of it.
sed -i 's/^        lib.bundle_compiler_rt = true;$/&\n        lib.link_function_sections = true;\n        lib.link_data_sections = true;/' src/build/GhosttyLibVt.zig
grep -q link_function_sections src/build/GhosttyLibVt.zig
ZIG_GLOBAL_CACHE_DIR="$here/global" ZIG_LOCAL_CACHE_DIR="$here/local" "../$tool/zig.exe" build \
    --prefix "$here/out" --system "../libghostty-vt-$v-deps" \
    -Doptimize=ReleaseFast -Dcpu=baseline -Dstrip=true -Dtarget=$cpu-windows-msvc
mkdir -p "$out"
cp "$work/out/lib/ghostty-vt-static.lib" LICENSE "$out/"
echo "built: $out"
