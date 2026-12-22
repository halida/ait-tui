//! Lightweight scroll and list-selection helpers shared by roots/panels/modals.

/// Clamp a signed scroll delta onto a `u16` offset without overflowing.
pub fn scroll_u16(current: u16, delta: isize) -> u16 {
    if delta < 0 {
        current.saturating_sub(delta.unsigned_abs().min(u16::MAX as usize) as u16)
    } else {
        current.saturating_add(delta.min(u16::MAX as isize) as u16)
    }
}

/// Clamp a signed scroll delta onto a `usize` offset (Question/Permission style).
pub fn scroll_usize(current: usize, delta: isize) -> usize {
    if delta < 0 {
        current.saturating_sub(delta.unsigned_abs())
    } else {
        current.saturating_add(delta as usize)
    }
}

/// A minimal vertical scroll offset shared by Help / Online / Usage / Question
/// style modals. Rendering still clamps the offset against actual content.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScrollState {
    pub offset: u16,
}

impl ScrollState {
    pub fn new(offset: u16) -> Self {
        Self { offset }
    }

    pub fn get(self) -> u16 {
        self.offset
    }

    pub fn scroll_by(&mut self, delta: isize) {
        self.offset = scroll_u16(self.offset, delta);
    }

    pub fn home(&mut self) {
        self.offset = 0;
    }

    pub fn end(&mut self) {
        self.offset = u16::MAX;
    }
}

/// A lightweight list selection cursor with wrapping/clamped movement,
/// PageUp/PageDown stepping and Home/End endpoints. Zero-length lists always
/// resolve to index 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListState {
    pub selected: usize,
}

impl ListState {
    pub fn new(selected: usize) -> Self {
        Self { selected }
    }

    pub fn select_clamped(&mut self, index: usize, len: usize) {
        self.selected = if len == 0 { 0 } else { index.min(len - 1) };
    }

    pub fn move_wrap(&mut self, delta: isize, len: usize) {
        if len == 0 {
            self.selected = 0;
            return;
        }
        let len = len as isize;
        let current = self.selected.min(len as usize - 1) as isize;
        self.selected = (current + delta).rem_euclid(len) as usize;
    }

    pub fn move_clamped(&mut self, delta: isize, len: usize) {
        if len == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(len - 1) as isize;
        self.selected = (current + delta).clamp(0, len as isize - 1) as usize;
    }

    pub fn page(&mut self, delta: isize, len: usize) {
        self.move_clamped(delta, len);
    }

    pub fn home(&mut self) {
        self.selected = 0;
    }

    pub fn end(&mut self, len: usize) {
        self.selected = len.saturating_sub(1);
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_state_clamps_u16_edges_and_home_end() {
        let mut scroll = ScrollState::default();
        assert_eq!(scroll.get(), 0);
        scroll.scroll_by(-10);
        assert_eq!(scroll.get(), 0, "empty scroll cannot go negative");
        scroll.scroll_by(u16::MAX as isize + 100);
        assert_eq!(scroll.get(), u16::MAX, "positive delta clamps at u16::MAX");
        scroll.scroll_by(1);
        assert_eq!(scroll.get(), u16::MAX, "saturating_add keeps max");
        scroll.scroll_by(-5);
        assert_eq!(scroll.get(), u16::MAX - 5);
        scroll.end();
        assert_eq!(scroll.get(), u16::MAX);
        scroll.home();
        assert_eq!(scroll.get(), 0);
        assert_eq!(ScrollState::new(42).get(), 42);
        assert_eq!(scroll_u16(5, -100), 0);
        assert_eq!(scroll_u16(u16::MAX - 1, 100), u16::MAX);
    }

    #[test]
    fn list_state_handles_empty_single_page_cross_page_and_clamping() {
        let mut list = ListState::default();
        // 0 items
        list.select_clamped(9, 0);
        assert_eq!(list.selected, 0);
        list.move_wrap(3, 0);
        assert_eq!(list.selected, 0);
        list.move_clamped(-3, 0);
        assert_eq!(list.selected, 0);
        list.page(10, 0);
        assert_eq!(list.selected, 0);
        list.end(0);
        assert_eq!(list.selected, 0);

        // single item
        list.move_wrap(1, 1);
        assert_eq!(list.selected, 0);
        list.move_clamped(1, 1);
        assert_eq!(list.selected, 0);
        list.end(1);
        assert_eq!(list.selected, 0);

        // single page and wrapping
        list.select_clamped(0, 5);
        list.move_wrap(-1, 5);
        assert_eq!(list.selected, 4, "wrap backwards to last item");
        list.move_wrap(1, 5);
        assert_eq!(list.selected, 0, "wrap forwards to first item");
        list.end(5);
        assert_eq!(list.selected, 4);
        list.home();
        assert_eq!(list.selected, 0);

        // cross-page clamped movement
        list.select_clamped(2, 12);
        list.page(10, 12);
        assert_eq!(list.selected, 11, "PageDown clamps at last item");
        list.page(10, 12);
        assert_eq!(list.selected, 11);
        list.page(-10, 12);
        assert_eq!(list.selected, 1);
        list.page(-10, 12);
        assert_eq!(list.selected, 0, "PageUp clamps at first item");
        list.move_clamped(20, 12);
        assert_eq!(list.selected, 11);
        list.move_clamped(-20, 12);
        assert_eq!(list.selected, 0);
        list.select_clamped(99, 12);
        assert_eq!(list.selected, 11);
    }
}
