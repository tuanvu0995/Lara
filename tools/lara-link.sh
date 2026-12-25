#!/bin/sh
# Links lara-web for ARM64 on a machine that is not ARM64 Debian, with what tools/lara-engine.py unpacked.
# Usage: tools/lara-link.sh <toolchain dir> <sysroot dir> <output directory>
set -eu
tools=$(cd "$1" && pwd)/root
sys=$(cd "$2" && pwd)/root
out=$3
root=$(cd "$(dirname "$0")/.." && pwd)
gcc=$(ls "$tools"/usr/bin/aarch64-linux-gnu-gcc-[0-9]* | head -1)
# the unpacked compiler's own libraries, and the assembler and linker beside it
export LD_LIBRARY_PATH="$tools/usr/lib/$(gcc -dumpmachine)${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export PATH="$tools/usr/bin:$PATH"
cflags=
for d in include include/wpe-webkit-2.0 include/wpe-webkit-2.0/wpe-platform include/glib-2.0 \
    lib/aarch64-linux-gnu/glib-2.0/include include/libsoup-3.0 include/wpe-1.0 include/gio-unix-2.0; do
    cflags="$cflags -isystem $sys/usr/$d"
done
export CC="$gcc --sysroot=$sys"
export LARA_CFLAGS="$cflags"
export LARA_LIBS="-Wl,-rpath-link,$sys/usr/lib/aarch64-linux-gnu -lWPEWebKit-2.0 -lsoup-3.0 -lgio-2.0 -lgobject-2.0 -lglib-2.0"
exec sh "$root/tools/lara-web.sh" "$out"
