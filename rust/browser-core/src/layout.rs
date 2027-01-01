//! Where everything is in the window, and what is under a point. Sizes come from the caller, which takes
//! them from the design tokens (include/uitheme.h), so there is no number of the design here.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// The design values that the layout needs, in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    /// The height of a tab; the strip has a line of `border` under it.
    pub tab_height: i32,
    /// The width of a tab, so that a new title never moves the others.
    pub tab_width: i32,
    /// The width down to which tabs shrink before the strip scrolls.
    pub tab_min_width: i32,
    /// The shown tab stays at least this wide, so that it keeps some title beside its close button.
    pub tab_active_min_width: i32,
    pub new_tab_width: i32,
    pub close_size: i32,
    /// The height of the toolbar without the line of `border` under it.
    pub toolbar_height: i32,
    pub toolbar_pad: i32,
    pub control_height: i32,
    pub control_gap: i32,
    pub icon_button_width: i32,
    pub border: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tab {
    pub whole: Rect,
    /// Empty when the tab has no close button: narrow tabs other than the shown one.
    pub close: Rect,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub tab_strip: Rect,
    /// Every tab, also those scrolled out of the strip.
    pub tabs: Vec<Tab>,
    /// How far the strip is scrolled, in pixels; hand it back to the next layout.
    pub scroll: i32,
    pub new_tab: Rect,
    pub toolbar: Rect,
    pub back: Rect,
    pub forward: Rect,
    pub reload: Rect,
    pub address: Rect,
    /// The menu button at the right end of the toolbar.
    pub menu: Rect,
    /// The find bar under the toolbar, while it is open.
    pub find: Option<FindBar>,
    /// The downloads button and the mark of a private window, left of the menu button; empty when not there.
    pub downloads: Rect,
    pub badge: Rect,
    /// The bookmarks bar under the toolbar; empty when not there.
    pub bar: Rect,
    pub page: Rect,
}

/// The find bar: a row of `toolbar_height` and a line, between the toolbar and the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindBar {
    pub bar: Rect,
    pub field: Rect,
    /// Where "1 of 2" is centred.
    pub count: Rect,
    pub previous: Rect,
    pub next: Rect,
    pub close: Rect,
}

/// The widest the find field gets.
const FIND_FIELD_WIDTH: i32 = 240;
/// The room for the count, which is centred in it.
const FIND_COUNT_WIDTH: i32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Tab(usize),
    CloseTab(usize),
    NewTab,
    Back,
    Forward,
    Reload,
    Address,
    Menu,
    Downloads,
    FindField,
    FindPrevious,
    FindNext,
    FindClose,
    Page,
    Nothing,
}

impl Layout {
    /// `active` is the shown tab, which is kept in view; `scroll` is the previous layout's.
    pub fn new(width: i32, height: i32, tab_count: usize, active: usize, scroll: i32, m: &Metrics) -> Self {
        let tab_strip = Rect {
            x: 0,
            y: 0,
            w: width,
            h: m.tab_height + m.border,
        };
        let room = (width - m.new_tab_width).max(0);
        let count = tab_count as i32;
        let shown = active as i32;
        let even = if count == 0 {
            0
        } else {
            (room / count).clamp(m.tab_min_width, m.tab_width)
        };
        // When the even share is narrower than the shown tab may be, the others share what it leaves.
        let (other_width, active_width) = if count > 1 && even < m.tab_active_min_width {
            let rest = (room - m.tab_active_min_width) / (count - 1);
            (
                rest.clamp(m.tab_min_width, m.tab_active_min_width),
                m.tab_active_min_width,
            )
        } else {
            (even, even)
        };
        let total = if count == 0 {
            0
        } else {
            (count - 1) * other_width + active_width
        };
        let overflow = (total - room).max(0);
        let left = shown * other_width;
        let scroll = scroll
            .clamp((left + active_width - room).max(0).min(left), left)
            .min(overflow);
        let tabs = (0..count)
            .map(|index| {
                let wider = if index > shown {
                    active_width - other_width
                } else {
                    0
                };
                let width = if index == shown { active_width } else { other_width };
                let x = index * other_width + wider - scroll;
                let whole = Rect {
                    x,
                    y: 0,
                    w: width,
                    h: m.tab_height,
                };
                let close = if width == m.tab_width || index == shown {
                    Rect {
                        // Inside the line that separates the tab from the next one.
                        x: x + width - m.border - m.close_size - m.control_gap,
                        y: (m.tab_height - m.close_size) / 2,
                        w: m.close_size,
                        h: m.close_size,
                    }
                } else {
                    Rect::default()
                };
                Tab { whole, close }
            })
            .collect();
        let new_tab = Rect {
            x: total.min(room),
            y: 0,
            w: m.new_tab_width,
            h: m.tab_height,
        };

        let toolbar = Rect {
            x: 0,
            y: tab_strip.h,
            w: width,
            h: m.toolbar_height + m.border,
        };
        let y = toolbar.y + (m.toolbar_height - m.control_height) / 2;
        let button = |index: i32| Rect {
            x: m.toolbar_pad + index * (m.icon_button_width + m.control_gap),
            y,
            w: m.icon_button_width,
            h: m.control_height,
        };
        let menu = Rect {
            x: width - m.toolbar_pad - m.icon_button_width,
            ..button(0)
        };
        let address_x = button(3).x;
        let address = Rect {
            x: address_x,
            y,
            w: (menu.x - m.control_gap - address_x).max(0),
            h: m.control_height,
        };

        let top = toolbar.y + toolbar.h;
        let page = Rect {
            x: 0,
            y: top,
            w: width,
            h: (height - top).max(0),
        };
        Self {
            tab_strip,
            tabs,
            scroll,
            new_tab,
            toolbar,
            back: button(0),
            forward: button(1),
            reload: button(2),
            address,
            menu,
            find: None,
            downloads: Rect::default(),
            badge: Rect::default(),
            bar: Rect::default(),
            page,
        }
    }

