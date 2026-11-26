use mcrs_minecraft_pathfind::Node;
use mcrs_minecraft_pathfind::Path;

use crate::PathResult;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathAcceptance {
    Changed,
    Same,
    Dropped,
}

#[must_use]
pub(crate) fn acceptance(current: &Path, result: &PathResult) -> PathAcceptance {
    match result {
        PathResult::NoPathToEntity => PathAcceptance::Same,
        PathResult::NoPath => PathAcceptance::Dropped,
        PathResult::Current => {
            if current.next < current.nodes.len() {
                PathAcceptance::Same
            } else {
                PathAcceptance::Dropped
            }
        }
        PathResult::Search(result) => nodes_acceptance(current, &result.nodes, result.next),
    }
}

#[must_use]
pub(crate) fn nodes_acceptance(current: &Path, nodes: &[Node], next: usize) -> PathAcceptance {
    if next >= nodes.len() {
        PathAcceptance::Dropped
    } else if current.next < current.nodes.len()
        && current.nodes.len() == nodes.len()
        && current
            .nodes
            .iter()
            .zip(nodes)
            .all(|(a, b)| a.position == b.position)
    {
        PathAcceptance::Same
    } else {
        PathAcceptance::Changed
    }
}
