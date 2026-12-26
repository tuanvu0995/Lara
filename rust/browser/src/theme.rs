//! The design tokens (docs/design-system.md), from the file that tools/gentheme.py generates from
//! include/uitheme.h: the same one the toolkit uses, so no color or size is written here.

#[rustfmt::skip] // generated, and not ours to format
#[path = "../../../../rust/meokit/src/theme_tokens.rs"]
mod tokens;

use browser_core::layout::Metrics;
use browser_core::menu;

pub use tokens::{
    DS_BTN_PAD as BUTTON_PAD, DS_CARET_W as CARET_W, DS_CTRL_H as CONTROL_H, DS_FOCUS_RING as FOCUS_RING,
    DS_PINK as PINK, DS_RADIUS as RADIUS, DS_SP2 as SP2, DS_SP3 as SP3, DS_SP4 as SP4,
    DS_MENU_PAD_Y as MENU_PAD_Y, DS_MENU_ROW_H as MENU_ROW_H, DS_STATUS_H as STATUS_H, DS_TAB_MARK as TAB_MARK, DS_TEAL as TEAL,
};

// browser_core lays out the menus with sizes of its own, so that it needs no theme.
const _: () = assert!(menu::WIDTH == tokens::DS_MENU_W && menu::ROW_H == tokens::DS_MENU_ROW_H);

/// Sizes of the browser alone (docs/browser.md); the design system has no token for them yet.
const TAB_W: i32 = 160;
const TAB_MIN_W: i32 = 64;
const TAB_ACTIVE_MIN_W: i32 = 96;
/// The most characters of a title that a tab shows.
pub const TAB_TITLE_CELLS: usize = 15;
const NEW_TAB_W: i32 = 24;
pub const CLOSE_SIZE: i32 = 16;
pub const CARET_H: i32 = 14;

pub const METRICS: Metrics = Metrics {
    tab_height: tokens::DS_TAB_H,
    tab_width: TAB_W,
    tab_min_width: TAB_MIN_W,
    tab_active_min_width: TAB_ACTIVE_MIN_W,
    new_tab_width: NEW_TAB_W,
    close_size: CLOSE_SIZE,
    toolbar_height: tokens::DS_TOOLBAR_H,
    toolbar_pad: tokens::DS_TOOLBAR_PAD_X,
    control_height: tokens::DS_CTRL_H,
    control_gap: tokens::DS_CTRL_GAP,
    icon_button_width: tokens::DS_ICON_BTN_W,
    border: tokens::DS_BORDER,
};

/// The colors of one theme.
pub struct Theme {
    /// Whether it is the dark one. Pages are not told yet (docs/browser.md, "Not done").
    #[allow(dead_code)]
    pub dark: bool,
    pub bg: u32,
    /// Behind the menus and the downloads list: the design gives them the color of the bars.
    pub menu_bg: u32,
    pub surface: u32,
    pub line: u32,
    pub text: u32,
    pub dim: u32,
    pub hover: u32,
    pub on_accent: u32,
    pub text_pink: u32,
    pub text_yellow: u32,
    pub text_red: u32,
    pub text_teal: u32,
    pub button_disabled: u32,
    pub button_disabled_line: u32,
    pub on_button_disabled: u32,
    pub default_hover: u32,
}

macro_rules! theme {
    ($dark:literal, $($field:ident = $token:ident),+ $(,)?) => {
        Theme { dark: $dark, $($field: tokens::$token),+ }
    };
}

pub const DARK: Theme = theme!(
    true,
    bg = DS_DARK_BG,
    menu_bg = DS_DARK_BAR_BG,
    surface = DS_DARK_SURFACE,
    line = DS_DARK_LINE,
    text = DS_DARK_TEXT,
    dim = DS_DARK_DIM,
    hover = DS_DARK_HOVER,
    on_accent = DS_DARK_ON_ACCENT,
    text_pink = DS_DARK_TEXT_PINK,
    text_yellow = DS_DARK_TEXT_YELLOW,
    text_red = DS_DARK_TEXT_RED,
    text_teal = DS_DARK_TEXT_TEAL,
    button_disabled = DS_DARK_BUTTON_DISABLED,
    button_disabled_line = DS_DARK_BUTTON_DISABLED_LINE,
    on_button_disabled = DS_DARK_ON_BUTTON_DISABLED,
    default_hover = DS_DARK_DEFAULT_HOVER,
);

pub const LIGHT: Theme = theme!(
    false,
    bg = DS_LIGHT_BG,
    menu_bg = DS_LIGHT_BAR_BG,
    surface = DS_LIGHT_SURFACE,
    line = DS_LIGHT_LINE,
    text = DS_LIGHT_TEXT,
    dim = DS_LIGHT_DIM,
    hover = DS_LIGHT_HOVER,
    on_accent = DS_LIGHT_ON_ACCENT,
    text_pink = DS_LIGHT_TEXT_PINK,
    text_yellow = DS_LIGHT_TEXT_YELLOW,
    text_red = DS_LIGHT_TEXT_RED,
    text_teal = DS_LIGHT_TEXT_TEAL,
    button_disabled = DS_LIGHT_BUTTON_DISABLED,
    button_disabled_line = DS_LIGHT_BUTTON_DISABLED_LINE,
    on_button_disabled = DS_LIGHT_ON_BUTTON_DISABLED,
    default_hover = DS_LIGHT_DEFAULT_HOVER,
);
