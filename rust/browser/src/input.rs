//! The window's events as LibWeb's input events.

use browser_core::event::{Button, Key, Modifiers};

use crate::hub::Hub;
use crate::ipc_types::*;

type Error = Box<dyn std::error::Error>;
type Buttons = Web_UIEvents_MouseButton;
type Code = Web_UIEvents_KeyCode;

/// How far one notch of the wheel scrolls, in pixels.
const WHEEL_STEP: f64 = 100.0;

fn modifiers(held: Modifiers) -> Web_UIEvents_KeyModifier {
    use Web_UIEvents_KeyModifier as M;
    let mut value = M::Mod_None;
    for (on, flag) in [
        (held.shift, M::Mod_Shift),
        (held.ctrl, M::Mod_Ctrl),
        (held.alt, M::Mod_Alt),
    ] {
        if on {
            value = value | flag;
        }
    }
    value
}

pub fn button(button: Button) -> Buttons {
    match button {
        Button::Left => Buttons::Primary,
        Button::Right => Buttons::Secondary,
        Button::Middle => Buttons::Middle,
    }
}

/// One pointer event, at a point of the page.
pub struct Pointer {
    pub kind: Web_MouseEvent_Type,
    pub x: i32,
    pub y: i32,
    /// The button that changed.
    pub button: Buttons,
    /// The buttons held down.
    pub buttons: Buttons,
    pub modifiers: Modifiers,
    pub click_count: i32,
    /// Wheel notches, positive down and right.
    pub wheel: (i32, i32),
}

pub fn pointer(hub: &Hub, view_id: u64, pointer: Pointer) -> Result<(), Error> {
    let position = Web_DevicePixelPoint {
        x: Web_DevicePixels(pointer.x),
        y: Web_DevicePixels(pointer.y),
    };
    let (wheel_x, wheel_y) = (f64::from(pointer.wheel.0), f64::from(pointer.wheel.1));
    let event = Web_MouseEvent {
        r#type: pointer.kind,
        position: position.clone(),
        screen_position: position,
        button: pointer.button,
        buttons: pointer.buttons,
        modifiers: modifiers(pointer.modifiers),
        wheel_delta_x: wheel_x * WHEEL_STEP,
        wheel_delta_y: wheel_y * WHEEL_STEP,
        wheel_tick_120ths_x: wheel_x * 120.0,
        wheel_tick_120ths_y: wheel_y * 120.0,
        wheel_delta_precision: Web_WheelDeltaPrecision::Discrete,
        scroll_gesture_phase: Web_ScrollGesturePhase::None,
        click_count: pointer.click_count,
        async_scroll_performed_default_action: false,
        id: 0,
        scrollbar_dragged_by_compositor: None,
        pointer_data: Web_PointerInputData { properties: None },
        wheel_gesture_mark: None,
        locked_pointer_movement: None,
        ends_middle_button_scroll: false,
    };
    hub.send(hub_server::messages::ViewEnqueueMouseEvent {
        view_id,
        input_id: 0,
        event,
    })
}

pub fn key(hub: &Hub, view_id: u64, key: Key, pressed: bool, held: Modifiers) -> Result<(), Error> {
    let (code, code_point) = match key {
        Key::Char(c) => (code_of(c), u32::from(c)),
        Key::Backspace => (Code::Key_Backspace, 8),
        Key::Tab => (Code::Key_Tab, 9),
        Key::Enter => (Code::Key_Return, u32::from('\n')),
        Key::Escape => (Code::Key_Escape, 27),
        Key::Delete => (Code::Key_Delete, 127),
        Key::Insert => (Code::Key_Insert, 0),
        Key::Left => (Code::Key_Left, 0),
        Key::Right => (Code::Key_Right, 0),
        Key::Up => (Code::Key_Up, 0),
        Key::Down => (Code::Key_Down, 0),
        Key::Home => (Code::Key_Home, 0),
        Key::End => (Code::Key_End, 0),
        Key::PageUp => (Code::Key_PageUp, 0),
        Key::PageDown => (Code::Key_PageDown, 0),
        Key::Function(number) => (function(number), 0),
    };
    let event = Web_KeyEvent {
        r#type: if pressed {
            Web_KeyEvent_Type::KeyDown
        } else {
            Web_KeyEvent_Type::KeyUp
        },
        key: code,
        modifiers: modifiers(held),
        code_point,
        repeat: false,
        should_insert_text: !held.ctrl && !held.alt,
        async_scroll_performed_default_action: false,
        user_input_scroll_count_with_nothing_to_scroll: None,
        id: 0,
        editing_commands: Vec::new(),
        native_editing_binding_resolved: false,
        physical_key: code,
        unmodified_key: code,
    };
    hub.send(hub_server::messages::ViewEnqueueKeyEvent {
        view_id,
        input_id: 0,
        event,
    })
}

