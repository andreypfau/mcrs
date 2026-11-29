use mcrs_minecraft_block_entity::SignTexts;
use mcrs_voxel::BlockPos;

#[derive(Clone, Debug, PartialEq)]
pub struct SignEntity {
    pub pos: BlockPos,
    pub texts: SignTexts,
}