    /// Takes room from the address field for the mark of a private window and the downloads button.
    pub fn add_toolbar_extras(&mut self, badge_w: i32, downloads: bool, m: &Metrics) {
        if self.toolbar.h == 0 {
            return;
        }
        let mut right = self.menu.x - m.control_gap;
        let mut take = |w: i32| {
            right -= w;
            let area = Rect {
                x: right,
                w,
                ..self.menu
            };
            right -= m.control_gap;
            area
        };
        if badge_w > 0 {
            self.badge = take(badge_w);
        }
        if downloads {
            self.downloads = take(m.icon_button_width);
        }
        self.address.w = (right - self.address.x).max(0);
    }

    /// Puts the bookmarks bar under the toolbar; the page starts below it. Before the find bar, if both.
    pub fn add_bookmarks_bar(&mut self, height: i32) {
        if self.toolbar.h == 0 {
            return;
        }
        self.bar = Rect {
            y: self.toolbar.y + self.toolbar.h,
            h: height,
            ..self.toolbar
        };
        self.page.h = (self.page.h - height).max(0);
        self.page.y += height;
    }

    /// Puts the find bar under the toolbar; the page starts below it.
    pub fn add_find_bar(&mut self, m: &Metrics) {
        if self.find.is_some() || self.toolbar.h == 0 {
            return;
        }
        let bar = Rect {
            y: self.page.y,
            h: m.toolbar_height + m.border,
            ..self.toolbar
        };
        let y = bar.y + (m.toolbar_height - m.control_height) / 2;
        let control = |x: i32, w: i32| Rect {
            x,
            y,
            w,
            h: m.control_height,
        };
        let close = control(bar.w - m.toolbar_pad - m.icon_button_width, m.icon_button_width);
        // Field, count, up and down from the left; what the field may take is what the others leave.
        let fixed = FIND_COUNT_WIDTH + 2 * m.icon_button_width + 3 * m.control_gap;
        let room = close.x - m.control_gap - m.toolbar_pad - fixed;
        let field = control(m.toolbar_pad, room.clamp(0, FIND_FIELD_WIDTH));
        let count = control(field.x + field.w + m.control_gap, FIND_COUNT_WIDTH);
        let previous = control(count.x + count.w + m.control_gap, m.icon_button_width);
        let next = control(previous.x + previous.w + m.control_gap, m.icon_button_width);
        self.find = Some(FindBar {
            bar,
            field,
            count,
            previous,
            next,
            close,
        });
        let top = bar.y + bar.h;
        self.page.h = (self.page.y + self.page.h - top).max(0);
        self.page.y = top;
    }