fn function(number: u8) -> Code {
    const KEYS: [Code; 12] = [
        Code::Key_F1,
        Code::Key_F2,
        Code::Key_F3,
        Code::Key_F4,
        Code::Key_F5,
        Code::Key_F6,
        Code::Key_F7,
        Code::Key_F8,
        Code::Key_F9,
        Code::Key_F10,
        Code::Key_F11,
        Code::Key_F12,
    ];
    KEYS.get(usize::from(number.wrapping_sub(1)))
        .copied()
        .unwrap_or(Code::Key_Invalid)
}

/// The key code of a typed character; `Key_Invalid` for one that no US key types (the text still arrives).
fn code_of(character: char) -> Code {
    use Web_UIEvents_KeyCode as K;
    const LETTERS: [Code; 26] = [
        K::Key_A,
        K::Key_B,
        K::Key_C,
        K::Key_D,
        K::Key_E,
        K::Key_F,
        K::Key_G,
        K::Key_H,
        K::Key_I,
        K::Key_J,
        K::Key_K,
        K::Key_L,
        K::Key_M,
        K::Key_N,
        K::Key_O,
        K::Key_P,
        K::Key_Q,
        K::Key_R,
        K::Key_S,
        K::Key_T,
        K::Key_U,
        K::Key_V,
        K::Key_W,
        K::Key_X,
        K::Key_Y,
        K::Key_Z,
    ];
    const DIGITS: [Code; 10] = [
        K::Key_0,
        K::Key_1,
        K::Key_2,
        K::Key_3,
        K::Key_4,
        K::Key_5,
        K::Key_6,
        K::Key_7,
        K::Key_8,
        K::Key_9,
    ];
    match character {
        'a'..='z' => LETTERS[usize::from(character as u8 - b'a')],
        'A'..='Z' => LETTERS[usize::from(character as u8 - b'A')],
        '0'..='9' => DIGITS[usize::from(character as u8 - b'0')],
        ' ' => K::Key_Space,
        ')' => K::Key_RightParen,
        '!' => K::Key_ExclamationPoint,
        '@' => K::Key_AtSign,
        '#' => K::Key_Hashtag,
        '$' => K::Key_Dollar,
        '%' => K::Key_Percent,
        '^' => K::Key_Circumflex,
        '&' => K::Key_Ampersand,
        '*' => K::Key_Asterisk,
        '(' => K::Key_LeftParen,
        '+' => K::Key_Plus,
        '-' => K::Key_Minus,
        '/' => K::Key_Slash,
        ',' => K::Key_Comma,
        '.' => K::Key_Period,
        ':' => K::Key_Colon,
        '"' => K::Key_DoubleQuote,
        '\'' => K::Key_Apostrophe,
        ';' => K::Key_Semicolon,
        '<' => K::Key_LessThan,
        '=' => K::Key_Equal,
        '>' => K::Key_GreaterThan,
        '?' => K::Key_QuestionMark,
        '[' => K::Key_LeftBracket,
        ']' => K::Key_RightBracket,
        '\\' => K::Key_Backslash,
        '_' => K::Key_Underscore,
        '{' => K::Key_LeftBrace,
        '}' => K::Key_RightBrace,
        '|' => K::Key_Pipe,
        '~' => K::Key_Tilde,
        '`' => K::Key_Backtick,
        _ => K::Key_Invalid,
    }
}
