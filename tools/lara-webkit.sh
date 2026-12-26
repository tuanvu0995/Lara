#!/bin/sh
# Builds Lara's own WPE WebKit (docs/browser.md, "Our WebKit") and lara-web against it, inside a Debian forky
# container of the architecture to build for (arm64 or amd64; no cross compiler). The source is Debian's, checked
# against the checksums of its .dsc. Lara's repository is mounted at /lara, a work folder at /work:
#
#   docker run --rm --cpus 32 -v <work>:/work -v <Lara>:/lara:ro debian:forky-slim sh /lara/tools/lara-webkit.sh 32
#   container run --rm -c 7 -m 20G -v <work>:/work -v <Lara>:/lara debian:forky-slim sh /lara/tools/lara-webkit.sh 6
#
# Result: /work/out/data/apps/webkit, the engine as MeoOS's library package `webkit` lays it out (lib/, libexec/
# with the processes under lower-case names, share/), and /work/lara-web/lara-web. tools/lara-engine.py adds the
# libraries it needs. Logs in /work/*.log. Argument: parallel jobs (default 4).
set -eu
jobs=${1:-4}
version=2.54.4
orig_sum=1c26f099933666c14a87424907a67b0cb08263e8ea7c7065af644817c05051f7
debian_sum=d4387de103e9ff87273b8c277e9ef4b08ccc1fa55d0b95b2a522f272ec8174b3
pool=https://deb.debian.org/debian/pool/main/w/wpewebkit
# The library package `webkit` is installed in /data/apps/webkit; an app that depends on it starts its helpers
# from there (MeoOS docs/packages.md, "Dependencies: shared libraries")
prefix=/data/apps/webkit
libexec=$prefix/libexec
export DEBIAN_FRONTEND=noninteractive

apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential devscripts equivs xz-utils ca-certificates curl \
    pkgconf > /work/deps.log 2>&1
cd /work
for file in "wpewebkit_$version.orig.tar.xz $orig_sum" "wpewebkit_$version-1.debian.tar.xz $debian_sum"; do
    set -- $file
    [ -f "$1" ] || curl -fsSLo "$1" "$pool/$1"
    echo "$2  $1" | sha256sum -c - > /dev/null
done
mkdir -p /tmp/src
tar -xJf "wpewebkit_$version-1.debian.tar.xz" -C /tmp/src
mk-build-deps -i -r -t 'apt-get -y -qq --no-install-recommends' /tmp/src/debian/control >> /work/deps.log 2>&1
# what WebRTC through GStreamer needs beyond Debian's build
apt-get install -y -qq --no-install-recommends libssl-dev libgstreamer-plugins-bad1.0-dev >> /work/deps.log 2>&1

# The source unpacks inside the container: some of its files cannot be written to a Mac's shared folder.
mkdir -p /build
tar -xJf "/work/wpewebkit_$version.orig.tar.xz" -C /build
src=/build/wpewebkit-$version
for name in WebProcess NetworkProcess GPUProcess; do
    lower=$(echo "wpe$name" | tr A-Z a-z)
    sed -i "s/set(${name}_OUTPUT_NAME WPE$name)/set(${name}_OUTPUT_NAME $lower)/" "$src/Source/WebKit/PlatformWPE.cmake"
    sed -i "s/findWebKitProcess(\"WPE$name\"_s)/findWebKitProcess(\"$lower\"_s)/" \
        "$src/Source/WebKit/Shared/glib/ProcessExecutablePathGLib.cpp"
    grep -q "findWebKitProcess(\"$lower\"_s)" "$src/Source/WebKit/Shared/glib/ProcessExecutablePathGLib.cpp"
done

# Left out: speech, WebXR, gamepads, DRM-protected media, WebDriver, spelling, accessibility through ATK, the
# Wayland and DRM platforms (MeoOS draws through the headless one). Kept: what Meet and Discord use, WebRTC,
# WebCodecs, WebAssembly, AVIF and WOFF2.
cmake -S "$src" -B /build/build -G Ninja -DPORT=WPE -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=$prefix \
    -DCMAKE_INSTALL_LIBDIR=lib -DLIB_INSTALL_DIR=$prefix/lib -DLIBEXEC_INSTALL_DIR="$libexec" \
    -DCMAKE_C_FLAGS=-g0 -DCMAKE_CXX_FLAGS=-g0 \
    -DENABLE_SPEECH_SYNTHESIS=OFF -DUSE_FLITE=OFF -DENABLE_WEBXR=OFF -DENABLE_GAMEPAD=OFF \
    -DENABLE_ENCRYPTED_MEDIA=OFF -DENABLE_WEBDRIVER=OFF -DENABLE_API_TESTS=OFF -DENABLE_MINIBROWSER=OFF \
    -DENABLE_DOCUMENTATION=OFF -DENABLE_INTROSPECTION=OFF -DENABLE_BUBBLEWRAP_SANDBOX=OFF \
    -DENABLE_JOURNALD_LOG=OFF -DUSE_LIBBACKTRACE=OFF -DUSE_JPEGXL=OFF -DUSE_LCMS=OFF -DENABLE_SPELLCHECK=OFF \
    -DUSE_ATK=OFF -DUSE_SYSPROF_CAPTURE=OFF -DENABLE_WPE_PLATFORM_WAYLAND=OFF -DENABLE_WPE_PLATFORM_DRM=OFF \
    -DENABLE_WPE_QT_API=OFF -DENABLE_MEDIA_STREAM=ON -DENABLE_WEB_RTC=ON -DUSE_GSTREAMER_WEBRTC=ON \
    -DENABLE_WEB_CODECS=ON > /work/configure.log 2>&1
nice ninja -C /build/build -j"$jobs" > /work/ninja.log 2>&1
rm -rf /work/out
DESTDIR=/work/out ninja -C /build/build install > /work/install.log 2>&1
find /work/out -name '*.so*' -type f -exec strip --strip-unneeded {} +
find "/work/out$libexec" -type f -exec strip --strip-unneeded {} +
# what only a build against it needs
rm -rf "/work/out$prefix/include" "/work/out$prefix/lib/pkgconfig" "/work/out$prefix/lib/cmake"
# WebKit's copyright notices, as Debian ships them (the libraries beside it keep theirs: tools/lara-engine.py)
mkdir -p "/work/out$prefix/share/doc/wpewebkit"
cp /tmp/src/debian/copyright "/work/out$prefix/share/doc/wpewebkit/copyright"

# lara-web, against the engine just built (installed into the container too, for pkg-config)
ninja -C /build/build install > /dev/null
# MeoOS has no loader for Linux programs: lara-web names the one in the library package (lara-engine.py library
# does the same for the engine's programs)
loader=$(basename "$(ls /lib64/ld-linux-x86-64.so.2 /lib/ld-linux-aarch64.so.1 2>/dev/null | head -1)")
export PKG_CONFIG_PATH=$prefix/lib/pkgconfig
LARA_LIBS="$(pkg-config --libs wpe-webkit-2.0 wpe-platform-2.0 glib-2.0 gio-unix-2.0) \
    -Wl,--dynamic-linker=$prefix/lib/$loader" sh /lara/tools/lara-web.sh /tmp/lara-web > /work/lara-web.log 2>&1
mkdir -p /work/lara-web
cp /tmp/lara-web/lara-web /work/lara-web/
strip /work/lara-web/lara-web
du -sh /work/out /work/lara-web/lara-web