    /// The layout when the tabs are in the window's title bar, the top `bar` rows: there is no strip of tabs
    /// here, and the toolbar begins below the bar.
    pub fn under_title_bar(width: i32, height: i32, bar: i32, m: &Metrics) -> Self {
        let mut layout = Self::new(width, height, 0, 0, 0, m);
        let down = bar - layout.tab_strip.h;
        layout.tab_strip.h = bar;
        layout.new_tab = Rect::default();
        for area in [
            &mut layout.toolbar,
            &mut layout.back,
            &mut layout.forward,
            &mut layout.reload,
            &mut layout.address,
            &mut layout.menu,
            &mut layout.page,
        ] {
            area.y += down;
        }
        layout.page.h = (height - layout.page.y).max(0);
        layout
    }

    /// Without the toolbar, for the pages the browser shows itself: they begin where it did.
    pub fn without_toolbar(&mut self) {
        let top = self.toolbar.y;
        self.find = None;
        self.page.h += self.page.y - top;
        self.page.y = top;
        for area in [
            &mut self.toolbar,
            &mut self.back,
            &mut self.forward,
            &mut self.reload,
            &mut self.address,
            &mut self.menu,
            &mut self.downloads,
            &mut self.badge,
            &mut self.bar,
        ] {
            *area = Rect::default();
        }
    }

