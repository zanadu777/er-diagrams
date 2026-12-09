#![cfg(test)]
mod public_api;
pub(crate) use logical_grid::test_support::*;
pub(crate) mod cell_paint {
    pub(crate) use logical_grid::test_support::cell_paint::*;
}
pub(crate) mod viewport {
    pub(crate) use logical_grid::test_support::viewport::*;
}
pub(crate) mod workbook {
    use crate::Row;
    use gridcraft_engine::core::{CellRef, Value};
    pub(crate) use logical_grid::test_support::workbook::*;
    pub(crate) mod tests {
        include!(r"cases\workbook_tests.rs");
    }
}
pub(crate) mod tests {
    include!(r"cases\lib_tests.rs");
}
