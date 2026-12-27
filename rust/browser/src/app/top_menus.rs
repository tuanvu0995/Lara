//! The menus of the system's top bar (`win_set_menus`, MeoOS include/win.h): File, Edit and View hold Lara's own
//! items; the system adds its own (Close window, Quit, the Window and Help menus). An item's number is its line
//! among the item lines of the spec, so the list below is the one truth for both the spec and the choice.

use browser_core::menu::Command;

use super::{App, Error};
use crate::platform::Window;

#[derive(Clone, Copy, PartialEq)]
enum Item {
    NewTab,
    OpenAddress,
    Downloads,
    Settings,
    CloseTab,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    Reload,
    Back,
    Forward,
    ZoomIn,
    ZoomOut,
    ActualSize,
    Separator,
}

/// Label, shortcut text, item.
type Line = (&'static str, &'static str, Item);

/// Title and lines of each menu.
const MENUS: &[(&str, &[Line])] = &[
    (
        "File",
        &[
            ("New tab", "Ctrl+T", Item::NewTab),
            ("Open address", "Ctrl+L", Item::OpenAddress),
            ("-", "", Item::Separator),
            ("Downloads", "Ctrl+J", Item::Downloads),
            ("Settings", "", Item::Settings),
            ("-", "", Item::Separator),
            ("Close tab", "Ctrl+W", Item::CloseTab),
        ],
    ),
    (
        "Edit",
        &[
            ("Cut", "Ctrl+X", Item::Cut),
            ("Copy", "Ctrl+C", Item::Copy),
            ("Paste", "Ctrl+V", Item::Paste),
            ("-", "", Item::Separator),
            ("Select all", "Ctrl+A", Item::SelectAll),
            ("-", "", Item::Separator),
            ("Find", "Ctrl+F", Item::Find),
        ],
    ),
    (
        "View",
        &[
            ("Reload", "Ctrl+R", Item::Reload),
            ("-", "", Item::Separator),
            ("Back", "Alt+Left", Item::Back),
            ("Forward", "Alt+Right", Item::Forward),
            ("-", "", Item::Separator),
            ("Zoom in", "Ctrl+=", Item::ZoomIn),
            ("Zoom out", "Ctrl+-", Item::ZoomOut),
            ("Actual size", "Ctrl+0", Item::ActualSize),
        ],
    ),
];

fn items() -> impl Iterator<Item = Item> {
    MENUS
        .iter()
        .flat_map(|(_, items)| items.iter().map(|&(_, _, item)| item))
}

impl<W: Window> App<W> {
    /// Can the item be chosen now? Dimmed items cannot.
    fn can(&self, item: Item) -> bool {
        let view = self.view().and_then(|id| self.engine.view(id));
        match item {
            Item::Back => view.is_some_and(|view| view.can_go_back),
            Item::Forward => view.is_some_and(|view| view.can_go_forward),
            Item::Reload | Item::Find => view.is_some(),
            Item::ZoomIn | Item::ZoomOut | Item::ActualSize => {
                let Some(id) = self.view().filter(|_| view.is_some()) else {
                    return false;
                };
                let zoom = self.engine.zoom(id);
                match item {
                    Item::ZoomIn => zoom < super::ZOOM_STEPS[super::ZOOM_STEPS.len() - 1],
                    Item::ZoomOut => zoom > super::ZOOM_STEPS[0],
                    _ => zoom != 100,
                }
            }
            _ => true,
        }
    }

    /// The spec of the menus as they are now.
    fn menu_spec(&self) -> String {
        let mut spec = String::from("@Lara\n");
        for (title, items) in MENUS {
            spec.push_str(title);
            spec.push('\n');
            for &(label, key, item) in *items {
                spec.push('\t');
                if item != Item::Separator && !self.can(item) {
                    spec.push('!');
                }
                spec.push_str(label);
                if !key.is_empty() {
                    spec.push('\t');
                    spec.push_str(key);
                }
                spec.push('\n');
            }
        }
        spec
    }

    /// Tells the system the menus when they changed.
    pub(super) fn update_menus(&mut self) {
        let spec = self.menu_spec();
        if spec != self.menus {
            self.window.set_menus(&spec);
            self.menus = spec;
        }
    }

    /// The item with this number in the spec was chosen.
    pub(super) fn top_menu(&mut self, index: u32) -> Result<(), Error> {
        let Some(item) = items().nth(index as usize) else {
            return Ok(());
        };
        if !self.can(item) {
            return Ok(());
        }
        self.close_popups();
        self.dirty = true;
        let command = match item {
            Item::OpenAddress => return self.edit_address(),
            Item::CloseTab => return self.close_tab(self.tabs.active_index()),
            Item::Separator => return Ok(()),
            Item::Find => {
                self.open_find();
                return Ok(());
            }
            Item::ZoomIn => return self.zoom(1),
            Item::ZoomOut => return self.zoom(-1),
            Item::ActualSize => return self.zoom(0),
            Item::NewTab => Command::NewTab,
            Item::Downloads => Command::Downloads,
            Item::Settings => Command::Settings,
            Item::Cut => Command::Cut,
            Item::Copy => Command::Copy,
            Item::Paste => Command::Paste,
            Item::SelectAll => Command::SelectAll,
            Item::Reload => Command::Reload,
            Item::Back => Command::Back,
            Item::Forward => Command::Forward,
        };
        self.run_command(command)
    }
}
