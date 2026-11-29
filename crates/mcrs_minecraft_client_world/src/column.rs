use std::hash::Hash;

use bevy::math::IVec3;
use mcrs_minecraft_block::block_entity_type_keys::BlockEntityType;
use mcrs_minecraft_block_entity::{SignTexts, SignUpdate};
use mcrs_minecraft_chunk::section::Biomes;
use mcrs_minecraft_chunk::{LightStorage, PalettedContainer, SectionKind};
use mcrs_minecraft_protocol_game::chunk::{ChunkData, ChunkDataBlockEntity, LightChunk, LightData};
use mcrs_minecraft_protocol_game::light_codec::{ColumnLight, RowLight, unpack_light_data};
use mcrs_voxel::{BlockPos, BlockStateId, ColumnPos, SectionPos};

use crate::column_decode_error::ColumnDecodeError;
use crate::extent::Extent;
use crate::section::{AIR, Section};
use crate::section_light::SectionLight;
use crate::section_light_change::SectionLightChange;
use crate::sign_entity::SignEntity;
use crate::unlit_column_light::UnlitColumnLight;

pub(crate) const OPEN_SKY: u8 = 0x0f;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SectionSlot {
    Filled,
    Held,
}

#[derive(Clone)]
pub struct Column {
    min_section_y: i32,
    sections: Vec<Option<Section>>,
    light: Vec<Option<Box<[u8; SectionPos::VOLUME]>>>,
    signs: Vec<SignEntity>,
}

impl Column {
    pub fn unlit(min_section_y: i32, sections: Vec<Option<Section>>) -> Column {
        let light = (0..sections.len() + 2).map(|_| None).collect();
        Column {
            min_section_y,
            sections,
            light,
            signs: Vec::new(),
        }
    }

    pub(crate) fn arrives_unlit(&self, mode: UnlitColumnLight) -> bool {
        match mode {
            UnlitColumnLight::Off => false,
            UnlitColumnLight::Block => !self
                .light
                .iter()
                .flatten()
                .any(|row| row.iter().any(|cell| cell >> 4 != 0)),
            UnlitColumnLight::BlockAndSky => self.light.iter().all(Option::is_none),
        }
    }

    #[must_use]
    pub fn with_signs(mut self, signs: Vec<SignEntity>) -> Column {
        self.signs = signs;
        self
    }

