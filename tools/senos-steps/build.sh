#!/bin/sh
# Builds the steps for ARM64 with what tools/lara-engine.py unpacked.
# Usage: tools/senos-steps/build.sh <toolchain dir> <sysroot dir> <output directory>
set -eu
tools=$(cd "$1" && pwd)/root
sys=$(cd "$2" && pwd)/root
mkdir -p "$3"
out=$(cd "$3" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
export LD_LIBRARY_PATH="$tools/usr/lib/$(gcc -dumpmachine)" PATH="$tools/usr/bin:$PATH"
gcc=$(ls "$tools"/usr/bin/aarch64-linux-gnu-gcc-[0-9]* | head -1)
inc=
for d in include include/wpe-webkit-2.0 include/wpe-webkit-2.0/wpe-platform include/glib-2.0 \
    lib/aarch64-linux-gnu/glib-2.0/include include/libsoup-3.0 include/wpe-1.0 include/gio-unix-2.0; do
    inc="$inc -isystem $sys/usr/$d"
done
compile() {
    name=$1
    shift
    # shellcheck disable=SC2086
    "$gcc" --sysroot="$sys" -O2 -Wall -Wno-unused-parameter $inc -o "$out/$name" "$src/$name.c" \
        -Wl,-rpath-link,"$sys/usr/lib/aarch64-linux-gnu" "$@"
    echo "built $name"
}
compile s1-glib -lgio-2.0 -lgobject-2.0 -lglib-2.0
compile s2-dlopen -ldl
compile s3-settings -lWPEWebKit-2.0 -lgio-2.0 -lgobject-2.0 -lglib-2.0
compile s4-egl -lEGL -lGLESv2
compile s5-app -lgio-2.0 -lgobject-2.0 -lglib-2.0
compile s5-child
compile s6-page -DAPP_ASKS='"6"'
compile abort-trace -shared -fPIC -ldl
mv "$out/abort-trace" "$out/abort-trace.so"
