//! The open tabs and which one is shown. `T` is what a tab holds; the caller decides what that is.

#[derive(Debug)]
pub struct Tabs<T> {
    items: Vec<T>,
    active: usize,
}

impl<T> Default for Tabs<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            active: 0,
        }
    }
}

impl<T> Tabs<T> {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.items.iter_mut()
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        self.items.get(index)
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active(&self) -> Option<&T> {
        self.items.get(self.active)
    }

    pub fn active_mut(&mut self) -> Option<&mut T> {
        self.items.get_mut(self.active)
    }

    /// Adds a tab at the end and shows it.
    pub fn open(&mut self, tab: T) {
        self.items.push(tab);
        self.active = self.items.len() - 1;
    }

    /// Adds a tab at `index` (at the end when past it) and shows it.
    pub fn insert(&mut self, index: usize, tab: T) {
        let index = index.min(self.items.len());
        self.items.insert(index, tab);
        self.active = index;
    }

    /// Shows the tab at `index`; an index out of range changes nothing.
    pub fn activate(&mut self, index: usize) {
        if index < self.items.len() {
            self.active = index;
        }
    }

    /// Shows the tab `delta` places further, wrapping around.
    pub fn cycle(&mut self, delta: isize) {
        if !self.items.is_empty() {
            self.active = (self.active as isize + delta).rem_euclid(self.items.len() as isize) as usize;
        }
    }

    /// Puts the tab at `from` to the place `to` (its index afterwards); the shown tab stays the shown one.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.items.len() || to >= self.items.len() {
            return;
        }
        let tab = self.items.remove(from);
        self.items.insert(to, tab);
        self.active = if self.active == from {
            to
        } else if from < self.active && self.active <= to {
            self.active - 1
        } else if to <= self.active && self.active < from {
            self.active + 1
        } else {
            self.active
        };
    }

    /// Removes a tab. When it was the shown one, its right neighbor is shown, or else the left one.
    pub fn close(&mut self, index: usize) -> Option<T> {
        if index >= self.items.len() {
            return None;
        }
        let tab = self.items.remove(index);
        if index < self.active || self.active == self.items.len() {
            self.active = self.active.saturating_sub(1);
        }
        Some(tab)
    }
}

#[cfg(test)]
mod tests {
    use super::Tabs;

    fn tabs(count: u32) -> Tabs<u32> {
        let mut tabs = Tabs::default();
        (0..count).for_each(|tab| tabs.open(tab));
        tabs
    }

    #[test]
    fn a_moved_tab_keeps_which_one_is_shown() {
        let mut t = tabs(4);
        t.activate(1);
        t.move_tab(1, 3);
        assert_eq!(
            (t.iter().copied().collect::<Vec<_>>(), t.active_index()),
            (vec![0, 2, 3, 1], 3)
        );
        t.move_tab(0, 2);
        assert_eq!(
            (t.iter().copied().collect::<Vec<_>>(), *t.active().unwrap()),
            (vec![2, 3, 0, 1], 1)
        );
        t.move_tab(3, 0);
        assert_eq!(
            (t.iter().copied().collect::<Vec<_>>(), *t.active().unwrap()),
            (vec![1, 2, 3, 0], 1)
        );
        t.activate(2);
        t.move_tab(0, 3);
        assert_eq!(*t.active().unwrap(), 3);
    }

    #[test]
    fn a_new_tab_is_shown() {
        assert_eq!(tabs(3).active(), Some(&2));
    }

    #[test]
    fn closing_keeps_a_sensible_tab_shown() {
        let mut t = tabs(4);
        t.activate(1);
        assert_eq!(t.close(1), Some(1));
        assert_eq!(t.active(), Some(&2), "right neighbor");
        t.close(0);
        assert_eq!(t.active(), Some(&2), "a tab before the shown one");
        t.activate(1);
        t.close(1);
        assert_eq!(t.active(), Some(&2), "last tab: left neighbor");
        t.close(0);
        assert!(t.is_empty());
        assert_eq!(t.active(), None);
        assert_eq!(t.close(0), None);
    }

    #[test]
    fn cycles_both_ways() {
        let mut t = tabs(3);
        t.cycle(1);
        assert_eq!(t.active_index(), 0);
        t.cycle(-1);
        assert_eq!(t.active_index(), 2);
        t.activate(9);
        assert_eq!(t.active_index(), 2);
    }
}
