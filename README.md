# Lara

Lara is the web browser of MeoOS. It has two parts:

- **the window** (`rust/browser`, `rust/browser-core`, Rust): tabs in the title bar, toolbar, address bar,
  menus, downloads, find bar; it draws with MeoOS's drawing library and shows the page the engine painted;
- **the engine process** `lara-web` (`web/lara-web`, C with GLib): runs [WPE WebKit](https://wpewebkit.org/)
  2.54.4 headless and hands the window its frames over a socket.

How it is built, how the two parts talk and what works: [docs/browser.md](docs/browser.md). Some of that
document still says SenOS, the earlier name of MeoOS.

![Lara with three tabs in the title bar, light look](docs/screenshots/tabs-light.png)

![Lara with three tabs in the title bar, dark look](docs/screenshots/tabs-dark.png)

Page shown: Wikipedia, Main Page. Text CC BY-SA 4.0. Taken in QEMU.

![The downloads list open in Lara, dark look](docs/screenshots/downloads-dark.png)

## State

Lara is young and works only on MeoOS (ARM64 and x86-64), where it is tested in QEMU and on one PC. It
loads and draws real sites (Wikipedia, GitHub, Hacker News, MDN), has tabs, downloads, page icons, find in
page, light and dark looks and asks the system before it uses the network. WebKit paints on the CPU
(Mesa's `softpipe`); there is no GPU drawing yet. Missing pieces are listed under "Not done" in
[docs/browser.md](docs/browser.md). A development window for Linux with X11 exists for work on the window
alone.

**It needs MeoOS to build and to run.** This repository is carried by MeoOS as the submodule `lara`: the
window compiles the drawing library of the MeoOS App SDK (`sdk/gui/gfx.c` and friends, MeoOS's submodule `sdk`;
`git submodule update --init sdk senfs`) from the MeoOS checkout around it, and the
packages it runs from (`lara` and the library package `webkit`) are installed by MeoOS's package manager.

## Building

Inside a MeoOS checkout (Lara at `lara/`):

```sh
tools/browser-senos.sh build-browser/senos [x86_64]   # the window for MeoOS (ARM64 unless x86_64)
tools/lara-webkit.sh ...                              # WPE WebKit 2.54.4 and lara-web, in a Debian container
tools/lara-mesa.sh ...                                # Mesa without LLVM, with our softpipe patch
tools/lara-engine.py ...                              # the engine tree from Debian packages
tools/lara-packages.sh ...                            # the MeoOS packages lara and webkit
cargo test --manifest-path rust/browser-core/Cargo.toml
```

The arguments and the containers each script expects are in its first lines and in
[docs/browser.md](docs/browser.md) ("Build", "Our WebKit", "The library package `webkit`"). No prebuilt
packages are published with the source.

## WebKit and our changes to it

WebKit is not in this repository: `tools/lara-webkit.sh` downloads WPE WebKit 2.54.4 from Debian's archive
(`wpewebkit_2.54.4.orig.tar.xz`, checked against its SHA-256) and builds it. The only changes are made at build
time and are listed in [NOTICE.md](NOTICE.md): the helper programs get lower-case names, and some features
are switched off by CMake options. Mesa gets the patches
`tools/patches/mesa-*.patch`.

The engine contains no decoders or encoders of H.264, H.265 or AAC, and this repository holds none of their
sources or binaries; `tools/lara-engine.py` leaves those Debian packages out on purpose.

## Licence

Lara is under the GNU Lesser General Public License, version 2.1 or (at your option) any later version, the
licence of WebKit's WebCore. See [COPYING](COPYING). Third-party code and notices: [NOTICE.md](NOTICE.md).

Copyright (C) 2026 Pixalab Team.
