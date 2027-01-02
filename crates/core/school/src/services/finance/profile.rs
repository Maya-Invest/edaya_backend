//! Synchronous visits during reconciliation, enabled by native cost tests.
use std::cell::Cell;

thread_local! {
    static ENTRIES: Cell<usize> = const { Cell::new(0) };
    static ACTIVE_ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn entry() {
    ENTRIES.set(ENTRIES.get() + 1);
}

pub(super) fn allocation() {
    ACTIVE_ALLOCATIONS.set(ACTIVE_ALLOCATIONS.get() + 1);
}

pub fn take() -> (usize, usize) {
    (ENTRIES.take(), ACTIVE_ALLOCATIONS.take())
}
