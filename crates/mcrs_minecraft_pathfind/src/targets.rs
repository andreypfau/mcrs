use crate::path;
use crate::{Node, NodeId};
use mcrs_voxel::BlockPos;

pub(crate) struct Target {
    pub(crate) position: BlockPos,
    pub(crate) best: Option<NodeId>,
    value: f32,
    pub(crate) reached: bool,
}

#[derive(Default)]
pub(crate) struct Targets(Vec<Target>);

impl Targets {
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub(crate) fn set(&mut self, positions: &[BlockPos]) {
        self.clear();
        self.0.extend(positions.iter().map(|&position| Target {
            position,
            best: None,
            value: f32::MAX,
            reached: false,
        }));
        self.0.sort_unstable_by_key(|target| {
            let position = target.position;
            (position.x, position.y, position.z)
        });
        self.0.dedup_by_key(|target| target.position);
    }

    pub(crate) fn heuristic(&mut self, at: BlockPos, id: NodeId) -> f32 {
        let mut smallest = f32::MAX;
        for target in &mut self.0 {
            let value = distance(at, target.position);
            if value < target.value {
                target.value = value;
                target.best = Some(id);
            }
            smallest = smallest.min(value);
        }
        smallest
    }

    pub(crate) fn mark_reached(&mut self, at: BlockPos, reach: u32) -> bool {
        let mut reached = false;
        for target in &mut self.0 {
            if manhattan(at, target.position) <= u64::from(reach) {
                target.reached = true;
                reached = true;
            }
        }
        reached
    }

    pub(crate) fn select(&self, nodes: &[Node]) -> Option<&Target> {
        let reached = self.0.iter().any(|target| target.reached);
        let mut best = None;
        let mut best_key = (u64::MAX, usize::MAX);
        for target in &self.0 {
            if reached && !target.reached {
                continue;
            }
            let Some(id) = target.best else {
                continue;
            };
            let Some(node) = nodes.get(id.0) else {
                continue;
            };
            let Some(count) = path::node_count(nodes, id) else {
                continue;
            };
            let distance = if reached {
                0
            } else {
                manhattan(node.position, target.position)
            };
            if (distance, count) < best_key {
                best_key = (distance, count);
                best = Some(target);
            }
        }
        best
    }
}

pub(crate) fn distance(from: BlockPos, to: BlockPos) -> f32 {
    let dx = (i64::from(from.x) - i64::from(to.x)) as f32;
    let dy = (i64::from(from.y) - i64::from(to.y)) as f32;
    let dz = (i64::from(from.z) - i64::from(to.z)) as f32;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub(crate) fn manhattan(from: BlockPos, to: BlockPos) -> u64 {
    u64::from(from.x.abs_diff(to.x))
        + u64::from(from.y.abs_diff(to.y))
        + u64::from(from.z.abs_diff(to.z))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reached_targets_choose_node_count_before_target_order() {
        let mut nodes = vec![
            Node::new(BlockPos::new(0, 1, 0)),
            Node::new(BlockPos::new(1, 1, 0)),
            Node::new(BlockPos::new(2, 1, 0)),
        ];
        nodes[1].previous = Some(NodeId(0));
        nodes[2].previous = Some(NodeId(1));
        let mut targets = Targets::default();
        targets.set(&[BlockPos::new(3, 1, 0), BlockPos::new(-3, 1, 0)]);
        targets.0[0].reached = true;
        targets.0[1].reached = true;
        struct Case {
            first: usize,
            second: usize,
            expected_x: i32,
        }
        for case in [
            Case {
                first: 2,
                second: 1,
                expected_x: 3,
            },
            Case {
                first: 1,
                second: 1,
                expected_x: -3,
            },
        ] {
            targets.0[0].best = Some(NodeId(case.first));
            targets.0[1].best = Some(NodeId(case.second));
            assert_eq!(
                targets.select(&nodes).expect("reached target").position.x,
                case.expected_x
            );
        }
    }

    #[test]
    fn a_later_node_at_an_equal_distance_does_not_replace_the_best_node() {
        let mut targets = Targets::default();
        targets.set(&[BlockPos::new(4, 1, 0)]);
        targets.heuristic(BlockPos::new(1, 1, -1), NodeId(0));
        targets.heuristic(BlockPos::new(1, 1, 1), NodeId(1));
        assert_eq!(targets.0[0].best, Some(NodeId(0)));
    }

    #[test]
    fn distances_keep_small_offsets_at_large_coordinates_without_overflow() {
        struct Case {
            from: BlockPos,
            to: BlockPos,
            distance: f32,
            manhattan: u64,
        }
        for case in [
            Case {
                from: BlockPos::new(30_000_000, 1, 0),
                to: BlockPos::new(30_000_001, 1, 0),
                distance: 1.0,
                manhattan: 1,
            },
            Case {
                from: BlockPos::new(i32::MIN, i32::MIN, i32::MIN),
                to: BlockPos::new(i32::MAX, i32::MAX, i32::MAX),
                distance: 7_439_101_440.0,
                manhattan: 12_884_901_885,
            },
        ] {
            assert_eq!(distance(case.from, case.to), case.distance);
            assert_eq!(manhattan(case.from, case.to), case.manhattan);
        }
    }
}
