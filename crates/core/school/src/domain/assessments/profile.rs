//! Synchronous request counters enabled by the native query-cost suite only.
use std::cell::Cell;

thread_local! {
    static RANK: Cell<usize> = const { Cell::new(0) };
    static JOIN: Cell<usize> = const { Cell::new(0) };
    static SHEET: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn rank() {
    RANK.set(RANK.get() + 1);
}
pub(crate) fn join() {
    JOIN.set(JOIN.get() + 1);
}
pub(crate) fn sheet() {
    SHEET.set(SHEET.get() + 1);
}

pub fn take() -> (usize, usize, usize) {
    (RANK.take(), JOIN.take(), SHEET.take())
}
