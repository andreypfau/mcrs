#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordDecision {
    Write,
    Skip,
}
