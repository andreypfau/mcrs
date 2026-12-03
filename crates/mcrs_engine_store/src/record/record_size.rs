#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordSize {
    Bytes(u64),
    Alone,
}