    #[must_use]
    pub fn with_chunk_signs(self, at: ColumnPos, entries: &[ChunkDataBlockEntity<'_>]) -> Column {
        let origin = IVec3::new(at.x, 0, at.z) * SectionPos::SIZE as i32;
        let signs = entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.kind,
                    BlockEntityType::Sign | BlockEntityType::HangingSign
                )
            })
            .filter_map(|entry| {
                let packed = entry.packed_xz as u8;
                let pos = BlockPos::new(
                    origin.x + i32::from(packed >> 4),
                    i32::from(entry.y),
                    origin.z + i32::from(packed & 15),
                );
                let texts = SignTexts::from_compound(&entry.data).ok()?;
                Some(SignEntity { pos, texts })
            })
            .collect();
        self.with_signs(signs)
    }

    pub fn signs(&self) -> impl Iterator<Item = &SignEntity> {
        self.signs.iter()
    }

    pub fn holds_signs(&self) -> bool {
        !self.signs.is_empty()
    }

    pub fn decode(
        data: &ChunkData<'_>,
        light: &LightData<'_>,
        extent: Extent,
        block_state_count: usize,
        biome_count: usize,
    ) -> Result<Column, ColumnDecodeError> {
        let sections = data
            .sections(extent.sections, block_state_count, biome_count)
            .map_err(ColumnDecodeError::Sections)?
            .into_iter()
            .map(|section| {
                if section.non_empty_block_count == 0 {
                    return Ok(None);
                }
                let state = |id: mcrs_minecraft_chunk::VoxelId| {
                    BlockStateId::checked(id.0, block_state_count).unwrap_or(AIR)
                };
                let mut blocks = Box::new([AIR; SectionPos::VOLUME]);
                expand(&section.blocks, blocks.as_mut_slice(), state);
                let states = match &section.blocks {
                    PalettedContainer::Homogeneous(id) => vec![state(*id)],
                    PalettedContainer::Heterogeneous(data) => {
                        data.palette.iter().map(|id| state(*id)).collect()
                    }
                };
                Ok(Some(Section {
                    blocks,
                    biomes: biome_ids(&section.biomes, biome_count)?,
                    states,
                }))
            })
            .collect::<Result<_, ColumnDecodeError>>()?;

        let mut column = Column::unlit(extent.min_section_y, sections);
        let light =
            unpack_light_data(light, extent.sections + 2).map_err(ColumnDecodeError::Light)?;
        column.relight(&light);
        Ok(column)
    }

    pub(crate) fn relight(&mut self, update: &ColumnLight) -> Vec<i32> {
        let min_section_y = self.min_section_y;
        let mut touched = Vec::new();
        let rows = update.sky.iter().zip(&update.block);
        for (index, (row, (sky, block))) in self.light.iter_mut().zip(rows).enumerate() {
            let out = match row {
                Some(out) => out,
                None => {
                    if !matches!(sky, RowLight::Filled(_)) && !matches!(block, RowLight::Filled(_))
                    {
                        continue;
                    }
                    row.insert(Box::new([0u8; SectionPos::VOLUME]))
                }
            };
            if matches!(sky, RowLight::Unchanged) && matches!(block, RowLight::Unchanged) {
                continue;
            }
            apply_layer(sky, out, 0);
            apply_layer(block, out, 4);
            touched.push(min_section_y + index as i32 - 1);
        }
        touched
    }

    pub(crate) fn light_row(&self, sy: i32) -> Option<usize> {
        usize::try_from(sy - self.min_section_y + 1).ok()
    }

    pub(crate) fn block_state(&self, sy: i32, cell: usize) -> Option<BlockStateId> {
        let index = usize::try_from(sy - self.min_section_y).ok()?;
        match self.sections.get(index)? {
            Some(section) => section.blocks.get(cell).copied(),
            None => Some(AIR),
        }
    }

    pub(crate) fn set_block_state(
        &mut self,
        sy: i32,
        cell: usize,
        state: BlockStateId,
    ) -> Option<SectionSlot> {
        let index = usize::try_from(sy - self.min_section_y).ok()?;
        let slot = self.sections.get_mut(index)?;
        let filled = if slot.is_none() {
            SectionSlot::Filled
        } else {
            SectionSlot::Held
        };
        let section = slot.get_or_insert_with(Section::air);
        *section.blocks.get_mut(cell)? = state;
        if !section.states.contains(&state) {
            section.states.push(state);
        }
        Some(filled)
    }

    pub(crate) fn holds_section(&self, sy: i32) -> bool {
        usize::try_from(sy - self.min_section_y).is_ok_and(|index| index < self.sections.len())
    }

    pub(crate) fn has_sign(&self, at: BlockPos) -> bool {
        self.signs.iter().any(|sign| sign.pos == at)
    }

    pub(crate) fn set_sign(&mut self, at: BlockPos, update: SignUpdate) {
        match self.signs.iter_mut().find(|sign| sign.pos == at) {
            Some(sign) => sign.texts = update.applied_to(std::mem::take(&mut sign.texts)),
            None => self.signs.push(SignEntity {
                pos: at,
                texts: update.applied_to(SignTexts::default()),
            }),
        }
    }

    pub(crate) fn remove_sign(&mut self, at: BlockPos) {
        self.signs.retain(|sign| sign.pos != at);
    }

    pub(crate) fn section_light(&self, sy: i32) -> Option<SectionLight> {
        let row = self.light.get(self.light_row(sy)?)?;
        let Some(cells) = row else {
            return Some(SectionLight::default());
        };
        let mut layer = Box::new([0u8; SectionPos::VOLUME]);
        for (out, cell) in layer.iter_mut().zip(cells.iter()) {
            *out = cell & 0x0f;
        }
        let sky = LightStorage::from_field(&layer);
        for (out, cell) in layer.iter_mut().zip(cells.iter()) {
            *out = cell >> 4;
        }
        Some(SectionLight {
            sky,
            block: LightStorage::from_field(&layer),
        })
    }

    pub(crate) fn set_section_light(&mut self, sy: i32, light: SectionLightChange) -> bool {
        let Some(index) = self.light_row(sy) else {
            return false;
        };
        let Some(row) = self.light.get_mut(index) else {
            return false;
        };
        let cells = row.get_or_insert_with(|| Box::new([0u8; SectionPos::VOLUME]));
        let mut layer = Box::new([0u8; SectionPos::VOLUME]);
        for (storage, shift) in [(light.sky, 0), (light.block, 4)] {
            let Some(storage) = storage else { continue };
            storage.write_field(&mut layer);
            let keep = !(0x0f << shift);
            for (cell, value) in cells.iter_mut().zip(layer.iter()) {
                *cell = (*cell & keep) | (value << shift);
            }
        }
        true
    }

    #[inline]
    pub fn section(&self, sy: i32) -> Option<&Section> {
        let index = usize::try_from(sy - self.min_section_y).ok()?;
        self.sections.get(index)?.as_ref()
    }

    pub fn sections(&self) -> impl Iterator<Item = (i32, Option<&Section>)> {
        self.sections
            .iter()
            .enumerate()
            .map(|(index, section)| (self.min_section_y + index as i32, section.as_ref()))
    }

    #[inline]
    pub(crate) fn light(&self, sy: i32, cell: usize) -> u8 {
        let row = sy - self.min_section_y + 1;
        if row < 0 {
            return 0;
        }
        match self.light.get(row as usize) {
            Some(Some(light)) => light.get(cell).copied().unwrap_or(0),
            Some(None) => 0,
            None => OPEN_SKY,
        }
    }
}

