#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error(
    "a program needs one axis set and one range per node, got {nodes} nodes, {axes} axis sets and {ranges} ranges"
)]
pub struct ProgramShapeError {
    pub nodes: usize,
    pub axes: usize,
    pub ranges: usize,
}
