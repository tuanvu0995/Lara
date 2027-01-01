#!/bin/sh
# Builds lara-web, the engine process of Lara (docs/browser.md), on a Linux with a C compiler, pkg-config and
# libwpewebkit-2.0-dev 2.54 or later. Usage: tools/lara-web.sh <output directory> [--compile-only]
# --compile-only makes the object files and links nothing: it needs the headers only.
set -eu
out=${1:?usage: tools/lara-web.sh <output directory> [--compile-only]}
root=$(cd "$(dirname "$0")/.." && pwd)
packages="wpe-webkit-2.0 wpe-platform-2.0 glib-2.0 gio-unix-2.0"
# LARA_CFLAGS and LARA_LIBS: flags to use instead of pkg-config's, for unpacked headers and libraries.
cflags=${LARA_CFLAGS:-$(pkg-config --cflags $packages)}
mkdir -p "$out"
objects=
for name in main platform views ask logins downloads sites; do
    # shellcheck disable=SC2086
    ${CC:-cc} -std=gnu11 -O2 -Wall -Wextra -Werror -Wno-unused-parameter $cflags \
        -c "$root/web/lara-web/$name.c" -o "$out/$name.o"
    objects="$objects $out/$name.o"
done
[ "${2:-}" = --compile-only ] && { echo "compiled, not linked: $out"; exit 0; }
# shellcheck disable=SC2046,SC2086
${CC:-cc} -o "$out/lara-web" $objects ${LARA_LIBS:-$(pkg-config --libs $packages)}
# The libdrm functions that meo-vulkan's libdrm.so.2 does not have yet, for GPU drawing (docs/browser.md).
${CC:-cc} -std=gnu11 -O2 -Wall -Wextra -Werror -fPIC -shared -o "$out/liblara-drm-bridge.so" \
    "$root/web/lara-web/drm-bridge.c"
ls -l "$out/lara-web" "$out/liblara-drm-bridge.so"
