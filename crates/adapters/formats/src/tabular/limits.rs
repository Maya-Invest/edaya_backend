//! Bounds shared by CSV and workbook readers.
pub(super) const FILE_BYTES: usize = 5 * 1024 * 1024;
pub(super) const COLUMNS: usize = 128;
pub(super) const ROWS: usize = 10_001;
pub(super) const CELL: usize = 32768;
