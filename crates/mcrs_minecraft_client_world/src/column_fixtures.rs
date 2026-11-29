use mcrs_minecraft_chunk::{PalettedContainer, VoxelId};
use mcrs_minecraft_protocol::Encode;
use mcrs_minecraft_protocol_game::chunk::{ChunkSection, LightChunk, encode_section};
use mcrs_minecraft_protocol_game::section::{biome_direct_bits, block_direct_bits};
use mcrs_minecraft_volume::{BiomeVolume, BlockVolume, LightVolume};
use mcrs_voxel::{BlockPos, BlockStateId, ColumnPos, SectionPos};

use crate::column::OPEN_SKY;
use crate::column_change::ColumnChange;
use crate::column_store::ColumnStore;
use crate::extent::Extent;
use crate::section::AIR;

pub(crate) fn state(number: u16) -> BlockStateId {
    BlockStateId::checked(number, 1 << 16).expect("every u16 names a state")
}

pub(crate) fn block(store: &impl BlockVolume, x: i32, y: i32, z: i32) -> BlockStateId {
    store.block(BlockPos::new(x, y, z)).unwrap_or(AIR)
}

pub(crate) fn light(store: &impl LightVolume, x: i32, y: i32, z: i32) -> u8 {
    store.light(BlockPos::new(x, y, z)).unwrap_or(OPEN_SKY)
}

pub(crate) fn biome(
    store: &impl BiomeVolume,
    sx: i32,
    sy: i32,
    sz: i32,
    cell: (i32, i32, i32),
) -> u16 {
    let size = SectionPos::SIZE as i32;
    let at = BlockPos::new(sx * size + cell.0, sy * size + cell.1, sz * size + cell.2);
    store.biome_at(at).unwrap_or(0)
}

pub(crate) const EXTENT: Extent = Extent {
    min_section_y: -1,
    sections: 2,
};

pub(crate) fn encoded<T: Encode>(value: &T) -> Vec<u8> {
    let mut bytes = Vec::new();
    value.encode(&mut bytes).expect("encode");
    bytes
}

pub(crate) const BLOCK_STATE_COUNT: usize = 40_000;
pub(crate) const BIOME_REGISTRY_LEN: usize = 16;

pub(crate) fn written(section: &ChunkSection) -> Vec<u8> {
    let mut bytes = Vec::new();
    encode_section(
        section.non_empty_block_count,
        section.fluid_count,
        &section.blocks,
        &section.biomes,
        block_direct_bits(BLOCK_STATE_COUNT),
        biome_direct_bits(BIOME_REGISTRY_LEN),
        &mut bytes,
    )
    .expect("write section");
    bytes
}

pub(crate) fn air_section() -> ChunkSection {
    ChunkSection {
        non_empty_block_count: 0,
        fluid_count: 0,
        blocks: PalettedContainer::Homogeneous(VoxelId(0)),
        biomes: PalettedContainer::Homogeneous(3),
    }
}

pub(crate) fn section_of_states(ids: &[u32]) -> ChunkSection {
    let cells: Vec<VoxelId> = ids.iter().map(|&id| VoxelId(id as u16)).collect();
    ChunkSection {
        non_empty_block_count: ids.iter().filter(|&&id| id != 0).count() as u16,
        fluid_count: 0,
        blocks: PalettedContainer::from_cells(&cells).unwrap(),
        biomes: PalettedContainer::Homogeneous(3),
    }
}

pub(crate) fn one_lit_cell(cell: usize, level: u8) -> LightChunk {
    let mut nibbles = [0u8; 2048];
    nibbles[cell / 2] = level << ((cell % 2) * 4);
    LightChunk::new(nibbles)
}

pub(crate) fn drained(store: &mut ColumnStore) -> Vec<ColumnChange> {
    let mut changes = Vec::new();
    store.drain_changes(&mut changes);
    changes
}

pub(crate) fn observed(change: &ColumnChange) -> (&'static str, ColumnPos, Vec<i32>) {
    match change {
        ColumnChange::Arrived(pos, _) => ("arrived", *pos, Vec::new()),
        ColumnChange::Departed(pos, _) => ("departed", *pos, Vec::new()),
        ColumnChange::Relit(pos, rows) => ("relit", *pos, rows.clone()),
        ColumnChange::Filled(at) => ("filled", ColumnPos::from(*at), Vec::new()),
        ColumnChange::Reblocked(at, _) => ("reblocked", ColumnPos::from(*at), Vec::new()),
        ColumnChange::Signed(at) => ("signed", ColumnPos::from(*at), Vec::new()),
    }
}
