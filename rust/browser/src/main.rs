//! Lara: a browser window of our own around WebKit, which runs in a process of its own, `lara-web`. See
//! docs/browser.md.

mod app;
mod chrome;
mod diagnose;
mod engine;
mod gfx;
mod platform;
mod popup;
mod theme;

#[cfg(feature = "senos")]
use platform::senos::SenosWindow as SystemWindow;
#[cfg(not(feature = "senos"))]
use platform::x11::X11Window as SystemWindow;

type Error = Box<dyn std::error::Error>;

const DEFAULT_ENGINE: &str = "/data/apps/lara/libexec/lara-web";
/// The content of the design's 720x460 window: the window system draws a title bar of 26 px above it and a
/// frame of 1 px on the other three sides.
const DEFAULT_SIZE: (i32, i32) = (718, 433);
/// SenOS cannot run the engine yet.
const HAS_ENGINE: bool = !cfg!(feature = "senos");
const USAGE: &str = "usage: lara [--light | --dark] [--size WIDTHxHEIGHT] [--no-engine] [ADDRESS...]
environment: LARA_WEB (path of the engine, lara-web)";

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
    let mut size = DEFAULT_SIZE;
    let mut addresses = Vec::new();
    // Naming the engine asks for the engine, also where none runs yet: how it is brought up (docs/browser.md).
    let mut engine = HAS_ENGINE || std::env::var_os("LARA_WEB").is_some();
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--light" => theme = &theme::LIGHT,
            "--dark" => theme = &theme::DARK,
            "--size" => size = arguments.next().and_then(|size| parse_size(&size)).ok_or(USAGE)?,
            "--no-engine" => engine = false,
            option if option.starts_with('-') => return Err(USAGE.into()),
            _ => addresses.push(argument),
        }
    }
    let path = std::env::var("LARA_WEB").unwrap_or_else(|_| DEFAULT_ENGINE.to_owned());

    // The engine first: one that cannot be started is reported before a window appears.
    let engine = if engine {
        engine::Engine::start(&path)?
    } else {
        engine::Engine::absent()
    };
    let window = SystemWindow::open("Browser", size.0, size.1)?;
    app::App::new(window, engine, theme, &addresses)?.run()
}

fn main() {
    if let Err(error) = run() {
        eprintln!("lara: {error}");
        std::process::exit(1);
    }
}
