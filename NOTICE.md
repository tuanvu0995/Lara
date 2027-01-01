# Third-party code and our changes

Lara's own code is under the LGPL 2.1 or later ([COPYING](COPYING)). This file lists the code of others that
Lara builds on, where it comes from, under which licence, and every change we make to it.

## In this repository

| What | Licence | Note |
|---|---|---|
| `tools/patches/mesa-softpipe-copy-quads.patch` | MIT (Mesa's licence) | our patch of Mesa, see below |
| `tools/patches/mesa-softpipe-lazy-tex-cache.patch` | MIT (Mesa's licence) | our patch of Mesa, see below |
| `tools/patches/mesa-surfaceless-zink-fallback.patch` | MIT (Mesa's licence) | our patch of Mesa, see below |

Nothing else in this repository is third-party code. No H.264, H.265 or AAC sources or binaries are in it.

## Fetched or compiled at build time (not in this repository)

| What | Version | Licence | Where from |
|---|---|---|---|
| WPE WebKit | 2.54.4 | LGPL 2.1 (WebCore, JavaScriptCore), BSD 2-clause (WebKit), others listed in its `debian/copyright` | Debian archive, `wpewebkit_2.54.4.orig.tar.xz`, checked against its SHA-256 (`tools/lara-webkit.sh`) |
| Mesa | 26.3.2 | MIT and others listed in its `docs/license.rst` and `licenses/` | Debian archive, `mesa_26.3.2.orig.tar.xz` (`tools/lara-mesa.sh`) |
| the engine tree (GLib, GStreamer, libsoup and the other libraries WebKit loads) | Debian forky | each package's own, kept in its `usr/share/doc/<package>/copyright` | Debian packages unpacked by `tools/lara-engine.py` |
| Rust crate `libc` | 0.2 | MIT or Apache 2.0 | crates.io |
| MeoOS App SDK: the drawing library (`gui/gfx.c`, `gui/gfx_fontdata.c`, `gui/icons12.c`, headers) and `rust/meokit/src/{titletabs,theme_tokens,tz}.rs` | the SDK MeoOS pins at `sdk/` | MIT; the font's glyphs SIL OFL 1.1; the MeoOS logo in the icon table is not under MIT (the SDK's `NOTICE.md`) | compiled from `sdk/` of the MeoOS checkout around Lara by `rust/browser/build.rs` |

The packages built for MeoOS carry these notices: WebKit's `debian/copyright` in
`share/doc/wpewebkit/copyright`, Mesa's licences in `share/doc/mesa/copyright`, and each Debian package's
`copyright` file in the engine tree.

EasyList and EasyPrivacy (<https://easylist.to>, GPL-3.0-or-later or CC BY-SA 3.0 or later) are not in this
repository or in any package: Lara downloads them to the user's machine when the user turns blocking on.

## Our changes

**WebKit**: no patch of its sources. At build time `tools/lara-webkit.sh`

- renames the helper programs to lower case (`wpewebprocess`, `wpenetworkprocess`, `wpegpuprocess`), editing
  `Source/WebKit/PlatformWPE.cmake` and `Source/WebKit/Shared/glib/ProcessExecutablePathGLib.cpp` with `sed`,
  because MeoOS takes no capital letter in a helper's name;
- sets the install folders to `/data/apps/webkit` and switches features off with CMake options: speech
  synthesis, WebXR, gamepads, encrypted media, WebDriver, spelling, ATK, the Wayland and DRM platforms, the
  MiniBrowser, documentation, introspection, the bubblewrap sandbox, journald, libbacktrace, JPEG XL, LCMS,
  sysprof and the Qt API.

**Mesa**: `tools/patches/mesa-softpipe-lazy-tex-cache.patch` makes softpipe create a texture cache when a texture
is first bound to its slot, instead of all 192 when a context is made; WebKit's web process makes about 12
contexts, so this was about 150 MiB of every tab. `tools/patches/mesa-softpipe-copy-quads.patch` draws surfaces that
only copy a texture without softpipe's shader interpreter. `tools/patches/mesa-surfaceless-zink-fallback.patch` lets EGL
without a window system use Zink on a Vulkan driver that cannot share memory by file descriptor.
`tools/lara-mesa.sh` builds Mesa without LLVM.

**Debian's packages**: none changed. `tools/lara-engine.py` leaves out the decoders and encoders of patented
formats (H.264, H.265, AAC): `gstreamer1.0-libav`, `libx264`, `libx265`, `libde265` and the libheif plugins using
them; FFmpeg is not asked for.
