//! What a window reports to the browser, whatever the window system is.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// A key, by what it types (`Char`) or by what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Backspace,
    Tab,
    Enter,
    Escape,
    Delete,
    Insert,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// F1 to F12.
    Function(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Resize {
        width: i32,
        height: i32,
    },
    /// The window system lost what was on screen.
    Redraw,
    Focus(bool),
    /// The clipboard that was asked for is ready (`Window::take_clipboard`).
    Clipboard,
    PointerMove {
        x: i32,
        y: i32,
        modifiers: Modifiers,
    },
    PointerButton {
        x: i32,
        y: i32,
        button: Button,
        pressed: bool,
        modifiers: Modifiers,
        time_ms: u64,
    },
    /// The wheel, in notches; positive is down and right.
    Wheel {
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
        /// A trackpad's travel in pixels, positive down; 0 for a wheel. With it, `dy` is 0 until the travel
        /// adds up to a notch.
        pixels: i32,
        modifiers: Modifiers,
    },
    Key {
        key: Key,
        pressed: bool,
        modifiers: Modifiers,
    },
    /// The user asked to close the window.
    Close,
    /// The system switched between its light and dark looks.
    Theme {
        dark: bool,
    },
    /// The system's file chooser closed (`Window::take_file`).
    FilePicked,
    /// Another app handed a link over (`Window::take_link`).
    Link,
    /// A question put to KeyApp ended: its number and `KEYAPP_*` (`include/keyapp.h`).
    KeyApp {
        request: i32,
        result: u8,
    },
    /// An item of the top bar's menus was chosen: its number among the item lines given to `set_menus`.
    Menu(u32),
}

/// Counts double and triple clicks from button presses.
#[derive(Debug, Default)]
pub struct ClickCounter {
    last: Option<(Button, i32, i32, u64)>,
    count: i32,
}

impl ClickCounter {
    const TIME_MS: u64 = 400;
    const DISTANCE: i32 = 4;

    /// The number of this press in its series: 1, 2, 3.
    pub fn press(&mut self, button: Button, x: i32, y: i32, time_ms: u64) -> i32 {
        let repeats = self.last.is_some_and(|(last_button, last_x, last_y, last_time)| {
            last_button == button
                && (x - last_x).abs() <= Self::DISTANCE
                && (y - last_y).abs() <= Self::DISTANCE
                && time_ms.saturating_sub(last_time) <= Self::TIME_MS
        });
        self.count = if repeats { self.count % 3 + 1 } else { 1 };
        self.last = Some((button, x, y, time_ms));
        self.count
    }
}

#[cfg(test)]
mod tests {
    use super::{Button, ClickCounter};

    #[test]
    fn counts_clicks_close_in_time_and_place() {
        let mut clicks = ClickCounter::default();
        assert_eq!(clicks.press(Button::Left, 10, 10, 0), 1);
        assert_eq!(clicks.press(Button::Left, 12, 10, 300), 2);
        assert_eq!(clicks.press(Button::Left, 12, 10, 600), 3);
        assert_eq!(clicks.press(Button::Left, 12, 10, 700), 1);
        assert_eq!(clicks.press(Button::Right, 12, 10, 800), 1);
        assert_eq!(clicks.press(Button::Right, 40, 10, 900), 1);
        assert_eq!(clicks.press(Button::Right, 40, 10, 2000), 1);
    }
}
