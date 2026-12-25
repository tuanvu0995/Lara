//! The pure logic of the browser front end: tabs, the address bar, the window layout, input events and
//! the protocol with the engine process. No dependencies and no `unsafe`; see docs/browser.md.
#![forbid(unsafe_code)]

pub mod address;
pub mod downloads;
pub mod event;
pub mod layout;
pub mod line_edit;
pub mod load_error;
pub mod menu;
pub mod progress;
pub mod search;
pub mod settings;
pub mod tabs;
pub mod text;
pub mod wire;
