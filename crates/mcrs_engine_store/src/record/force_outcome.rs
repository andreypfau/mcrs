#[derive(Debug, PartialEq, Eq)]
pub enum ForceOutcome<E> {
    NothingLeft,
    Forced,
    Failed(E),
}
