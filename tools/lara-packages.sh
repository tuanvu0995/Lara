#!/bin/sh
# Makes MeoOS's two packages of the browser (docs/browser.md, "Packages"): `webkit`, the engine as a shared library
# of the vendor, and `lara`, the app that depends on it. Runs where the signing key is; nothing else is needed but
# python3 and MeoOS's sdk/tools/c3pkg.py (one that takes PNG icons: MeoOS with ABI 11 or later).
#
#   tools/lara-packages.sh <c3pkg.py> <vendor key> aarch64|x86_64 <library tree> <app.elf> <lara-web> <out dir>
#
# <library tree>: `tools/lara-engine.py library`. <app.elf>: the window (tools/browser-senos.sh) or a test program.
set -eu
[ $# -eq 7 ] || { sed -n 2,8p "$0"; exit 2; }
c3pkg=$1 key=$2 arch=$3 tree=$4 elf=$5 web=$6 out=$7
version=2.54.4       # WebKit's
abi=1                # changes when an app built against the engine before no longer works with it
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/webkit.conf" <<CONF
id = webkit
name = Web engine
version = $version
shared-library = yes
abi = $abi
jit = libexec/wpewebprocess
CONF
python3 "$c3pkg" build --key "$key" --conf "$work/webkit.conf" --files "$tree" --arch "$arch" -o "$out/webkit.c3pkg"
mkdir -p "$work/lara/libexec"
cp "$web" "$work/lara/libexec/lara-web"
if [ -f "$(dirname "$web")/liblara-drm-bridge.so" ]; then
    mkdir -p "$work/lara/lib"
    cp "$(dirname "$web")/liblara-drm-bridge.so" "$work/lara/lib/liblara-drm-bridge.so"
fi
cp "$(dirname "$0")/../rust/browser/lara.png" "$work/icon.png"
cat > "$work/lara.conf" <<CONF
id = lara
name = Lara
version = 0.1.8
icon = icon.png
depends = webkit:$abi >= $version
jit = webkit:libexec/wpewebprocess
accepts = open text/uri-list
CONF
python3 "$c3pkg" build --key "$key" --conf "$work/lara.conf" --elf "$elf" --files "$work/lara" --arch "$arch" \
    -o "$out/lara.c3pkg"
