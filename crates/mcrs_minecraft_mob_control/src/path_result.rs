use mcrs_minecraft_pathfind::Path;
use mcrs_voxel::BlockPos;

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PathResult {
    Search(Path),
    Current,
    NoPath,
    NoPathToEntity,
}

pub(crate) fn raise_cauldrons(path: &mut Path, is_cauldron: impl Fn(BlockPos) -> bool) {
    let mut nodes = path.nodes.as_mut_slice();
    while let Some((node, rest)) = nodes.split_first_mut() {
        if is_cauldron(node.position) {
            let old_y = node.position.y;
            let Some(y) = old_y.checked_add(1) else {
                path.nodes.clear();
                path.next = 0;
                return;
            };
            node.position.y = y;
            if let Some(next) = rest.first_mut()
                && old_y >= next.position.y
            {
                let position = BlockPos::new(next.position.x, y, next.position.z);
                *next = node.clone();
                next.position = position;
            }
        }
        nodes = rest;
    }
}
