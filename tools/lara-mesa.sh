#!/bin/sh
# Builds Mesa for ARM64 without LLVM, with softpipe and Zink (docs/browser.md, "Packaging"), with what
# tools/lara-engine.py unpacked. The source is Debian forky's, checked against its index.
# Usage: tools/lara-mesa.sh <toolchain dir> <sysroot dir> <work dir> <install dir>
set -eu
tools=$(cd "$1" && pwd)/root
sys=$(cd "$2" && pwd)/root
mkdir -p "$3" "$4"
work=$(cd "$3" && pwd)
out=$(cd "$4" && pwd)
version=26.3.2
sum=a517285df253e605b5f5cb3ed600c2b2d44540e32ce46aa118d244bec89b103d
archive=$work/mesa_$version.orig.tar.xz
[ -f "$archive" ] || python3 -I -c 'import sys, urllib.request; urllib.request.urlretrieve(sys.argv[1], sys.argv[2])' \
    "https://deb.debian.org/debian/pool/main/m/mesa/mesa_$version.orig.tar.xz" "$archive"
echo "$sum  $archive" | sha256sum -c -
[ -d "$work/mesa-$version" ] || tar -xJf "$archive" -C "$work"

host=$(gcc -dumpmachine)
export LD_LIBRARY_PATH="$tools/usr/lib/$host"
export PATH="$tools/usr/bin:$PATH"
export PYTHONPATH="$tools/usr/lib/python3/dist-packages"
export M4="$tools/usr/bin/m4" BISON_PKGDATADIR="$tools/usr/share/bison"
gcc=$(ls "$tools"/usr/bin/aarch64-linux-gnu-gcc-[0-9]* | head -1)
gxx=$(ls "$tools"/usr/bin/aarch64-linux-gnu-g++-[0-9]* | head -1)
cat > "$work/cross.ini" <<INI
[binaries]
c = ['$gcc', '--sysroot=$sys']
cpp = ['$gxx', '--sysroot=$sys']
ar = '$tools/usr/bin/aarch64-linux-gnu-ar'
strip = '$tools/usr/bin/aarch64-linux-gnu-strip'
pkg-config = '$tools/usr/bin/pkgconf'
[built-in options]
c_link_args = ['-Wl,-rpath-link,$sys/usr/lib/aarch64-linux-gnu']
cpp_link_args = ['-Wl,-rpath-link,$sys/usr/lib/aarch64-linux-gnu']
[properties]
sys_root = '$sys'
pkg_config_libdir = ['$sys/usr/lib/aarch64-linux-gnu/pkgconfig', '$sys/usr/share/pkgconfig']
[host_machine]
system = 'linux'
cpu_family = 'aarch64'
cpu = 'aarch64'
endian = 'little'
INI
rm -rf "$work/build"
python3 "$tools/usr/bin/meson" setup "$work/build" "$work/mesa-$version" --cross-file "$work/cross.ini" \
    --prefix=/usr --libdir=lib/aarch64-linux-gnu --buildtype=release -Dllvm=disabled -Dgallium-drivers=softpipe,zink \
    -Dvulkan-drivers= -Dplatforms= -Dglx=disabled -Degl=enabled -Dgles1=disabled -Dgles2=enabled -Dgbm=enabled \
    -Dglvnd=enabled -Dvideo-codecs= -Dvalgrind=disabled -Dlibunwind=disabled -Dlmsensors=disabled -Dxmlconfig=disabled \
    > "$work/setup.log" 2>&1 || { tail -30 "$work/setup.log"; exit 1; }
"$tools/usr/bin/ninja" -C "$work/build" -j "${JOBS:-4}" > "$work/ninja.log" 2>&1 || { grep -m8 -A3 -E "error|FAILED" "$work/ninja.log"; exit 1; }
DESTDIR=$out python3 "$tools/usr/bin/meson" install -C "$work/build" --strip > "$work/install.log" 2>&1
du -sh "$out"
find "$out" -name '*.so*' -type f | sed "s|$out||"
