use mcrs_minecraft_chunk::section::Biomes;
use mcrs_minecraft_chunk::{PalettedContainer, SectionKind};
use mcrs_voxel::{BlockStateId, SectionPos};

pub const AIR: BlockStateId = BlockStateId::AIR;

#[derive(Clone)]
pub struct Section {
    pub blocks: Box<[BlockStateId; SectionPos::VOLUME]>,
    pub biomes: PalettedContainer<u8, { Biomes::SIZE }>,
    pub states: Vec<BlockStateId>,
}

impl Section {
    pub(crate) fn air() -> Section {
        Section {
            blocks: Box::new([AIR; SectionPos::VOLUME]),
            biomes: PalettedContainer::Homogeneous(0),
            states: vec![AIR],
        }
    }
}
