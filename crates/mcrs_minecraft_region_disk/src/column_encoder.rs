use mcrs_minecraft_anvil::{
    ErrorKind, PaletteNames, RecordCompression, RecordPayload, write_chunk,
};
use mcrs_minecraft_block::definition::Blocks;
use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_registries::Registries;
use mcrs_voxel::ColumnPos;
use rustc_hash::FxHashMap;

use crate::RegionDiskError;
use crate::stored_column::StoredColumn;

#[derive(Clone)]
pub struct ColumnEncoder {
    pub(crate) blocks: Blocks,
    pub(crate) registries: Registries,
    pub(crate) compression: RecordCompression,
}

impl ColumnEncoder {
    pub fn encode(
        &self,
        key: ColumnPos,
        column: &StoredColumn,
    ) -> Result<RecordPayload, RegionDiskError> {
        let block_names = PaletteNames::<VoxelId>::new();
        let biome_names = PaletteNames::<u8>::new();
        let mut block_map = FxHashMap::default();
        let mut biome_map = FxHashMap::default();
        crate::intern_blocks(column, &self.blocks, &block_names, &mut block_map)?;
        crate::intern_biomes(column, &self.registries, &biome_names, &mut biome_map)?;
        let nbt = write_chunk(
            &crate::chunk_of(key, column, &block_map, &biome_map)?,
            column.min_section_y,
            &block_names,
            &biome_names,
        )?;
        Ok(RecordPayload::compress(&nbt, self.compression).map_err(ErrorKind::Io)?)
    }
}
