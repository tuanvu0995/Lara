#!/bin/sh
# Builds Mesa without LLVM, with softpipe and Zink (docs/browser.md, "Packaging"), with what
# tools/lara-engine.py unpacked, and our patches (tools/patches/mesa-*.patch). The source is Debian forky's,
# checked against its index. ARCH: aarch64 (the default) or x86_64.
# Usage: [ARCH=x86_64] tools/lara-mesa.sh <toolchain dir> <sysroot dir> <work dir> <install dir>
set -eu
arch=${ARCH:-aarch64}
case $arch in aarch64|x86_64) ;; *) echo "ARCH: aarch64 or x86_64, not $arch"; exit 1;; esac
triplet=$arch-linux-gnu
patches=$(cd "$(dirname "$0")/patches" && pwd)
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
rm -rf "$work/mesa-$version"
tar -xJf "$archive" -C "$work"
for patch in "$patches"/mesa-*.patch; do patch -d "$work/mesa-$version" -p1 < "$patch" > /dev/null; done

host=$(gcc -dumpmachine)
export LD_LIBRARY_PATH="$tools/usr/lib/$host"
export PATH="$tools/usr/bin:$PATH"
export PYTHONPATH="$tools/usr/lib/python3/dist-packages"
export M4="$tools/usr/bin/m4" BISON_PKGDATADIR="$tools/usr/share/bison"
# the toolchain's cross compiler, or the machine's own when it builds for itself
gcc=$(ls "$tools"/usr/bin/$triplet-gcc-[0-9]* 2>/dev/null | head -1 || true)
gxx=$(ls "$tools"/usr/bin/$triplet-g++-[0-9]* 2>/dev/null | head -1 || true)
[ -n "$gcc" ] || gcc=$(command -v $triplet-gcc)
[ -n "$gxx" ] || gxx=$(command -v $triplet-g++)
binutils=$(dirname "$gcc")
cat > "$work/cross.ini" <<INI
[binaries]
c = ['$gcc', '--sysroot=$sys']
cpp = ['$gxx', '--sysroot=$sys']
ar = '$binutils/$triplet-ar'
strip = '$binutils/$triplet-strip'
pkg-config = '$tools/usr/bin/pkgconf'
[built-in options]
c_link_args = ['-Wl,-rpath-link,$sys/usr/lib/$triplet']
cpp_link_args = ['-Wl,-rpath-link,$sys/usr/lib/$triplet']
[properties]
sys_root = '$sys'
pkg_config_libdir = ['$sys/usr/lib/$triplet/pkgconfig', '$sys/usr/share/pkgconfig']
[host_machine]
system = 'linux'
cpu_family = '$arch'
cpu = '$arch'
endian = 'little'
INI
rm -rf "$work/build"
python3 "$tools/usr/bin/meson" setup "$work/build" "$work/mesa-$version" --cross-file "$work/cross.ini" \
    --prefix=/usr --libdir=lib/$triplet --buildtype=release -Dllvm=disabled -Dgallium-drivers=softpipe,zink \
    -Dvulkan-drivers= -Dplatforms= -Dglx=disabled -Degl=enabled -Dgles1=disabled -Dgles2=enabled -Dgbm=enabled \
    -Dglvnd=enabled -Dvideo-codecs= -Dvalgrind=disabled -Dlibunwind=disabled -Dlmsensors=disabled -Dxmlconfig=disabled \
    > "$work/setup.log" 2>&1 || { tail -30 "$work/setup.log"; exit 1; }
"$tools/usr/bin/ninja" -C "$work/build" -j "${JOBS:-4}" > "$work/ninja.log" 2>&1 || { grep -m8 -A3 -E "error|FAILED" "$work/ninja.log"; exit 1; }
DESTDIR=$out python3 "$tools/usr/bin/meson" install -C "$work/build" --strip > "$work/install.log" 2>&1
# the licence notices travel with the package, where tools/lara-engine.py keeps them (share/doc/<name>/copyright)
mkdir -p "$out/usr/share/doc/mesa"
{ echo "Mesa $version, built by Lara's tools/lara-mesa.sh with these patches: $(cd "$patches" && echo mesa-*.patch)"
  echo; cat "$work/mesa-$version/docs/license.rst"
  for licence in $(cd "$work/mesa-$version" && find licenses -type f | sort); do
      printf '\n\n%s\n\n' "== $licence"; cat "$work/mesa-$version/$licence"; done; } > "$out/usr/share/doc/mesa/copyright"
du -sh "$out"
find "$out" -name '*.so*' -type f | sed "s|$out||"
