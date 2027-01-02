# Lara

Lara is the web browser of MeoOS: a window of our own around the engine of [WPE WebKit](https://wpewebkit.org).

**State (2026-12-25).** The engine was changed from Ladybird to WPE WebKit by the owner's decision: the sites
in daily use (YouTube, GitHub, Claude, ClickUp) matter more than size, and the engine is downloaded with the app.
This document is the design of the WebKit build. The window is written and runs; the engine process, `lara-web`,
is written but **has not been linked or run**: no page has been shown through it. Nothing of the engine runs on MeoOS. Lara is not part of the
system image and `make` does not build it.

## Processes

```
lara            window, tabs, address bar, menus, downloads list, settings    (Rust, static; a MeoOS window)
  |  socket pair (SOCK_SEQPACKET), pictures in shared memory
lara-web        WebKit's "UI process": one web view per tab, and a WPE platform of our own    (C, glibc)
  |  WebKit's own IPC
  +-- WPENetworkProcess     network, cookies, cache
  +-- WPEWebProcess (n)     pages: HTML, CSS, JavaScript, painting, media
```

`lara` never links WebKit. A crash in the engine leaves the window standing, the window stays a small static
program, and everything that depends on glibc and GLib is in one place. `lara-web` adds a few MB to what WebKit's
UI process costs by itself (**assumed**, not measured).

`lara-web` implements the **WPE Platform** interface (`wpe-platform-2.0`): a `WPEDisplay` whose views have no
screen. WebKit hands each finished frame to `render_buffer`; `lara-web` copies the changed rectangles into memory
shared with `lara`. It needs WPE WebKit 2.54 or later (Debian forky: `libwpewebkit-2.0-dev`, `2.54.4`).

## Layout

| Path | Content |
|---|---|
| `rust/browser-core/` | pure logic, no dependencies, tested on the build machine: tabs, address text, window layout, input events, menus, the downloads list, search, settings, load errors |
| `rust/browser/src/app/` | what the user's input does, and when to draw (`mod.rs`), the clipboard, the menus, the downloads and the settings; the boxes over a page (`asks.rs`), suggestions (`suggest.rs`), History, Bookmarks and Settings (`own_pages.rs`), tooltips, the pointer and what ties these to the core (`more.rs`) |
| `rust/browser/src/engine/` | the connection to `lara-web`: the protocol, the views' state and the shared pictures |
| `rust/browser/src/chrome.rs`, `popup.rs`, `gfx.rs`, `theme.rs` | drawing: tab strip, toolbar, views in place of a page, menus, with the system's drawing library and design tokens |
| `rust/browser/src/platform/` | the `Window` trait, its X11 form (for development on Linux) and its MeoOS form |
| `web/lara-web/` | the engine process: `protocol.h`, the WPE platform (`platform.c`), the web views (`views.c`), what pages ask (`ask.c`), sign-in forms (`logins.c`), `main.c` |
| `rust/browser/lara.png` | the app icon: one drawing for each of the sizes 16, 24, 32, 48 and 96, side by side, as the SDK's `sdk/tools/c3pkg.py` reads it |

## Protocol between `lara` and `lara-web`

One `SOCK_SEQPACKET` socket pair; `lara` starts `lara-web` with its end as descriptor 3. One message is one
packet of at most 64 KiB: a header `{u32 type, u32 view, u32 value[4]}` in the machine's byte order, followed by
bytes (UTF-8 text) where the message has any. Both ends are built together, so there is no version negotiation
beyond `HELLO`, which carries the protocol number; `lara` refuses another number. Unknown message types are
ignored. `web/lara-web/protocol.h` is the list; `rust/browser/src/engine/protocol.rs` repeats it.

`lara` chooses view numbers from 1 up. Views that a page opens are numbered by `lara-web` from `0x80000000` up, so
neither side waits for the other.

| `lara` sends | Meaning |
|---|---|
| `CREATE`, `DESTROY`, `ADOPT` | a new tab's view and its size; end it; take a view that a page opened |
| `RESIZE`, `SHOW`, `FOCUS` | size of the page area; shown or hidden; keyboard focus |
| `LOAD`, `GO`, `RELOAD`, `STOP` | navigation |
| `POINTER`, `SCROLL`, `KEY` | input, in the page area's coordinates; keys as X keysyms |
| `SWIPE` | a trackpad's travel in pixels: `lara` adds up the events that are waiting together, and the page moves by exactly that, with no animation of WebKit's and no momentum but the system's |
| `EDIT`, `CLIPBOARD` | cut, copy, paste, select all; the clipboard's text, for the paste that follows |
| `FRAME_DONE` | the last picture was taken over: the surface may be written again |
| `SAVE`, `CANCEL`, `RETRY` | downloads |
| `ZOOM` | the page's size in percent |
| `ANSWER` | the answer to `ASK`: its request number, accepted or not, the chosen row, and the typed text, `name` and `password`, or the file's path |
| `SUGGEST` | the https address of a search engine's suggestions, and a serial |
| `CLEAR` | forget cookies, site data and caches |
| `MUTE`, `SAVE_PAGE` | silence a page; write it to a file (MHTML) |
| `PAUSE`, `RESUME` | a download |
| `FIND` | find a text, the next or previous match, or stop |
| `UNFULLSCREEN` | the window left full screen: the page leaves it too |
| `FOLDER` | the answer to `WHERE`: may a download go to the Downloads folder |
| `THEME` | the system's look: pages see `prefers-color-scheme` dark or light |
| `POLICY` | per host: may it open windows and play sound by itself, and may it post notifications |
| `CLEAR_SITE` | forget one host's cookies and site data |
| `SLEEP`, `WAKE` | give up a tab's page, load it again ([sleeping tabs](#sleeping-tabs)) |
| `FILTER`, `FETCH` | the block rules, and fetching a block list ([tracker blocking](#blocking-trackers-and-ads), off by default) |
| `LOGIN_FILL`, `LOGIN_CHECK` | fill the sign-in form last offered, if its document is of the origin given; is a password field still shown ([passwords](#passwords)) |

| `lara-web` sends | Meaning |
|---|---|
| `HELLO` | protocol number |
| `SURFACE` + descriptor | a `memfd` of `width x height` pixels (`0xAARRGGBB`) for a view; replaces the one before |
| `FRAME` | a rectangle of the surface changed |
| `TITLE`, `URL`, `LOADING`, `PROGRESS`, `HISTORY`, `LINK` | state of a view |
| `FAILED`, `CRASHED` | the load failed (and whether the certificate was refused); the web process ended |
| `OPENED`, `CLOSED` | a page opened or closed a view |
| `MENU` | a right click: what is under it (link, picture, selection, text field) with the addresses |
| `COPIED` | the page put text on the clipboard |
| `DOWNLOAD` | a download's state |
| `ICON` | the page's icon, 12x12 pixels for its tab, or none |
| `FOUND` | how many times the text of `FIND` is in the page |
| `FULLSCREEN` | the page entered (1) or left (0) full screen |
| `WHERE` | a download waits: may it go to the Downloads folder (lara asks the user's permission) |
| `ASK`, `ASK_GONE` | a page or server asks and waits (alert, confirm, prompt, leave, sign-in, drop-down list, file); no longer |
| `CURSOR` | the CSS name of the pointer's shape over the page |
| `TOOLTIP` | the title of what is under the pointer |
| `SUGGESTIONS` | what the search engine answered to `SUGGEST` |
| `AUDIO` | the page plays sound, or is muted |
| `SAVED` | the page of `SAVE_PAGE` was written, or not |
| `NOTIFICATION` | a page posts a notification: title and text |
| `FETCHED`, `FILTERED` | a block list was fetched; the block rules are in use |
| `SLEPT` | the page of `SLEEP` is given up, or stays because something in it would be lost |
| `LOGIN_FIELD`, `LOGIN_SENT`, `LOGIN_CHECKED` | a click in a sign-in field; a sign-in form the user sent; whether a password field is shown ([passwords](#passwords)) |

Rules:

- **One picture in the surface, one frame ahead.** After `FRAME`, `lara-web` does not touch the surface until
  `FRAME_DONE`. WebKit may draw the next frame as soon as the last one is copied into the surface; that frame waits in
  `lara-web` for `FRAME_DONE`, and WebKit draws no further one before it is copied. A slow window therefore slows the
  page down instead of queueing; what is on screen can be one frame older than without this.
- **One clock rate.** `lara` takes frames every 16.667 ms. `lara-web` gives WebKit a screen whose clock ticks at the
  same rate, at absolute times. Without a screen WebKit counts 16 ms plus its own work, and the two drift apart. The
  screen's size comes from `lara` in `LARA_SCREEN` (`<width>x<height>`); pages see it as `screen.width` and
  `screen.height`. Without it (X11) WebKit uses its own timer.
- **`lara-web` is not trusted by `lara`** more than a web page deserves: sizes are checked against the file's size
  before it is mapped, texts are cut to their limits, a view number that does not exist is ignored.
- **Questions of a page** go to `lara` (`ASK`), which draws them and answers; see [Questions of a page](#questions-of-a-page).
  Of the permissions only notifications are asked about ([Sites](#what-sites-may-do)); camera, microphone, location
  and the rest are refused by `lara-web`.

## User agent

```
Mozilla/5.0 (X11; Linux aarch64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15 Lara/1.0
```

`lara-web` takes WebKit's own string, so the versions follow the engine, and changes two things: ` Lara/1.0` is added
at the end (the owner's wish, 2026-12-25), and the system's name reads `Linux`. WebKit takes that name from `uname()`,
which on MeoOS answers `c3os` (**seen** in MeoOS: `X11; c3os aarch64`); sites may treat an unknown system as a bot.
The kernel's `uname` is not changed for this.

**To test once Lara runs:** YouTube, GitHub, ClickUp and claude.ai. If one refuses the suffix, it is dropped. What was
tried so far used the string without it: `claude.ai/login` asks a person to tick "Verify you are human" and, once
ticked, shows the sign-in page (WPE on Linux in a window, one try).

## Build

Needed on Linux (arm64): Rust and a C compiler; for the engine `libwpewebkit-2.0-dev`
2.54, `libglib2.0-dev`, `libsoup-3.0-dev`; for the development window `libx11-dev`.

```sh
tools/lara-web.sh build-browser/web          # builds lara-web
cd rust/browser && cargo build --release     # builds lara (X11)
LARA_WEB=$PWD/../../build-browser/web/lara-web ./target/release/lara https://example.com
tools/browser-senos.sh build-browser/senos [x86_64]   # builds lara for MeoOS (static; ARM64 unless x86_64)
```

```
lara [--light | --dark] [--size WIDTHxHEIGHT] [--no-engine] [ADDRESS...]
```

`LARA_WEB` overrides the path of `lara-web`. One tab is opened per address. The look is the system's (on MeoOS
`ui.dark`, followed live through `WIN_EV_THEME`; elsewhere dark) unless `--light` or `--dark` fixes it; the size
is 718x433: the content of the design's 720x460 window. The window's title is the page's title alone.

Tests of the pure logic: `cargo test --manifest-path rust/browser-core/Cargo.toml`.

## On MeoOS

The window part is built with the `senos` feature as a static-PIE program and runs today, without an engine:
window, tabs, address field, menus, downloads list, Settings tab, both themes (checked in QEMU, 2026-12-25, with
the Ladybird-era build, about 3.8 MB of memory). It lacks the clipboard when run by path (the sandbox denies it
until it is a package that asks).

`lara-web` and WebKit are dynamic glibc programs. They need the following.

| Kernel or system feature | For | Basis |
|---|---|---|
| dynamic loader (`PT_INTERP`), `mmap` of files | every program of the engine | known: all are dynamic |
| reservations of 8 GB per process with `MAP_NORESERVE`, 4 GB more for WebAssembly; `MAP_FIXED`, address hints | WebKit's allocator, Wasm memory | **measured** |
| `clone3` with `CLONE_VFORK` then `execve` (`clone` with `CLONE_VFORK` for Lara's own start of `lara-web`, musl) | starting `lara-web` and the network and web processes | **measured** for WebKit's; Lara's uses `posix_spawn` |
| `AF_UNIX` `SOCK_SEQPACKET` pairs with descriptor passing | all IPC, WebKit's and ours | **measured** (pairs), assumed (`SCM_RIGHTS` use) |
| `memfd_create`, shared mappings | pictures and data between processes | **measured** (`memfd_create` is called) |
| threads, futex, `ppoll`, `eventfd`, `timerfd`, `inotify`, `flock`, `renameat`, `pidfd_open`, local sockets | GLib and WebKit | **measured** as calls; which may fail harmlessly is not known |
| the per-app `jit` permission ([below](#jit-and-writable-memory)) | a fast JavaScript | **measured**, not implemented |
| CA certificates, fonts, GLib modules (TLS through `glib-networking`) | any `https` page | assumed |
| EGL without a window system (Mesa llvmpipe with LLVM) | WebKit composites with GL even when it paints on the CPU | assumed: both were loaded in the measured runs |
| GStreamer's `osssink` on `/dev/dsp` (`libgstossaudio.so`, Debian `gstreamer1.0-plugins-good` 1.28) | sound | read from the source, not run: every request it makes is there ([audio-design.md](audio-design.md)); S16 only, 1 or 2 channels, up to 48 kHz; the kernel must be built with `AUDIO=1` |
| WebKit's sandbox (bubblewrap, namespaces, seccomp) | isolating web processes | not available on MeoOS; see below |

The full list of system calls of one page load is in the measurement notes (87 calls, JIT off).

**Security gap, to be decided.** On MeoOS WebKit's own sandbox cannot run
(`WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1`). Until the web processes are restricted by MeoOS's own sandbox,
a flaw in WebKit reaches everything Lara may do.

## JIT and writable memory

With its JIT on, WebKit reserves 512 MB of memory that is writable and executable at once, in the UI, network and
web processes (**measured**, WPE 2.54.4). MeoOS refuses such memory to everyone. With the calls refused, the test
pages still work, without a JIT: a JavaScript loop took 570 ms instead of 33 ms (**measured** on Linux).

Decided by the owner (2026-12-25): an app may be configured to get this exception. Built in MeoOS (`8e4ff5e1`
has it): a package declares `jit` for its programs ([sandbox-design.md](sandbox-design.md)), and a process the
sandbox allows `jit` gets writable and executable anonymous memory. `tools/lara-packages.sh` declares it for
`wpewebprocess`, and Lara leaves WebKit's JIT on (up to `ef6fc51` it set `JSC_useJIT=false`). On MeoOS x86-64 in
QEMU (KVM, 4 cores, packages installed with `pkg install`), 2026-12-27: a 3·10⁷-step loop took 599 ms with the JIT
against 2234 ms without, building and sorting 2·10⁵ objects 112 ms against 279 ms (**measured**).

**No trial on Linux first** (the owner's decision, 2026-12-25): Lara with its engine is first run on MeoOS, once the
kernel work in the table above is there. Until then `lara-web` is only compiled, never linked or run.

## Packaging

**Built:** both packages below exist (`tools/lara-packages.sh`, [the library package](#the-library-package-webkit)).
Decided by the owner (2026-12-25): WebKit and its libraries are **one shared package
outside the base system**. Lara depends on it, and other apps may later use it as their web view. So the system
stays small for who does not browse, and a second web app adds little.

| Package | Content |
|---|---|
| `webkit` (the engine) | `libWPEWebKit` and its processes, GLib, ICU, Mesa (without LLVM), GStreamer and its plugins (with the plugin registry built beforehand), TLS, fonts, certificates |
| `lara` | `app.elf` (the window), `libexec/lara-web`, the icon (`rust/browser/lara.png`) |

`lara-web` belongs to Lara, not to the engine: it is Lara's side of the protocol. A web view interface for other
apps is later work.

**Sizes**, **measured** by adding up Debian forky arm64 package metadata (`Installed-Size` and download `Size`, MiB; not
installed or assembled on MeoOS):

| Set | Installed | Download |
|---|---|---|
| WebKit and its processes alone | 123 | 28 |
| with the libraries it requires | 569 | 124 |
| with OpenGL, TLS, fonts, GStreamer base and good | 644 | 145 |
| with `gstreamer1.0-libav` (H.264, AAC) | 758 | 189 |
| Chinese, Japanese and Korean fonts, if wanted | +89 | +54 |

Which plugins and fonts belong in the set is our choice, not a measurement. Largest: LLVM 137, WebKit 123, Mesa 50,
ICU 38, flite 27, z3 25. Trimming to about 400 to 600 MB is an **estimate**: locale data, speech synthesis and FFmpeg
encoders can go easily, and LLVM goes (below).

**Never LLVM** (the owner's decision, 2026-12-25): the aim is to use the GPU for everything, and a computer without a
usable GPU draws slowly rather than getting LLVM. The plan:

1. Mesa is built without LLVM, which also drops z3: `tools/lara-mesa.sh` (`ARCH=aarch64|x86_64`), given to
   `tools/lara-engine.py engine <dir> <arch> <webkit> <mesa>` in place of Debian's Mesa. Done for x86-64: the
   `webkit` package went from 592 to 386 MB.
2. Until applications can use the GPU, and on a computer without a usable one, WebKit draws with `softpipe`.
3. Later WebKit, and only WebKit, gets OpenGL ES through Mesa's Zink on Vulkan.

**Our patches of softpipe**. The first (`tools/patches/mesa-softpipe-lazy-tex-cache.patch`, applied by `tools/lara-mesa.sh`): a
softpipe context made all its 192 texture caches at once and touched about 12 MiB of them; WebKit's web process makes
about 12 contexts even for an empty page, so 150 MiB of every tab was those caches. The patch makes a cache when a
texture is first bound to its slot. See [Memory and start](#memory-and-start).

The second (`tools/patches/mesa-softpipe-copy-quads.patch`) is for scrolling. In the scroll test nearly all pixels came
from shaders that only copy a texel, opaque or blended with `ONE, ONE_MINUS_SRC_ALPHA`, and softpipe ran its shader
interpreter for each of them. The patch draws these directly, with the arithmetic of the general path; every other state
(another filter, wrap mode, blend, depth or alpha test, colour mask, perspective) still takes the general path. 60
scenes of random textures, sizes, blends, clips and distortions gave the same bytes with and without it on ARM64 and x86-64. One
page scrolled in a MeoOS virtual machine (ARM64, 6 cores, 1920x1080, softpipe, 2026-12-28), display server frames a second:

| Interface size | Before | After |
|---|---|---|
| 125 % | 25 | 56 |
| 100 % | 18 | 53 |

It does nothing for drawing on the graphics card.

**To measure on MeoOS, later:** that WebKit starts on `softpipe` at all, and how page drawing, scrolling and YouTube compare with
`llvmpipe` (`GALLIUM_DRIVER=softpipe`), which all measurements above used. The comparison does not reopen the
decision; it shows how soon applications need the GPU. This is a matter of packaging and does not delay the first
page on MeoOS.

**The engine tree, measured** (files of `tools/lara-engine.py tree` with Debian's Mesa, 2026-12-25; not yet laid out
as a package): 2865 files, 665 MiB, no links (the packages unpack with 1147), 20 programs, one path longer than 100
characters and one file name outside `A-Z a-z 0-9 . _ - +` (both not needed). With our Mesa and no LLVM or z3 about
470 MiB (**estimate**).

**Paths compiled into Debian's WPE** (read from the library and its source): the processes in
`/usr/lib/aarch64-linux-gnu/wpe-webkit-2.0/` (`WEBKIT_EXEC_PATH` only in developer builds, which Debian's is not), the
injected bundle below it (`WEBKIT_INJECTED_BUNDLE_PATH` overrides), data in `/usr/share/wpe-webkit-2.0/`, and every
program names the loader `/lib/ld-linux-aarch64.so.1`. To move the engine to `/data/apps/webkit/`: an alias of those
paths in MeoOS, a patch of the path strings in the library (the new path is shorter; **untried**), or a WebKit of our
own (hours of build time). Lara now builds its own (below).

### Our WebKit

`tools/lara-webkit.sh` builds WPE WebKit 2.54.4 from Debian's source (checked against the checksums of its `.dsc`)
in a Debian forky container of the target architecture, and `lara-web` against it. No cross compiler: ARM64 builds
in an ARM64 container (Apple's `container` on an M-series Mac), x86-64 in a Docker container on an x86-64 Linux.

* **The processes' folder and names are set at build time**: prefix `/data/apps/webkit`, `LIBEXEC_INSTALL_DIR=$prefix/libexec`, and
  `wpewebprocess`, `wpenetworkprocess`, `wpegpuprocess` in lower case (MeoOS takes no capital in a helper's name).
  No patch of the built library.
* **Left out**: speech (and flite), WebXR, gamepads, DRM-protected media, WebDriver, spelling, ATK, the Wayland and
  DRM platforms, MiniBrowser, introspection, bubblewrap. **Kept**: WebRTC through GStreamer, media capture,
  WebCodecs, WebAssembly, AVIF, WOFF2: what Meet and Discord use.
* `tools/lara-engine.py engine <dir> <arm64|amd64> <webkit> [<mesa>]` puts it in place of Debian's WebKit (and
  `tools/lara-mesa.sh`'s Mesa in place of Debian's) and adds what WebRTC loads (`libgstreamer-plugins-bad1.0-0`, `gstreamer1.0-nice`); `tree` and `check` take either architecture.

**Measured** (2026-12-26):

| | ARM64 | x86-64 |
|---|---|---|
| build | about 85 min, 6 jobs (M-series Mac) | about 30 min, 32 cores (Xeon E5-2696 v4) |
| `libWPEWebKit-2.0.so`, stripped | 128 MB | 137 MB (Debian's: 120 MB) |
| installed engine (`out`) | 131 MB | 140 MB |
| engine tree, still with Debian's Mesa (LLVM 138 MB, z3 26 MB) | 568 MiB, 539 ELF files | 585 MiB, 542 ELF files |
| missing libraries (`check`) | none | none |
| local test page (step 6), `GALLIUM_DRIVER=softpipe`, JIT off | passes (QEMU HVF) | passes (QEMU KVM, kernel of branch `sandbox-system-files`) |
| `https://en.wikipedia.org/wiki/Cat` (step 6) | loads, 9 frames | loads, 5 frames |

### The library package `webkit`

The engine is a MeoOS library package of its own, `webkit` (id `webkit`, ABI 1, version 2.54.4), installed in
`/data/apps/webkit`; `lara` depends on it (`webkit:1 >= 2.54.4`) and `pkg install lara` fetches it. Its helpers run
as the app that starts them.

* `tools/lara-engine.py library <tree> <out>` lays out the tree as the package: libraries in `lib/` (with the loader),
  helpers in `libexec/`, data in `share/` and `etc/`. Every program names `/data/apps/webkit/lib/<loader>`; paths
  MeoOS packages do not take are left out (one certificate file with a non-ASCII name).
* Copyright notices: of Debian's documentation only each bundled package's `copyright` is kept, in
  `share/doc/<package>/copyright` (about 250 files, 4.7 MB), and WebKit's own (Debian's `debian/copyright`) in
  `share/doc/wpewebkit/copyright`, so the package carries every notice its libraries ask for.
* `tools/lara-packages.sh <c3pkg.py> <key> <arch> <library tree> <app.elf> <lara-web> <out>` makes `webkit.c3pkg` and
  `lara.c3pkg`. A package's `app.elf` must be a plain executable (ET_EXEC) linked at or above the address programs
  load from, so `tools/browser-senos.sh` now links the window that way (`PIE=1`: the old static-PIE).
* `lara-web` (`use_library_package`) points the libraries at the package's files: GIO modules, schemas, fontconfig,
  xkb, GStreamer plugins (plus `/data/codecs/ffmpeg63/lib` for the downloaded codecs, its registry in the app's
  cache), EGL/GBM/DRI; settings in memory (dconf would write outside the app's folder); `ORC_CODE=backup` (no
  writable and executable memory); media buffered in `<cache>/media` (WebKit's `/var/tmp` is not the app's).
  `XDG_DATA_DIRS=<webkit>/share` for `share/mime/globs2`, which `tools/lara-engine.py tree` writes from
  `mime/packages`: without a file type for `Pause.svg` and the like, a video's own controls have no buttons.
* The window gives `LD_LIBRARY_PATH=/data/apps/webkit/lib:…/pulseaudio:…/libproxy:/data/codecs/ffmpeg63/lib`.

**Measured** (2026-12-26, headless step 6, MeoOS `517f162a`, both architectures): `webkit.c3pkg` 575 MB (ARM64)
and 592 MB (x86-64), 1170 files; installs with `lara`; HTTPS with the system's PEM roots; cookies, local storage and
IndexedDB kept across a restart. x86-64 with the downloaded codecs: an MP4 of H.264 and AAC plays (53 frames in 2 s,
none dropped; AAC decoded by Web Audio); without them the video fails with error 4. A `file://` page draws when
Lara may read it (below, "Files on this machine"; the earlier "loads but does not draw" was the sandbox).

Turning features off barely shrinks the library. Next: Mesa without LLVM for both architectures (about 160 MiB
less), then perhaps `-Os` and `--gc-sections` (**untried**).

**Codecs** (the owner's decisions, 2026-12-25). Patents, unlike licences, are not settled by open source, so a public
release of MeoOS ships **no decoder of H.264, H.265 or AAC**. The `webkit` package decodes VP8, VP9 (`libvpx`), AV1
(`gstreamer1.0-dav1d`), Opus, Vorbis and MP3, in MP4, WebM and Ogg. `tools/lara-engine.py` leaves out
`gstreamer1.0-libav` and FFmpeg, `libde265`, x264 and x265 (**measured**: the tree is 554 MiB, 506 ELF files, and no
such decoder is in it; `libheif` stays with its `dav1d` plugin only). Without a decoder WebKit answers that it cannot
play such a type (**read** in `GStreamerRegistryScanner.cpp`, **untested**).

**Through the GPU** (the owner's decision, 2026-12-26): H.264, H.265, AV1 and VP9 are decoded by the GPU with Vulkan
Video, Mesa's ANV and GStreamer's `vulkanh264dec`, `vulkanh265dec` and `vulkanav1dec`, which the engine package
carries. The chip's maker licensed the decoder in it, so this is shipped; it needs MeoOS's Vulkan on a real Intel GPU
first (**planned**, not built). On a computer without one, those types play only with the downloaded package below.

The patented codecs may only come from someone else, never shipped or hosted by MeoOS: Debian's FFmpeg and
`gstreamer1.0-libav`, or a third party's repository for AAC (not Cisco's H.264: the owner, 2026-12-26). They go into the optional package
`media-codecs`, shared with the Video app; Lara declares `optional-depends = media-codecs:N`. WebKit uses any GStreamer
decoder of at least marginal rank, so `lara-web` only has to add the package's folder to `GST_PLUGIN_PATH` and its
libraries to the loader's path, and GStreamer's registry has to be built again. **Planned**, public releases included:
a bar that offers to install a codec a page asks for, shown only when a source offers it.

**Identity**: the engine's processes run as part of the app that started them, with that app's permissions.

## Steps run on MeoOS

2026-12-25, emulated QEMU, kernel of branch `processes-file-map` (5642cf6), the engine of
[`tools/lara-engine.py`](../tools/lara-engine.py) (Debian's Mesa), JIT, Gigacage and WebKit's sandbox off. The programs
are in `tools/senos-steps/`.

| Step | Result |
|---|---|
| 1. GLib: thread pool, main loop, `GSocket` on a socket pair | passes; 5.6 MB resident |
| 2. `dlopen` of `libWPEWebKit` (2.54.4) | passes; 2.7 s, then 1.5 s; resident 34 MB, private 7.5 MB, 2478 faults |
| 3. WebKit settings and web context, no view | passes |
| 4. EGL without a window system, `softpipe` | passes |
| 5. `GSubprocess` with a socket, then WebKit's network and web processes | passes (branch `execve`), helpers renamed in lower case |
| 6. **The first page**: a local page through `lara-web`, one frame back over shared memory | passes: the text and background of the page are in the frame (640x360, about 29 s after `lara-web` started); a JavaScript loop ran in 3.4 s with the JIT off |

Step 6 ran on a throwaway kernel (branch `processes-jit` with `/proc/self/maps`, `/dev/urandom` and the scheduling
calls picked onto it, none of it merged), with the helpers' folder and names patched into a copy of Debian's
`libWPEWebKit` (a script since replaced by [Our WebKit](#our-webkit)). What had stopped it, in order: no `/dev/urandom` (WebKit ends itself), no
`/proc/self/maps` (glibc cannot say where the first thread's stack is, and JavaScriptCore ends the web process), and a
fault of `lara-web`'s own: a WPE view that is in no window is never drawn.

Still seen: fontconfig prints "Cannot load default config file" although text is drawn; `/etc/machine-info` is refused
by the sandbox; `app.jit` takes only lower-case helper names. A program has to be an installed app that asks for "All
files" and is allowed it, to read its libraries in `/lib`; run by its path it gets "Permission denied" from the loader.

## First run on MeoOS

The engine was built on a Linux machine and runs on MeoOS since 2026-12-26 (below).

**Waits for** (table in [On MeoOS](#on-meoos)): the dynamic loader; 8 GB reservations per process; `clone3` and
`execve` for the helper processes; `SOCK_SEQPACKET` pairs that pass descriptors, and `memfd`; EGL through Mesa.

**No real `fork` is needed, as far as was seen** (**untested**). The one plain fork in the traced runs was
GStreamer starting `gst-plugin-scanner`; `lara-web` sets `GST_REGISTRY_FORK=no` when `GST_REGISTRY` names no file, so
that plugins are looked through in the process itself. Lara starts `lara-web` with `posix_spawn`. Paths of GLib or
GStreamer that a traced page load did not take could still fork.

**Built with [`tools/lara-engine.py`](../tools/lara-engine.py)** on an x86-64 Debian, nothing installed: every
package is taken from Debian, checked against the checksum in its index and unpacked into a folder of its own.

```sh
python3 tools/lara-engine.py toolchain <tools>            # ARM64 cross compiler (this system's release)
python3 tools/lara-engine.py engine <engine>              # WPE WebKit and what it loads (Debian forky ARM64)
python3 tools/lara-engine.py sysroot <sysroot> <engine>   # the same with headers, to link against
sh tools/lara-link.sh <tools> <sysroot> <out>             # lara-web
python3 tools/lara-engine.py tree <engine> <tools> <tree> # the engine as files of a disk
python3 tools/lara-engine.py check <tree>                 # no program names a library that is not there
```

`lara-web` links for ARM64 this way (2026-12-25). The tree was 914 MiB with 599 ELF files and no missing library; it
then held about 250 MiB of VA-API drivers, copies of the GL driver, which the script now leaves out. Nothing of it has
run.

**Files of the test disk**, at the paths they have on Debian; MeoOS has no symbolic links, so every library is a file
under the name the programs ask for:

| What | Where |
|---|---|
| dynamic loader, glibc and every library the programs load | `/lib/ld-linux-aarch64.so.1`, `/usr/lib/aarch64-linux-gnu/` |
| WebKit's processes and injected bundle | `/usr/lib/aarch64-linux-gnu/wpe-webkit-2.0/` |
| TLS: GLib's module of `glib-networking`, CA certificates | `/usr/lib/aarch64-linux-gnu/gio/modules/`, `/etc/ssl/certs/` |
| EGL: Mesa's driver and its vendor file | `/usr/lib/aarch64-linux-gnu/`, `/usr/share/glvnd/egl_vendor.d/` |
| GStreamer plugins and a registry built beforehand | `/usr/lib/aarch64-linux-gnu/gstreamer-1.0/`, a file named by `GST_REGISTRY` |
| fonts and fontconfig's configuration | `/usr/share/fonts/`, `/etc/fonts/`, `/usr/share/fontconfig/` |
| keyboard data, GLib schemas | `/usr/share/X11/xkb/`, `/usr/share/glib-2.0/schemas/` |
| Lara: the MeoOS build of the window, and `lara-web` | `/opt/lara`, `/data/apps/lara/libexec/lara-web` |

The disk is made with `senfs` (the engine needs well over the usual 128 MB: 2 GB to be safe):

```sh
# put lara-web and the MeoOS build of the window into <tree> first
make -C senfs tool
senfs/build/senfs mkfs big.img --create 2G
senfs/build/senfs put big.img -r --parents --mode 755 <tree> /
make SOC=qemu-virt BUILD=build-browser DISK=big.img QEMU_MEM=2G qemu
```

**Lara in a desktop session (2026-12-26, QEMU on an M-series Mac, HVF, 2 GB):** Lara opens its window and loads
https pages (Wikipedia; the YouTube home page through the steps). The engine is on in the MeoOS build too (the shell's
`export` reaches no program, so `LARA_WEB` could not turn it on); `--no-engine` leaves it out. On MeoOS Lara:

- opens its window first and asks for the network permission from it (`C3_sbx_request`), then starts `lara-web`:
  WebKit's network process is a helper, and a helper never asks the user. The system shows the question only to
  the user at the screen, so Lara started from another user's shell gets a no without one. Without the permission
  every failed page says "No network permission", and Reload or "Try again" asks again, so a permission given
  later (Settings, or `sandbox allow lara network`) works without restarting Lara;
- gives `lara-web` the library path of the `webkit` package ([above](#the-library-package-webkit)). [Our
  WebKit](#our-webkit) starts its processes from that package's `libexec/` under lower-case names; Debian's starts them from `/usr/lib`, which no app may run, and the engine ends
  with "unable to spawn a new child process";
- gives it `GALLIUM_DRIVER=softpipe` (otherwise the web process ends with "Could not create EGL display") and
  `GIGACAGE_ENABLED=0`, as the steps do.

Seen in that session: the YouTube home page takes about 1 GB in the web process with the JIT off.

**The disk cache works** since MeoOS has hard links (its docs/links-design.md, section 6; before, every entry failed
with "Failed to create hard link"). It is in `<home>/.appdata/lara/cache/WebKitCache`. **Measured** 2026-12-27, Lara
0.4.1 with WebKit 2.54.4, ARM64 QEMU, MeoOS `b7159fee`:

- A test page with a style sheet, a picture and four scripts of 300 kB, all cacheable but the page itself: after Lara
  was closed and started again, only the page was asked of the server, and everything on it was there. No hard link
  failed.
- Size: 2.5 MB after that page, 22 MB after also opening a Wikipedia article, the BBC's front page and a GitHub
  repository. The upper limit is WebKit's own and was not reached or tested.

## Test programs for the kernel work

`tools/ladder/` holds small programs that ask for one kernel feature after another.

- `build.sh` collects a dynamic program, threads and a helper with shared memory over a socket (also as static
  programs, which need no dynamic loader) with their libraries into a tree for a MeoOS disk. Its last two steps still
  start Ladybird's helpers and are obsolete.
- `gsubprocess.c` (a child with GLib's `GSubprocess` and a socket), `wpe-helper.c` (WebKit's network or web process
  alone) and `egl.c` (EGL without a window system) are WebKit's steps. They passed on Linux; `build.sh` does not build
  them yet.

## Questions of a page

A view has at most one question at a time. It belongs to its tab: another tab can be used meanwhile, and the box
is there again when the tab is shown. Input over the page goes to the box; the tabs, Ctrl+T, Ctrl+W and
Ctrl+Tab still work.

```mermaid
sequenceDiagram
    participant P as web page
    participant W as lara-web (ask.c)
    participant L as lara (asks.rs)
    participant U as user
    P->>W: confirm() / select / 401 / file input
    W->>W: keeps WebKit's dialog or request
    W->>L: ASK (kind, request number, text)
    L->>U: box or list over the page
    U->>L: button, Enter or Escape
    L->>W: ANSWER (request number, accepted, row or text)
    W->>P: answers and releases the request
    Note over W,L: a navigation, a crash or a newer question refuses it and sends ASK_GONE
```

| Question | Box | Enter / Escape |
|---|---|---|
| alert, confirm, prompt | the page's host, the message, `OK` (and `Cancel`; prompt has a field) | OK / refused |
| leave the page (`beforeunload`) | "Leave this page?", `Stay` / `Leave` | Leave / Stay |
| server's password (HTTP authentication) | "Sign in to host", name and password; kept by WebKit for the session only, never written | Sign in / Cancel |
| `<select>` | the list over the field, going down from just under its top edge (up where there is more room), 200 px or wider | chooses / closes |
| `<input type=file>` | the system's file chooser (`file_pick`, MeoOS include/filepick.h) | |
| `Notification.requestPermission()` | "Show notifications?" with `Block` and `Allow`, under the address field, where a bell shows | Allow / refused, nothing kept |

**File upload.** The system gives an app a descriptor of the chosen file, never its path, and WebKit wants paths.
Lara copies the file, up to 1 GB, on a thread into `<data>/lara/uploads/<n>/<name>` and gives the page that path.
The copies are removed when Lara closes and at the next start. One file at a time: a field that takes several gets one.
On X11 there is no chooser and the field is refused.

## What sites may do

Choices are kept by host (not by port or scheme) in the file `sites`, one line `host TAB permission TAB choice`;
the host `*` stands for all sites.

| Permission | All sites | One host | Effect |
|---|---|---|---|
| Notifications | Ask (default), Block | Ask, Allow, Block | only `Allow` posts. `Ask` shows the box when the page asks |
| Pop-ups | Block (default), Allow | Block, Allow | may the page open a tab without a click |
| Autoplay sound | Block (default), Allow | Block, Allow | may video with sound start by itself (silent video always may) |

- **The box of a site** opens from the lock (or the information or warning mark) at the start of the address field:
  whether the connection is secure, the three permissions, and `Clear` for that host's cookies and site data.
- **The bell** before the star: pink while a page waits for the answer; struck through and grey after the page was
  refused. Both open the site's box.
- **Settings > Sites** has the choices for all sites and lists the hosts with choices of their own (`Reset` forgets
  all of a host's). Hosts that do not fit the window are not shown.
- **A notification** goes to the system under Lara's name, with the page's title as title and `host: text` as the
  text (MeoOS docs/notifications.md; at most 3 in 5 s). The manifest declares the `notifications` permission, so the
  system asks the user for Lara itself before the first one. Clicking a notification does nothing in the page, and
  its icon, actions and tag are ignored.
- **A private window** refuses every request and posts nothing.
- A new web process is told the allowed and refused origins, `https` and `http` on their usual ports, so that
  `Notification.permission` of an allowed host reads `granted` also after a restart. A host on another port reads
  `default` there until it asks again; the answer then comes from the kept choice without a box. WebKit shows a
  refusal as `default` or `prompt` to a page that has not asked since it was loaded. A choice taken back while the
  page is open changes what Lara posts at once, and what the page reads after it is loaded in a new process.
- Pop-up choices hold at once; the autoplay choice from the next page load.
- WebKit gives `Notification` only to secure pages (`https`); a page over `http` reads `denied`.
- Camera and microphone have no rows: pages cannot use them in Lara yet.

Checked 2027-01-01 in ARM64 QEMU (MeoOS `8a13154dd`) with a local `https` server: the box, `Allow`, `Block` and
Escape, a notification on the screen, the kept choice after a restart, the site's box and `Clear` for cookies,
pop-ups and autoplay blocked and allowed, refusal in a private window, Settings > Sites and `Reset`, light and dark.
Not checked: a notification from a service worker or a background tab, x86-64, the PC.

## Passwords

Lara keeps no password. KeyApp, the system's encrypted vault, does (MeoOS docs/keyapp-design.md, "Web passwords"):
Lara asks it to save one login or to give one back, and the user answers in a window of KeyApp that Lara does not
draw or control. The system takes such a question only from the main program of a vendor-signed package, with the
focus and after a click or key press: one press for one save, a fresh unused one for a fill. Lara uses the calls of
`sdk/include/keyapp.h` directly (`platform/senos_system.rs`): `meokit::keyapp` needs the toolkit's window, which Lara
does not use. The X11 build has no passwords.

**Saving.** The user sends a sign-in form (Enter in a field, or a click on a button, with a password filled in).
Nothing is asked yet. Every 0.6 s, for up to 25 s, Lara asks the engine whether a password field is still shown;
twice "no" in a row means the site took the sign-in, whether it loaded another page or only removed the form. Then
KeyApp asks "Save password?" (or "Update password?") with `Never`, `Not now` and `Save`. A failed sign-in keeps its
field and is forgotten when the time is over. Switching to another tab, or closing it, drops it.

**Filling.** A click in the name or password field of a sign-in form (one password field, not a
`new-password` one) shows the accounts saved for exactly this origin under the field. Choosing one, with the pointer
or with Down and Enter, asks KeyApp, which asks "Fill password?"; on `Fill` the two fields are set. Nothing is
filled without that. Any other key, a click elsewhere, scrolling, leaving the tab or loading a page closes the list
and takes a waiting question back.

**Rules.**

- `https` only. KeyApp would also keep `http` logins; Lara never asks for one.
- The origin is taken from the address the engine has committed, never from the page. The page's own word
  (`location.origin`) must agree with it, and is checked once more at the moment of filling, together with the tab in
  front and its count of loads. Matching is exact: no subdomain, no other port.
- The script that reads and fills forms runs in a script world of its own, which the page cannot see or call, and
  only in the top document: **frames get neither, of the same origin or another**.
- It acts only on events with `isTrusted`, so a page cannot make a question appear with `click()`,
  `requestSubmit()` or made-up events; `lara-web` takes its message only within 2 s of input it delivered to that
  view, and `lara` only within 2 s of input it sent to a page.
- A private window neither saves nor offers to fill.
- A password is in Lara's two processes only while it is on its way: from sending the form until KeyApp has been
  asked, or from KeyApp's answer until the engine has it. Lara's copies are cleared; copies inside WebKit, GLib and
  JavaScript are not. Nothing is logged.
- The file `logins` holds, for the list under a field, the origin and account name of each login KeyApp saved or
  filled for Lara, and the sites answered with `Never`. No passwords. A login removed in KeyApp is forgotten at the
  next try to fill it. Clearing browsing data leaves this file.

**Settings > Passwords**: `Offer to save` and `Fill sign-in forms` (both on), where the passwords are, and the sites
never asked about, each with `Reset`.

Differences from the drawings: the question to save is KeyApp's own window. The list has no "Manage passwords..."
row and Settings no `Open KeyApp` button, because an app has no call that opens KeyApp (launching an app needs the
Automation permission, which Lara does not ask for).

Not handled: sign-in forms in frames or in shadow trees; forms that ask for the name and the password on separate
pages (saved with the name the password page shows, if any, and not offered until a password field is there); a
login saved from another browser profile, or before the `logins` file was lost, is not offered until it is saved
again. A page that hides the form for a moment and then shows an error can be offered for saving although the
sign-in failed. Typing a saved password by hand asks "Update password?" even when it is unchanged, since Lara cannot
know that.

## Sleeping tabs

A tab that has not been in front for a while gives its page up: the web process is ended and its memory is free.
The tab stays in the strip as it was and loads its page again when it is shown, with its back and forward history,
scroll position, zoom and muting. Settings > Performance has the switch (**on**), the time (5, 15, **30**
minutes or 1 hour) and "Never sleep", a list of hosts.

A tab stays awake when it is:

- in front in any window, or pinned;
- loading, playing sound, showing a load failure or a crash, or waiting for an answer to a question of the page;
- of a host on the "Never sleep" list, or one that may post notifications;
- not an `http` or `https` page that the history keeps (Lara's own pages, `about:`, `data:`);
- the answer to a form that was sent with `POST` (loading it again would send it again);
- opened by a page that it can still talk to (`window.opener`);
- one where the user changed a field, a check box or a list, or typed into editable text or a frame of another
  site. This is looked at when its time has come (`sleep_script` in `web/lara-web/views.c`); a tab that stays is
  asked again after another idle time.

What is lost by sleeping: everything that scripts of the page held in memory, `sessionStorage` included, and the
scroll positions of boxes inside the page. Also:

- Fields of another site's frame are seen only while the focus is still in that frame.
- A script that built a form itself (values that are not the fields' defaults) keeps the tab awake once the user
  has clicked in it.
- A tab that opened another tab may sleep, and the other one then has no `window.opener`.
- `Reload` in the menu of a sleeping tab does nothing: its page is loaded anew when it is shown.
- Links of pages visited before the sleep may look unvisited until they are followed again.

Checked 2027-01-01 in ARM64 QEMU (MeoOS `8a13154dd`) with a local `http` server, mostly with a build whose times
are 20 times shorter: a page holding 150 MB of script data in the background took `MemUsed` from 388 MB to
194 MB when it slept; waking with history, scroll, zoom and muting; typed, editable and framed text, playing
sound, a `POST` answer, a popup, a pinned tab and the "Never sleep" list stayed awake; the switch; a private
window; tabs reopened at start. The real times were checked once, at 5 minutes. Not checked: a site with
notifications allowed, two ordinary windows, x86-64, the PC.

## Blocking trackers and ads

Off until the user turns on Settings > Privacy > "Block trackers and ads". No list is in the repository or in a
package.

- **The lists.** Turning it on downloads EasyList and EasyPrivacy (<https://easylist.to>; GPL-3.0-or-later or
  CC BY-SA 3.0 or later) into `filters/` beside the settings. A list older than 4 days is fetched again at the next
  start, not while Lara runs. A download that does not begin with `[Adblock` (a sign-in page of a network) is not
  kept. While a fetch is out the row says "downloading...", after a failed one "download failed": the lists already
  there stay in use, and turning the switch off and on, or starting Lara again, tries again.
- **What is blocked.** Only rules that name a whole domain (`||domain^`, alone or with `$third-party` and kinds of
  resource such as `script`), and only what a page of another site loads. Rules with a path, element hiding and
  rules limited to certain pages are not used, so some trackers and most ad boxes stay.
- **Compiling.** `lara` writes the rules (`rules.json`, about 14 MB for some 100 000 rules) and WebKit compiles
  them to `<cache>/filters` (about 39 MB), which is loaded at later starts. WebKit writes temporary files while it
  compiles and the sandbox keeps an app out of `/tmp`, so `lara-web` gets `TMPDIR` in the app's own folder.
- **One site.** The box of the lock has "Block trackers" while blocking is on; off leaves that host and the ones
  below it alone. The rules are compiled again, and the page shows it after a reload.
- **Turning it off** takes the rules out of the engine; the downloaded files stay.

The drawings show a shield with a count of blocked requests in the address field. WebKit does not tell which
requests its rules blocked, so there is none.

Checked 2027-01-01 in ARM64 QEMU (MeoOS `8a13154dd`): off at first; turning it on with the real lists; three third
party tracker scripts blocked and one other script loaded, also right after a restart; one site off and on; turning
it off; turning it on without a network and again with one. Enabling, download included, took about 4 s. A page of
120 small pictures loaded in the same time with and without it (about 2.5 to 3 s), and the system's used memory
differed by about 10 MB. Not checked: refreshing an old list, a sign-in page in place of a list, x86-64, the PC.

## History, bookmarks and suggestions

- **History** (Ctrl+H, the menu button): one entry per address with the last time and a count, at most 3000, in
  `history` beside the settings. Web pages and files are kept, `about:` and `data:` are not. It is written 5 s after a
  change and when Lara closes. The page groups by day in the system's time zone (`time.zone`, include/tz.h), has a
  search field, and a row's x removes it.
- **Bookmarks** (star in the address field, Ctrl+D, Ctrl+Shift+O): the star bookmarks the page and opens a box with
  its name and folder (`Remove`, `Done`). Folders do not nest, at most 12; an empty one can be removed. Kept in
  `bookmarks`. A link's menu has "Bookmark link". The bookmarks bar and import are a later phase.
- **Site pictures** for these lists are kept by host in `icons` (at most 300 hosts).
- **Suggestions** while an address is typed: up to 3 pages that hold all the words, in this order: the other tabs (with "Switch to tab", which also closes the untouched new tab typed in), bookmarks, then
  visited pages, then the typed search, then, only when Settings > Search suggestions is on
  (off at first), up to 2 of the engine's own. Only a text that would be searched for is sent: never an address, a
  path or `user:password@host`. Arrows choose, Escape closes the list, Enter without a chosen row does what it did before.
- **Clear data** (History, Settings > Privacy): history and site pictures by `lara`; cookies, site data and caches by
  the engine (`CLEAR`). Bookmarks stay. The lists of downloads and tabs stay.

## Windows and tabs

```mermaid
flowchart LR
    B["browser.rs: the loop"] -- lends what is shared --> A1["window 1 (App)"]
    B -- lends what is shared --> A2["window 2 (App)"]
    B --- S["Shared: engine, settings, history,<br/>bookmarks, downloads, closed tabs"]
    S --> W["one lara-web"]
```

All windows are one process with one engine. Each window is an `App`; while it is served, what all have in common is
swapped into it (`app/shared.rs`) and back. Closing the last tab closes that window; the program ends with the last
window.

- **Private window** (Ctrl+Shift+N, or a link's menu): its views are made in an engine session that keeps nothing on
  disk and ends with the last of them. No history, closed tabs, site pictures, saved tabs or search suggestions come
  from it. Bookmarks can be added; downloaded files stay.
- **Pinned tabs**: narrow, first, without a close button; kept in `pinned` and opened at every start. They need a
  MeoOS whose title bar widget has `Tab::pinned` (`sdk/rust/meokit/src/titletabs.rs`).
- **Duplicate** loads the same address in a new tab beside (the history of the tab is not copied). **Reopen closed
  tab** (Ctrl+Shift+T) keeps the last 25 of this run. **Mute** silences a page; a tab that sounds shows a speaker.
- **Search tabs** (the strip's arrow, or Ctrl+Shift+A): a list with a search field over titles and addresses.

## The bookmarks bar, import and the new tab

- The bar (Ctrl+Shift+B, Settings > Appearance; off at first) shows the bar's pages, then the folders; what does not
  fit is left out. A folder opens as a menu. A page's right click offers a new tab, a private window, its link and
  removal.
- **Import** (Bookmarks page): an HTML file as Chrome and Firefox export it. Its bookmarks bar goes to the bar, folders
  become folders (they do not nest; at most 12, the rest goes to "Other bookmarks"), the rest to "Other bookmarks".
- **New tab**: the six sites visited most and the three tabs closed last; Settings > General > "New tab shows" can
  make it blank.

## Downloads, saving and opening

- **Downloads page** (Ctrl+J, the menu): this run's downloads with a search field, "Clear list", and for each one
  pause or resume and cancel while it runs, retry when it failed, and "show in Files" when done. A finished file
  cannot be opened from Lara. The toolbar gets a downloads button with the first one.
- **Pause.** WebKit cannot pause. `lara-web` keeps the file that came as `<name>.part`, cancels, and resumes with its
  own request (libsoup) for the rest, with the session's cookies; a server that does not answer the range sends the
  whole file again. Closing Lara leaves the `.part` file.
- **Save page** (Ctrl+S): the system's save dialog; the engine writes one MHTML file, which is copied into the file
  the dialog made.
- **Open file** (Ctrl+O): the chosen file is copied into Lara's folder and shown from there, so a page's files beside
  it are not found.

## Sound and video

Checked 2027-01-01 in ARM64 QEMU (HVF, `AUDIO=1`, virtio-sound recorded to a file), MeoOS `82b0a319`: a WebM of VP8
and Opus plays in a page with its controls, and its 440 Hz tone is what came out. Sound needs no permission
(`/dev/dsp` is opened for writing only). As in other browsers, a video with sound does not start by itself: the
page needs a click. H.264 and AAC play only with the codec package ([Packaging](#packaging)).

## Pointer and tooltips

`lara-web` reports the shape WebKit wants (`set_cursor_from_name`) and `lara` sets it with `win_set_cursor`; over
its own fields the pointer is a text pointer. A page's `title` shows as a tooltip after the pointer has rested
500 ms: WPE has no signal for it, so a script in a world of its own (pages cannot reach it) reports the title of
what is under the pointer. It does not look inside closed shadow roots.

## What the window does

- **Tabs**, 160 px wide and 15 characters of title. When they do not fit they shrink to 64 px (the shown one to
  96 px, and only it keeps its close button), then the strip scrolls. A middle click closes a tab; the wheel
  over the strip changes tab. Pages that ask for a new tab get one. Closing the last tab closes the window.
- **Tabs in the title bar** (MeoOS, interface 5 and later): the window is made with `WIN_F_TITLE_TABS`
  (`C3_win_create_ex`) and the tabs sit in the 26 px title bar beside the window buttons instead of in a strip of
  their own; the system's widget `sdk/rust/meokit/src/titletabs.rs` (included by path) lays them out, moves them when
  dragged and draws them; `app/title_bar.rs` feeds it the pointer and does what it asks (select, close, new, move).
  When they do not fit, an arrow opens Lara's own list of all tabs (216 px, the shown one ticked); a right click
  opens the tab menu. Lara tells the system how wide the strip is (`WIN_CTL` 18) so the rest of the bar still
  drags the window. In full screen there is no bar and no tabs. Where the system has no such bar (X11, older
  MeoOS) the strip above stays.
- **Toolbar**: back, forward, reload (stop while loading), the address with the star, and the menu button (New tab,
  History, Bookmarks, Downloads, Zoom with its two buttons, Find in page, Settings). While a download runs and nothing of the button is open, a 2 px line on it shows how far the
  downloads are together.
- **Top bar menus** (`app/top_menus.rs`, `win_set_menus`): File (new tab, windows, reopen, open address, open file,
  save page, close tab), Edit (cut, copy, paste, select all, find), View (reload, back, forward, zoom, bookmarks bar),
  History (all history, clear, recently closed, recently visited) and Bookmarks (this page, all tabs, all bookmarks,
  the bar's pages and folders). What cannot be done is dimmed; the system adds its own items.
- **Full screen** of a page (a video's button, `requestFullscreen`): the window goes full screen
  (`win_set_fullscreen`, allowed right after the click) and the page alone fills it, without tabs or toolbar. Esc, the
  page, or the system (Leader, focus loss) ends it; lara-web reports `FULLSCREEN`, lara answers `UNFULLSCREEN` when
  the system ended it first.
- **Address**: the host in text color, the path dim, `http(s)://` hidden. A lock for `https`, "Not secure" for
  `http` (an information mark, in grey) and for a refused certificate (a warning mark, in red). One click selects the whole address.
- **Address or search** (`browser_core::search`, in this order):
  1. a text that begins with `?` is searched for, without the `?`;
  2. an address is opened: one with `http://`, `https://`, `file://`, `about:` or `data:`; `localhost` or an
     IPv4 number (`http://` is added); a name with a dot whose last part is not a number (`https://` is added);
  3. what must not leave the machine is refused ("Not an address"): a text that begins with `javascript:`,
     `vbscript:`, `data:`, `file:`, `about:` or `mailto:`, a path (`/`, `~`), one word with another `://` or
     a leading `[`, and `user:password@host`;
  4. everything else is searched for, up to 2000 characters, as `q=` of the chosen engine's search page,
     form-encoded. Nothing is sent while typing unless search suggestions are turned on (below).

  An address typed wrongly therefore becomes a search, as in other browsers.
- **Loading**: a clock on the tab and a 2 px line over the top of the page. The line stands for steps that
  happened: asked for (10 %), the engine began (30 %), an answer arrived (60 %), the new page painted (85 %).
  It never moves on a timer. The old page stays until the new one paints.
- **Link** under the pointer: its address at the bottom left.
- **Views in place of a page**: a new tab, a page that cannot be opened, a refused certificate (only "Go
  back"), a page whose process ended.
- **Why a page cannot be opened**: "No network permission" when the system has not given it,
  "No network" when the machine has no default route, "Page not found" when
  the system's resolver answers that the name does not exist, and "No answer" for everything else ("took too
  long" after 5 s). The engine does not say why, so the browser looks itself (`diagnose.rs`,
  `browser_core::load_error`), after the failure and off the main thread. Until the answer is there the view
  says only "Page can't open". A machine with a route but a dead link beyond it is reported as "No answer".

| Keys | Action |
|---|---|
| Ctrl+T, Ctrl+W | new tab, close tab |
| Ctrl+Tab, Ctrl+Shift+Tab | next, previous tab |
| Ctrl+L | edit the address; Enter loads, Escape leaves |
| Ctrl+R, F5 | reload or stop |
| Ctrl+J | the Downloads page |
| Ctrl+H, Ctrl+Shift+O | History, Bookmarks |
| Ctrl+D | bookmark the page |
| Ctrl+N, Ctrl+Shift+N | new window, new private window |
| Ctrl+Shift+T, Ctrl+Shift+A | reopen closed tab, search tabs |
| Ctrl+Shift+B | show or hide the bookmarks bar |
| Ctrl+S, Ctrl+O | save page, open file |
| Alt+Left, Alt+Right | back, forward |
| Ctrl+F | find in the page: a find bar under the toolbar (the page starts below it), found as typed, "1 of 2" beside the field, up/down and close buttons; Enter or F3 next, Shift+Enter or Shift+F3 previous, Escape closes (`app/find.rs`) |
| Ctrl+=, Ctrl+-, Ctrl+0 | zoom the tab's page in, out, back to 100% (50% to 300%) |
| Ctrl+X, Ctrl+C, Ctrl+V, Ctrl+A | cut, copy, paste, select all, in the address field and in pages |

**Downloads** (the toolbar's downloads button: a 320 px list under it, newest first). Each job shows its
name, and while it runs a bar, what arrived and the time left; a failed one shows why, in red, and how far it
got ("12.0M of 36.2M" when the size is known). Its button
stops a running download or tries a failed one again. Files are saved without a question into
`$XDG_DOWNLOAD_DIR`, or else `~/Downloads`, which the browser creates. On MeoOS the first download asks for the Downloads
folder permission (`downloads`, declared in the manifest); lara-web waits for lara's answer (`WHERE`, `FOLDER`),
and a refusal fails the download with "No permission for the Downloads folder". A response a page cannot show, or
one sent as `Content-Disposition: attachment`, becomes a download.

The engine does the fetching and writes the file. With the Ladybird prototype these were checked in the
running program, and they are the rules `lara-web` must keep: a name from the server cannot leave the folder, an existing file is never replaced
(`name (1).pdf`), a stopped or failed download leaves no file, and nothing downloaded is opened or run. The
engine keeps a leading dot, so the browser renames a finished hidden file (`../../.bashrc` ends up as
`bashrc`), again never over another file. The list holds the
downloads of this run; those that do not fit the window are not shown; closing the window ends the running
ones. A finished download's button opens Files at it with it selected (MeoOS's `win_show_in_files`, which takes the
file open, never its path, and only right after a click; Linux has no such call, so the button does nothing there).
Pausing and clearing the list are on the Downloads page (above).

**Links from other apps** (MeoOS only). The package declares `accepts = open text/uri-list`, so an app such as Mail
can hand over a link with `handoff_send` (MeoOS docs/handoff.md). It opens in a new tab, or in the current one if that
is a new tab nobody used; a page in full screen leaves it first. Links are taken at start and while the browser runs.
The sender is not trusted: only the first address of the list is used, only `http` and `https`, at most 8 KB.
Anything else is dropped without a message.

**Settings** (a tab, from the menu button). Like History and Bookmarks it has no toolbar, and a sidebar:

| Part | Row | Effect |
|---|---|---|
| General > Search | Search engine | DuckDuckGo (default) or Google |
| General > Search | Search suggestions | off at first, see above |
| General > Start | On start | "New tab" (default) or "Last tabs": the open addresses are kept and opened at the next start without addresses |
| Privacy > Data | History, cookies and cache | `Clear...`, after a question |
| Passwords > KeyApp | Offer to save, Fill sign-in forms | switches, on at first ([passwords](#passwords)) |
| Privacy > Protection | Block trackers and ads | switch, off at first ([blocking](#blocking-trackers-and-ads)) |
| Sites > Permissions | Notifications, Pop-ups, Autoplay sound | for all sites ([above](#what-sites-may-do)) |
| Sites > Allowed or blocked | one row per host | `Reset` |
| Performance > Graphics | Use graphics card | only in a `GPU=1` build; from the next start |

The drawn parts for downloads, appearance and the other rows are later phases and are not shown.

The browser keeps its files in `$XDG_CONFIG_HOME/lara` (or `~/.config/lara`; on MeoOS the app's data folder),
readable by their owner only: `settings` (`search = DuckDuckGo|Google`, `reopen`, `suggest`, `gpu` = `on|off`, one
per line), `logins` ([passwords](#passwords)), `history`, `bookmarks`, `icons` and, while reopening is on, `tabs` (one address per line). Turning it
off deletes `tabs`. Cookies and site data are the engine's, kept by `lara-web`. A MeoOS settings screen that sets the search engine would write the `search`
line.

**Right-click menus** (264 px, rows 22 px, the design's menu colours; arrows, Enter and Escape work, and a
press outside only closes). A row is there only when what it does works.

| On | Rows |
|---|---|
| a page | Back, Forward (dimmed when there is nowhere to go), Reload, Save page, Select all |
| a link | Open in new tab, Open in private window, Copy link, Save link, Bookmark link (only Copy link for `javascript:` and the like) |
| a picture | Open in new tab, Save picture. A picture that is a link gets the link's menu |
| selected text | Copy, Search with the chosen engine, Select all |
| a text field of a page | Cut, Copy (dimmed without a selection), Paste, Select all |
| the address field | Cut, Copy, Paste, Paste and open, Select all |
| a tab | Reload, Duplicate, Pin, Mute, Close, Close other tabs, Close tabs to the right, Reopen closed tab |
| a page on the bookmarks bar | Open in new tab, Open in private window, Copy link, Remove bookmark |

**Clipboard**: text only. In a page the engine acts on the keys itself; it hands what was copied to the
browser and asks for the text when it pastes. A script that reads the clipboard by itself is refused. A text
larger than one X request takes (some hundred kilobytes) is cut when it is offered to other programs, and one
that its owner sends in pieces (INCR) is not taken. The middle-button selection is not supported.

## Files on this machine

A `file://` page is read by the web process, which runs as Lara, so the system's rules for Lara decide
(MeoOS docs/sandbox-design.md, paths). Lara's own folder `<home>/.appdata/lara` needs nothing. For everything else
the window asks before opening an address in `Downloads`, `Documents` or `Desktop`, each folder by its own
question, once. Lara does not ask for "All files": a page anywhere else shows "Can't read this file". Opening or
saving a file elsewhere waits for the system's file chooser, which installed apps cannot use yet. Nothing is asked
at start; downloads ask for `Downloads` when the first one starts. "File not found" only when the system says the
file is missing, as it hides files Lara may not see. Tested on ARM64 QEMU 27 December: Downloads, Documents and
Desktop asked, allowed, drawn; `<home>/plain.html` refused without a question.

## Design notes

- From the top of the content: the tab strip is 22 px and a 1 px line (at y 22, also under the shown tab), the
  toolbar 28 px and a 1 px line (at y 51), the page starts at y 52. The address field is at y 27 to 46, its
  marks and text 8 px inside its border. Icons of the bars are the 10 px forms.

- The chrome is drawn into a pixel buffer by the system's drawing library, with the generated design tokens,
  so it looks like the rest of the system. The toolkit (`rust/senkit`) is not reused: it is `no_std` and
  calls the kernel.
- `platform::Window` is all that a window system has to provide: a size, a descriptor to wait on, events,
  `present`, a title and a text clipboard.
- The program sleeps in `poll` until the window system or the engine has something. There is no timer.
- The X11 form sends only the band of rows that changed.
- The engine says that a load failed, and whether the certificate was refused (`LOAD_FAILED`). It does not say
  why otherwise, so the browser looks itself.
- Permission requests other than notifications are answered with a refusal, so the page does not wait forever.

Sizes of the browser alone, not yet tokens of [design-system.md](design-system.md): tab width 160, shrunk
widths 64 and 96, new-tab button 24, close button 16, address caret 14.

## Measured

All on Linux, in QEMU on an Apple M2 Pro, 2 vCPUs, 2 GB, no GPU, one run per case, 2026-12-25. The engine figures
are for WPE's own test browser (MiniBrowser), **not** for Lara.

| Page (MiniBrowser) | Usable, JIT on / off | Peak PSS, JIT on / off |
|---|---|---|
| YouTube video, 854 px, plays at 30 frames a second | 3.0 s / 6.9 s | 1367 / 1103 MB |
| YouTube home, signed out | 1.4 s / 0.8 s | 923 / 780 MB |
| GitHub repository | 0.7 s / 0.3 s | 688 / 653 MB |

The Mac's load differed between runs, so times are rough. Claude and ClickUp were not measured. GitHub's sign-in
page refused the automated browser; the cause is not known.

## Memory and start

On MeoOS x86-64 in QEMU (KVM, 4 cores, 3 GB, 800x600, softpipe, JIT off), 2026-12-27. Memory: `MemUsed` of
`/proc/meminfo` and `PRIVATE_KB` of `/proc/procs` (pages a process does not share), read on the serial console 8 s
after the first page, and 5 s after four more tabs (en.wikipedia.org/wiki/Linux, news.ycombinator.com,
developer.mozilla.org's HTML page, github.com/torvalds/linux, 12 s each). Start: from Enter on `lara <url>` in the
Terminal to the local test page's request sent after its second animation frame; cold is the first start after a
reboot, warm a start after closing Lara.

| | before | after |
|---|---|---|
| 1 tab, system `MemUsed` | 380 MB | 176 MB |
| 1 tab, web process private | 197 MB | 36 MB |
| 1 tab, all of Lara private | 222 MB | 60 MB |
| 5 tabs, system `MemUsed` | 1450 MB | 618 MB |
| 5 tabs, all of Lara private | 1227 MB | 453 MB |
| start to first page, cold | 1.5 to 1.7 s | 1.1 to 1.45 s |
| start to first page, warm | | 0.5 to 0.6 s |
| `webkit` package | 592 MB | 386 MB |

Before: Debian's Mesa (with LLVM). After: our Mesa with the softpipe patch above.

**Skia paints on the CPU** (`WEBKIT_SKIA_ENABLE_CPU_RENDERING=1`, set by the window since 27 December). Measured
with the window that presents only changed parts and draws at most 60 times a second, x86-64 QEMU (KVM, 4 cores,
3 GB), window 1900x1000, system memory in use (MemUsed):

| | softpipe | CPU painting |
|---|---|---|
| 1 tab (Wikipedia) | 384 MB | 373 MB |
| 5 tabs | 943 MB | 945 MB |
| scrolling a long page, whole frames a second | 2.6 | 6.4 |

On ARM64 QEMU: 1 tab 293 and 287 MB, 5 tabs 726 and 687 MB. An earlier try with Debian's Mesa had cost 250 MB
more with five tabs; with our Mesa it costs nothing.

Tried and left: the system's malloc
(`Malloc=1`: no change), `llvmpipe` (83 MB private, but LLVM). A web process of `about:blank` was 194 MB private
before with 1 GB or 3 GB of memory alike; the 150 MB of texture caches was found by counting allocations by caller.
Some starts took up to 9 s while the Linux machine running QEMU was busy with other work; those were left out.

## GPU drawing

A `GPU=1` build can draw with Mesa Zink, OpenGL ES on the Vulkan driver of the library package `meo-vulkan`.
Software drawing (softpipe compositing, Skia painting on the CPU) is the automatic fallback: no GPU, the GPU
refused, or a GPU that fails or hangs while a page is open. For now only in a VM; the PC waits for its GPU audit.

- `GPU=1 tools/browser-senos.sh <out>` builds the window with the `gpu` feature, which adds the `gpu` permission
  (bit 20) to the manifest. Without that build the web process never gets the device. MeoOS grants `gpu` on
  declaration, without asking, so a `GPU=1` build gives the web process (which runs code from the internet) the
  device; Vu allowed this on 27/12. `sandbox deny lara gpu` takes it away again.
- Settings > "Use graphics card" (off at first, only in a `GPU=1` build) makes every start draw as
  `lara --gpu-paint` does, from the next start on. When a start is to draw in software, Lara gives the device up
  (`C3_drop_gpu`) before it starts the engine, so web processes cannot open it. They still can after a fallback from
  the GPU, and on a MeoOS without that call.
- `lara --gpu` (compositing on Zink, Skia still on the CPU) or `lara --gpu-paint` (both on the GPU), or
  `LARA_GPU=compositor|paint`.
- The window asks for Zink only when `meo-vulkan`'s loader, ICD and `libdrm.so.2` are there and `/dev/gpu0` opens or
  refuses this program (EACCES): MeoOS may let only `lara-web` and the web process open it (`gpuaccess on lara`).
  `lara-web` then starts itself once more as `lara-web --check-gpu`, before WebKit starts the web process: that makes a
  surfaceless EGL context, checks that `GL_RENDERER` names zink, fills a small picture and reads it back. If it
  fails, crashes or takes longer than 5 s it is killed, and `lara-web` switches the environment back to softpipe and
  CPU painting (and takes `meo-vulkan` out of `LD_LIBRARY_PATH`), so a GPU that hangs never keeps Lara from opening.
- When a web process dies while the GPU is in use (a lost device, or one that hangs: MeoOS stops the process within
  about 4-8 s), `lara-web` switches the same way and loads the page again by its address, once per tab, so it and
  every later tab draw in software. What was typed into the page is lost. Once switched it stays so until Lara is
  restarted.
- `meo-vulkan`'s `libdrm.so.2` is preloaded so that Mesa and the Vulkan driver use the same one;
  `liblara-drm-bridge.so` (`web/lara-web/drm-bridge.c`, built by `tools/lara-web.sh`) adds weak stand-ins for the
  libdrm functions it lacks. They are for the test build only (`drmDevicesEqual` and `drmGetNodeTypeFromFd`
  answer without looking) and go once `meo-vulkan`'s `libdrm.so.2` has those functions. `tools/patches/mesa-surfaceless-zink-fallback.patch` lets surfaceless EGL use Zink
  without DMA-BUF export, which Venus does not have.

Measured on ARM64 QEMU with Venus (MeoOS `eb917eb3`, 4 cores, window 1200x740, Mac host with Mesa KosmicKrisp as
its Vulkan driver; median of 2-3 runs of 6 s):

| | software | Zink compositing | Zink + GPU painting |
|---|---|---|---|
| scrolling, frames/s | 27 | 55 | 55 |
| scrolling, CPU of all Lara processes | 115 % | 45 % | 35 % |
| heavy page, frames/s | 30 | 55 | 55 |
| memory used, 1 tab | 231 MB | 216 MB | 218 MB |
| memory used, 5 tabs | 357 MB | 335 MB | 345 MB |

Checked the same way: with no GPU device and with `gpu` denied the page draws in software, the same pixels as a
software build except the pointer; with Zink and GPU painting the same page differs only by anti-aliasing at
rounded corners and in text. With the host's GPU process killed or stopped in the middle of an animated page, the
page stopped, and Reload drew it in software while the GPU was still stopped.

Checked again 2027-01-01 with the windows and tabs of that day (ARM64 QEMU, MeoOS `a38b9066` with the title bar's
pinned tabs, Venus on KosmicKrisp): Settings > Performance > "Use graphics card" made the next start draw with
`--gpu-paint`, `lara-web`'s check passed (`zink Vulkan 1.4`), and three windows, one of them private, and a playing
video drew without falling back. Exercised: Zink compositing and Skia painting on the GPU in every web process. Not
exercised: a real GPU or Intel's driver, the fallbacks when the GPU fails or hangs, frames shared without a copy;
video was decoded on the CPU, and the window itself (bars, menus, lists) is always drawn on the CPU.

The frame is still read back through the CPU into shared memory. Not tried: Intel ANV on the PC, the GBM
platform.

## Not done

- Anything on x86-64 or on the PC: the pages, windows, tabs, downloads and site permissions of 2027-01-01 were
  tested in ARM64 QEMU only.
- Camera, microphone and location, reading view, printing: later phases.
- Choosing several files at once, date and colour fields.
- Pictures on the clipboard, input methods (IME), dead keys, HiDPI, blinking caret.
- Drag and drop, touch.
