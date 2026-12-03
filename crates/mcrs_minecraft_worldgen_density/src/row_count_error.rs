#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error(
    "the output holds {actual} values, expected one row of {row} values for each of {rows} rows"
)]
pub struct RowCountError {
    pub rows: usize,
    pub row: usize,
    pub actual: usize,
}
