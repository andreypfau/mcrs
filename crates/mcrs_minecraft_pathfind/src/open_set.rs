use crate::{Node, NodeId};

#[derive(Default)]
pub(crate) struct OpenSet(Vec<NodeId>);

impl OpenSet {
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn insert(&mut self, nodes: &mut [Node], id: NodeId) {
        if let Some(node) = nodes.get_mut(id.0) {
            let index = self.0.len();
            node.heap_index = Some(index);
            self.0.push(id);
            self.up(nodes, index);
        }
    }

    pub(crate) fn pop(&mut self, nodes: &mut [Node]) -> Option<NodeId> {
        let first = self.0.first().copied()?;
        let last = self.0.pop()?;
        nodes.get_mut(first.0)?.heap_index = None;
        if !self.0.is_empty() {
            self.put(nodes, 0, last);
            self.down(nodes, 0);
        }
        Some(first)
    }

    pub(crate) fn change_key(&mut self, nodes: &mut [Node], id: NodeId, key: f32) {
        let Some(node) = nodes.get_mut(id.0) else {
            return;
        };
        let old = node.f;
        node.f = key;
        if let Some(index) = node.heap_index {
            if key < old {
                self.up(nodes, index);
            } else {
                self.down(nodes, index);
            }
        }
    }

    fn put(&mut self, nodes: &mut [Node], index: usize, id: NodeId) {
        if let Some(slot) = self.0.get_mut(index) {
            *slot = id;
        }
        if let Some(node) = nodes.get_mut(id.0) {
            node.heap_index = Some(index);
        }
    }

    fn key(&self, nodes: &[Node], index: usize) -> f32 {
        self.0
            .get(index)
            .and_then(|id| nodes.get(id.0))
            .map_or(f32::INFINITY, |node| node.f)
    }

    fn up(&mut self, nodes: &mut [Node], mut index: usize) {
        let Some(id) = self.0.get(index).copied() else {
            return;
        };
        let key = self.key(nodes, index);
        while index > 0 {
            let parent = (index - 1) / 2;
            if key < self.key(nodes, parent) {
                if let Some(parent_id) = self.0.get(parent).copied() {
                    self.put(nodes, index, parent_id);
                }
                index = parent;
            } else {
                break;
            }
        }
        self.put(nodes, index, id);
    }

    fn down(&mut self, nodes: &mut [Node], mut index: usize) {
        let Some(id) = self.0.get(index).copied() else {
            return;
        };
        let key = self.key(nodes, index);
        while let Some(left) = index.checked_mul(2).and_then(|value| value.checked_add(1)) {
            let Some(right) = left.checked_add(1) else {
                break;
            };
            let child = if self.key(nodes, left) < self.key(nodes, right) {
                left
            } else {
                right
            };
            if self.key(nodes, child) < key {
                let Some(child_id) = self.0.get(child).copied() else {
                    break;
                };
                self.put(nodes, index, child_id);
                index = child;
            } else {
                break;
            }
        }
        self.put(nodes, index, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcrs_voxel::BlockPos;

    #[test]
    fn equal_keys_and_key_changes_preserve_the_heap_order() {
        struct Case {
            keys: &'static [f32],
            changes: &'static [(usize, f32)],
            expected: &'static [usize],
        }
        for case in [
            Case {
                keys: &[1.0, 1.0, 1.0, 1.0],
                changes: &[],
                expected: &[0, 3, 2, 1],
            },
            Case {
                keys: &[0.0, 1.0, 1.0, 2.0],
                changes: &[(0, 3.0)],
                expected: &[2, 1, 3, 0],
            },
            Case {
                keys: &[0.0, 1.0, 1.0, 2.0],
                changes: &[(3, -1.0), (3, 1.0)],
                expected: &[0, 1, 2, 3],
            },
            Case {
                keys: &[f32::INFINITY, f32::INFINITY, 2.0],
                changes: &[(0, f32::INFINITY)],
                expected: &[2, 0, 1],
            },
        ] {
            let mut nodes: Vec<_> = case
                .keys
                .iter()
                .map(|&key| {
                    let mut node = Node::new(BlockPos::new(0, 0, 0));
                    node.f = key;
                    node
                })
                .collect();
            let mut heap = OpenSet::default();
            for index in 0..nodes.len() {
                heap.insert(&mut nodes, NodeId(index));
            }
            for &(index, key) in case.changes {
                heap.change_key(&mut nodes, NodeId(index), key);
            }
            for &expected in case.expected {
                assert_eq!(heap.pop(&mut nodes), Some(NodeId(expected)));
                assert_eq!(nodes[expected].heap_index, None);
                for (index, id) in heap.0.iter().enumerate() {
                    assert_eq!(nodes[id.0].heap_index, Some(index));
                }
            }
            assert_eq!(heap.pop(&mut nodes), None);
        }
    }
}