fn expand<V: Hash + Eq + Copy + Default, const DIM: usize, T>(
    container: &PalettedContainer<V, DIM>,
    out: &mut [T],
    id: impl Fn(V) -> T,
) {
    let mut cells = out.iter_mut();
    container.for_each(|value| {
        if let Some(cell) = cells.next() {
            *cell = id(value);
        }
    });
}

fn apply_layer(row: &RowLight, out: &mut [u8; SectionPos::VOLUME], shift: u32) {
    match row {
        RowLight::Unchanged => {}
        RowLight::Empty => {
            let keep = !(0x0f << shift);
            for byte in out.iter_mut() {
                *byte &= keep;
            }
        }
        RowLight::Filled(chunk) => write_nibbles(chunk, out, shift),
    }
}

fn write_nibbles(source: &LightChunk, out: &mut [u8; SectionPos::VOLUME], shift: u32) {
    let keep = !(0x0f << shift);
    let (pairs, _) = out.as_chunks_mut::<2>();
    for ([low, high], byte) in pairs.iter_mut().zip(source.as_bytes()) {
        *low = (*low & keep) | ((byte & 0x0f) << shift);
        *high = (*high & keep) | ((byte >> 4) << shift);
    }
}

fn biome_ids(
    sent: &PalettedContainer<u8, { Biomes::SIZE }>,
    biome_count: usize,
) -> Result<PalettedContainer<u8, { Biomes::SIZE }>, ColumnDecodeError> {
    let local = |number: u8| -> Result<u8, ColumnDecodeError> {
        if usize::from(number) < biome_count {
            Ok(number)
        } else {
            Err(ColumnDecodeError::UnknownBiome(number))
        }
    };
    match sent {
        PalettedContainer::Homogeneous(number) => {
            Ok(PalettedContainer::Homogeneous(local(*number)?))
        }
        PalettedContainer::Heterogeneous(_) => {
            let mut cube = Box::new([[[0u8; Biomes::SIZE]; Biomes::SIZE]; Biomes::SIZE]);
            let mut slots = cube.as_flattened_mut().as_flattened_mut().iter_mut();
            let mut refused = Ok(());
            sent.for_each(|number| match (slots.next(), local(number)) {
                (Some(slot), Ok(id)) => *slot = id,
                (None, Ok(_)) => {}
                (_, Err(error)) => refused = Err(error),
            });
            refused?;
            Ok(PalettedContainer::from_cube(cube))
        }
    }
}
