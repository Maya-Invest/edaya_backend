mod cells;
mod guidance;
mod reader;
mod writer;

pub(super) use reader::read;
pub(super) use writer::write;

const BAD: &str = "IMPORT_XLSX_INVALID";
const LIMIT: &str = "IMPORT_WORKBOOK_LIMIT";
const TYPE: &str = "IMPORT_CELL_TYPE_UNSUPPORTED";
const MAX: u64 = 8 << 20;