    /// A page full screen: nothing but the page.
    pub fn page_only(width: i32, height: i32) -> Self {
        Self {
            page: Rect {
                x: 0,
                y: 0,
                w: width.max(0),
                h: height.max(0),
            },
            ..Self::default()
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Target {
        if self.new_tab.contains(x, y) {
            return Target::NewTab;
        }
        for (index, tab) in self.tabs.iter().enumerate() {
            if tab.close.contains(x, y) {
                return Target::CloseTab(index);
            }
            if tab.whole.contains(x, y) {
                return Target::Tab(index);
            }
        }
        if let Some(find) = &self.find {
            let areas = [
                (find.field, Target::FindField),
                (find.previous, Target::FindPrevious),
                (find.next, Target::FindNext),
                (find.close, Target::FindClose),
                (find.bar, Target::Nothing),
            ];
            if let Some(&(_, target)) = areas.iter().find(|(area, _)| area.contains(x, y)) {
                return target;
            }
        }
        let areas = [
            (self.back, Target::Back),
            (self.forward, Target::Forward),
            (self.reload, Target::Reload),
            (self.menu, Target::Menu),
            (self.downloads, Target::Downloads),
            (self.address, Target::Address),
            (self.page, Target::Page),
        ];
        areas
            .iter()
            .find(|(area, _)| area.contains(x, y))
            .map_or(Target::Nothing, |&(_, target)| target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Metrics = Metrics {
        tab_height: 22,
        tab_width: 160,
        tab_min_width: 64,
        tab_active_min_width: 96,
        new_tab_width: 24,
        close_size: 16,
        toolbar_height: 28,
        toolbar_pad: 8,
        control_height: 20,
        control_gap: 4,
        icon_button_width: 22,
        border: 1,
    };

    fn layout(tabs: usize, active: usize, scroll: i32) -> Layout {
        Layout::new(800, 600, tabs, active, scroll, &M)
    }

    #[test]
    fn the_page_fills_what_the_strips_leave() {
        let l = layout(1, 0, 0);
        assert_eq!(
            l.page,
            Rect {
                x: 0,
                y: 52,
                w: 800,
                h: 548
            }
        );
        assert_eq!((l.tab_strip.h, l.tabs[0].whole.h, l.toolbar.y), (23, 22, 23));
        assert_eq!((l.address.y, l.address.h), (27, 20));
        assert_eq!(l.tabs[0].close.x, 139);
        assert_eq!(l.address.x + l.address.w, 766);
        assert_eq!((l.menu.x, l.menu.y, l.menu.w), (770, 27, 22));
        assert_eq!(Layout::new(100, 20, 1, 0, 0, &M).page.h, 0);
    }

    #[test]
    fn under_the_title_bar() {
        let l = Layout::under_title_bar(800, 600, 26, &M);
        assert!(l.tabs.is_empty());
        assert_eq!(l.toolbar.y, 26);
        assert_eq!(l.page.y, 26 + l.toolbar.h);
        assert_eq!(l.page.y + l.page.h, 600);
        assert_eq!(l.hit(100, 10), Target::Nothing);
        assert_eq!(l.hit(l.back.x + 1, l.back.y + 1), Target::Back);
    }

    #[test]
    fn tabs_keep_their_width_then_shrink_then_scroll() {
        assert_eq!(layout(2, 1, 0).tabs[1].whole.w, 160);
        let shrunk = layout(8, 3, 0);
        assert_eq!(shrunk.tabs[0].whole.w, 97);
        assert_eq!(
            shrunk.tabs[0].close,
            Rect::default(),
            "only the shown tab keeps its button"
        );
        assert_ne!(shrunk.tabs[3].close, Rect::default());
        let many = layout(20, 19, 0);
        assert_eq!((many.tabs[0].whole.w, many.tabs[19].whole.w), (64, 96));
        assert_eq!(many.scroll, 19 * 64 + 96 - 776);
        assert_eq!(many.tabs[19].whole.x + 96, 776);
        let ten = layout(10, 0, 0);
        assert_eq!(
            (ten.tabs[0].whole.w, ten.tabs[1].whole.w, ten.tabs[1].whole.x),
            (96, 75, 96)
        );
        assert_eq!(many.new_tab.x, 776);
    }

    #[test]
    fn scrolling_moves_only_when_the_shown_tab_would_leave_the_strip() {
        let end = layout(20, 19, 0).scroll;
        assert_eq!(layout(20, 15, end).scroll, end);
        assert_eq!(
            layout(20, 2, end).scroll,
            128,
            "the shown tab comes to the left edge"
        );
        assert_eq!(layout(2, 0, end).scroll, 0);
    }

    #[test]
    fn a_page_of_the_browser_has_no_toolbar() {
        let mut layout = layout(1, 0, 0);
        layout.without_toolbar();
        assert_eq!((layout.page.y, layout.page.h), (23, 577));
        assert_eq!(layout.hit(100, 30), Target::Page);
        assert_eq!(layout.hit(0, 0), Target::Tab(0));
    }

    #[test]
    fn a_full_screen_page_has_the_whole_window() {
        let layout = Layout::page_only(800, 600);
        assert_eq!(
            layout.page,
            Rect {
                x: 0,
                y: 0,
                w: 800,
                h: 600
            }
        );
        assert_eq!(layout.hit(10, 10), Target::Page);
        assert!(layout.tabs.is_empty() && layout.toolbar == Rect::default());
    }

    #[test]
    fn the_find_bar_sits_between_toolbar_and_page() {
        let mut layout = layout(1, 0, 0);
        let page = layout.page;
        layout.add_find_bar(&M);
        let find = layout.find.unwrap();
        assert_eq!(find.bar.y, layout.toolbar.y + layout.toolbar.h);
        assert_eq!(layout.page.y, find.bar.y + find.bar.h);
        assert_eq!(layout.page.y + layout.page.h, page.y + page.h);
        assert!(find.field.w > 0 && find.field.w <= FIND_FIELD_WIDTH);
        assert!(find.field.x + find.field.w < find.count.x && find.count.x + find.count.w < find.previous.x);
        assert!(find.previous.x < find.next.x && find.next.x + find.next.w < find.close.x);
        assert_eq!(layout.hit(find.next.x + 1, find.next.y + 1), Target::FindNext);
        assert_eq!(layout.hit(find.close.x + 1, find.close.y + 1), Target::FindClose);
        assert_eq!(layout.hit(find.count.x + 1, find.count.y + 1), Target::Nothing);
        // Twice is once.
        layout.add_find_bar(&M);
        assert_eq!(layout.page.y, find.bar.y + find.bar.h);
    }

    #[test]
    fn finds_what_is_under_the_pointer() {
        let l = layout(2, 0, 0);
        let center = |r: Rect| l.hit(r.x + r.w / 2, r.y + r.h / 2);
        assert_eq!(center(l.tabs[1].close), Target::CloseTab(1));
        assert_eq!(l.hit(10, 5), Target::Tab(0));
        assert_eq!(center(l.new_tab), Target::NewTab);
        assert_eq!(center(l.back), Target::Back);
        assert_eq!(center(l.forward), Target::Forward);
        assert_eq!(center(l.reload), Target::Reload);
        assert_eq!(center(l.address), Target::Address);
        assert_eq!(center(l.menu), Target::Menu);
        assert_eq!(center(l.page), Target::Page);
        assert_eq!(l.hit(799, 5), Target::Nothing);
    }
}
