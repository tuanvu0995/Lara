//! Lara: a browser window of our own around WebKit, which runs in a process of its own, `lara-web`. See
//! docs/browser.md.

mod app;
mod browser;
mod chrome;
mod diagnose;
mod engine;
mod gfx;
mod glyphs;
mod platform;
mod popup;
mod theme;
/// The system's widget for tabs in the title bar (needs only `core` and `alloc`).
#[allow(dead_code, clippy::all)]
#[path = "../../../../sdk/rust/meokit/src/titletabs.rs"]
mod titletabs;
extern crate alloc;

#[cfg(feature = "senos")]
use platform::senos::SenosWindow as SystemWindow;
#[cfg(not(feature = "senos"))]
use platform::x11::X11Window as SystemWindow;

use platform::Window;

type Error = Box<dyn std::error::Error>;

/// What the app asks SenOS for (docs/sandbox-design.md, "Manifest"): the `c3os` note with version 1, size 16
/// and the request bits of Documents (0), Network (2), Clipboard (3), Notifications (8), Downloads (12) and
/// Desktop (13).
/// Its engine runs as the same app. The folders are asked for only when the user opens a `file://` page in one.
#[cfg(feature = "senos")]
#[used]
#[unsafe(link_section = ".note.c3os")]
static MANIFEST: [u32; 9] = [5, 16, 1, C3OS, 0, 1 | 16 << 16, REQUESTS, 0, 0];
#[cfg(feature = "senos")]
const C3OS: u32 = u32::from_le_bytes(*b"c3os");
#[cfg(all(feature = "senos", not(feature = "gpu")))]
const REQUESTS: u32 = 1 | 1 << 2 | 1 << 3 | 1 << 8 | 1 << 12 | 1 << 13;
#[cfg(all(feature = "senos", feature = "gpu"))]
const REQUESTS: u32 = 1 | 1 << 2 | 1 << 3 | 1 << 8 | 1 << 12 | 1 << 13 | 1 << 20;

const DEFAULT_ENGINE: &str = "/data/apps/lara/libexec/lara-web";
/// The content of the design's 720x460 window: the window system draws a title bar of 26 px above it and a
/// frame of 1 px on the other three sides.
const DEFAULT_SIZE: (i32, i32) = (718, 433);
/// The engine runs on SenOS too (its https pages since 26/12): `--no-engine` leaves it out.
const HAS_ENGINE: bool = true;
const USAGE: &str =
    "usage: lara [--light | --dark] [--size WIDTHxHEIGHT] [--no-engine] [--gpu | --gpu-paint] [ADDRESS...]
environment: LARA_WEB (path of the engine, lara-web), LARA_GPU (compositor | paint)";

fn parse_size(text: &str) -> Option<(i32, i32)> {
    let (width, height) = text.split_once('x')?;
    let side = |text: &str| text.parse().ok().filter(|side| (100..=8192).contains(side));
    Some((side(width)?, side(height)?))
}

fn run() -> Result<(), Error> {
    // What the system is set to, where it says.
    #[cfg(feature = "senos")]
    let dark = platform::senos::system_prefers_dark();
    #[cfg(not(feature = "senos"))]
    let dark = true;
    let mut theme = if dark { &theme::DARK } else { &theme::LIGHT };
    // A look named on the command line stays; else it follows the system's as it changes.
    let mut follows_system = true;
    let mut size = DEFAULT_SIZE;
    let mut addresses = Vec::new();
    // Naming the engine asks for the engine, also where none runs yet: how it is brought up (docs/browser.md).
    let mut engine = HAS_ENGINE || std::env::var_os("LARA_WEB").is_some();
    let mut graphics = match std::env::var("LARA_GPU").as_deref() {
        Ok("compositor") => engine::Graphics::GpuCompositor,
        Ok("paint") => engine::Graphics::GpuPaint,
        // The switch in Settings: what a start from the dock goes by.
        _ if app::settings::HAS_GPU && app::settings::Store::open().settings().gpu => {
            engine::Graphics::GpuPaint
        }
        _ => engine::Graphics::Software,
    };
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--light" => (theme, follows_system) = (&theme::LIGHT, false),
            "--dark" => (theme, follows_system) = (&theme::DARK, false),
            "--size" => size = arguments.next().and_then(|size| parse_size(&size)).ok_or(USAGE)?,
            "--no-engine" => engine = false,
            "--gpu" => graphics = engine::Graphics::GpuCompositor,
            "--gpu-paint" => graphics = engine::Graphics::GpuPaint,
            option if option.starts_with('-') => return Err(USAGE.into()),
            _ => addresses.push(argument),
        }
    }
    let path = std::env::var("LARA_WEB").unwrap_or_else(|_| DEFAULT_ENGINE.to_owned());

    // The window first: on SenOS only a process with a window may ask the user for the network, and the engine's
    // network process, a helper, never asks (docs/helpers.md).
    let mut window = SystemWindow::open("Browser", size.0, size.1)?;
    let network = !engine || window.may_use_network();
    let engine = if engine {
        engine::Engine::start(&path, graphics)?
    } else {
        engine::Engine::absent()
    };
    let open = Box::new(move || SystemWindow::open("Browser", size.0, size.1));
    let mut browser = browser::Browser::new(engine, theme, follows_system, open);
    browser.set_network(network);
    browser.run(window, &addresses)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("lara: {error}");
        std::process::exit(1);
    }
}
