use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::ecs::prelude::Resource;
use mcrs_minecraft_block_entity::SignUpdate;
use mcrs_minecraft_entity_visual::TickingArea;
use mcrs_minecraft_protocol_game::light_codec::ColumnLight;
use mcrs_voxel::{BlockPos, BlockStateId, ColumnPos, LocalPos, SectionPos};

use crate::column::{Column, SectionSlot};
use crate::column_change::ColumnChange;
use crate::columns::{Columns, column_volume};
use crate::dimension::Dimension;
use crate::dimension_switch::DimensionSwitch;
use crate::extent::Extent;
use crate::light_check::LightCheck;
use crate::neighbourhood::Neighbourhood;
use crate::section_light::SectionLight;
use crate::section_light_change::SectionLightChange;
use crate::unlit_column_light::UnlitColumnLight;

#[derive(Resource, Default, Clone)]
pub struct ColumnStore {
    dimension: Option<Dimension>,
    columns: HashMap<ColumnPos, Arc<Column>>,
    changes: Vec<ColumnChange>,
    light_checks: Vec<LightCheck>,
    unlit_light: UnlitColumnLight,
    unlit_arrivals: HashSet<ColumnPos>,
}

impl ColumnStore {
    pub fn enter(&mut self, dimension: impl Into<Dimension>) -> DimensionSwitch {
        let dimension = dimension.into();
        if self.dimension.as_ref() == Some(&dimension) {
            return DimensionSwitch::Kept;
        }
        for (pos, column) in self.columns.drain() {
            self.changes.push(ColumnChange::Departed(pos, column));
        }
        self.dimension = Some(dimension);
        self.light_checks.clear();
        self.unlit_arrivals.clear();
        DimensionSwitch::Switched
    }

    pub fn clear(&mut self) {
        for (pos, column) in self.columns.drain() {
            self.changes.push(ColumnChange::Departed(pos, column));
        }
        self.dimension = None;
        self.light_checks.clear();
        self.unlit_arrivals.clear();
    }

    pub fn has_sky_light(&self) -> bool {
        self.dimension
            .as_ref()
            .is_some_and(|dimension| dimension.sky_light)
    }

    pub(crate) fn holds_nothing(&self) -> bool {
        self.columns.is_empty() && self.dimension.is_none()
    }

    pub fn set_unlit_light(&mut self, mode: UnlitColumnLight) {
        self.unlit_light = mode;
        if mode == UnlitColumnLight::Off {
            self.unlit_arrivals.clear();
        }
    }

    pub fn unlit_light(&self) -> UnlitColumnLight {
        self.unlit_light
    }

    pub fn insert(&mut self, pos: ColumnPos, column: Column) {
        self.unlit_arrivals.remove(&pos);
        if column.arrives_unlit(self.unlit_light) {
            self.unlit_arrivals.insert(pos);
        }
        let column = Arc::new(column);
        if let Some(old) = self.columns.insert(pos, column.clone()) {
            self.changes.push(ColumnChange::Departed(pos, old));
        }
        self.changes.push(ColumnChange::Arrived(pos, column));
    }

    pub fn relight(&mut self, pos: ColumnPos, update: &ColumnLight) {
        if let Some(column) = self.columns.get_mut(&pos) {
            let rows = Arc::make_mut(column).relight(update);
            if !rows.is_empty() {
                self.changes.push(ColumnChange::Relit(pos, rows));
            }
        }
    }

    pub fn remove(&mut self, pos: ColumnPos) {
        self.unlit_arrivals.remove(&pos);
        if let Some(old) = self.columns.remove(&pos) {
            self.changes.push(ColumnChange::Departed(pos, old));
        }
    }

    pub fn set_block(&mut self, at: BlockPos, state: BlockStateId) -> Option<BlockStateId> {
        let section_pos = SectionPos::from(at);
        let column_pos = ColumnPos::from(at);
        let cell = LocalPos::from(at).index();
        let column = self.columns.get_mut(&column_pos)?;
        let old = column.block_state(section_pos.y, cell)?;
        if old == state {
            return None;
        }
        if Arc::make_mut(column).set_block_state(section_pos.y, cell, state)? == SectionSlot::Filled
        {
            self.changes.push(ColumnChange::Filled(section_pos));
        }
        self.changes.push(ColumnChange::Reblocked(at, state));
        self.light_checks.push(LightCheck {
            pos: at,
            old,
            new: state,
        });
        Some(old)
    }

    pub(crate) fn has_unlit_arrivals(&self) -> bool {
        !self.unlit_arrivals.is_empty()
    }

    pub(crate) fn is_unlit_arrival(&self, pos: ColumnPos) -> bool {
        self.unlit_arrivals.contains(&pos)
    }

    pub(crate) fn take_unlit_arrivals(&mut self, into: &mut Vec<ColumnPos>) {
        into.extend(self.unlit_arrivals.drain());
    }

    pub(crate) fn take_unlit_among(
        &mut self,
        named: impl IntoIterator<Item = ColumnPos>,
        into: &mut Vec<ColumnPos>,
    ) {
        into.extend(
            named
                .into_iter()
                .filter(|pos| self.unlit_arrivals.remove(pos)),
        );
    }

    pub fn set_sign(&mut self, at: BlockPos, update: SignUpdate) -> bool {
        let Some(column) = self.columns.get_mut(&ColumnPos::from(at)) else {
            return false;
        };
        if !column.holds_section(SectionPos::from(at).y) {
            return false;
        }
        Arc::make_mut(column).set_sign(at, update);
        self.changes.push(ColumnChange::Signed(at));
        true
    }

    pub fn remove_sign(&mut self, at: BlockPos) -> bool {
        let Some(column) = self.columns.get_mut(&ColumnPos::from(at)) else {
            return false;
        };
        if !column.has_sign(at) {
            return false;
        }
        Arc::make_mut(column).remove_sign(at);
        self.changes.push(ColumnChange::Signed(at));
        true
    }

    pub fn has_sign(&self, at: BlockPos) -> bool {
        self.columns
            .get(&ColumnPos::from(at))
            .is_some_and(|column| column.has_sign(at))
    }

    pub(crate) fn has_light_checks(&self) -> bool {
        !self.light_checks.is_empty()
    }

    pub(crate) fn drain_light_checks(&mut self, into: &mut Vec<LightCheck>) {
        into.append(&mut self.light_checks);
    }

    pub(crate) fn section_light(&self, at: SectionPos) -> Option<SectionLight> {
        self.columns.get(&ColumnPos::from(at))?.section_light(at.y)
    }

    pub(crate) fn set_section_light(&mut self, at: SectionPos, light: SectionLightChange) {
        let pos = ColumnPos::from(at);
        let Some(column) = self.columns.get_mut(&pos) else {
            return;
        };
        if column.light_row(at.y).is_none() {
            return;
        }
        if !Arc::make_mut(column).set_section_light(at.y, light) {
            return;
        }
        self.changes.push(ColumnChange::Relit(pos, vec![at.y]));
    }

    pub(crate) fn has_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    pub fn drain_changes(&mut self, into: &mut Vec<ColumnChange>) {
        into.append(&mut self.changes);
    }

    pub fn around(&self, origin: ColumnPos) -> Neighbourhood {
        Neighbourhood::new(
            self.extent(),
            origin,
            std::array::from_fn(|index| {
                let (dx, dz) = (index as i32 % 3 - 1, index as i32 / 3 - 1);
                self.columns
                    .get(&ColumnPos::new(origin.x + dx, origin.z + dz))
                    .cloned()
            }),
        )
    }

    pub fn get(&self, pos: ColumnPos) -> Option<&Arc<Column>> {
        self.columns.get(&pos)
    }

    pub fn holds(&self, pos: ColumnPos) -> bool {
        self.columns.contains_key(&pos)
    }

    pub fn resident(&self) -> impl Iterator<Item = (ColumnPos, &Arc<Column>)> + '_ {
        self.columns.iter().map(|(pos, column)| (*pos, column))
    }

    pub fn len(&self) -> usize {
        self.columns.len()
    }

    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }
}

impl Columns for ColumnStore {
    fn extent(&self) -> Option<Extent> {
        self.dimension.as_ref().map(|dimension| dimension.extent)
    }

    #[inline]
    fn column(&self, sx: i32, sz: i32) -> Option<&Column> {
        self.columns.get(&ColumnPos::new(sx, sz)).map(Arc::as_ref)
    }
}

impl TickingArea for ColumnStore {
    fn holds(&self, column: ColumnPos) -> bool {
        ColumnStore::holds(self, column)
    }
}

column_volume!(ColumnStore);

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use mcrs_minecraft_block::block_entity_type_keys::BlockEntityType;
    use mcrs_minecraft_block_entity::SignUpdate;
    use mcrs_minecraft_chunk::VoxelId;
    use mcrs_minecraft_chunk::section::Biomes;
    use mcrs_minecraft_chunk::{PalettedContainer, SectionKind};
    use mcrs_minecraft_protocol::Decode;
    use mcrs_minecraft_protocol::VarInt;
    use mcrs_minecraft_protocol_game::chunk::{
        ChunkData, ChunkDataBlockEntity, ChunkSection, LightData,
    };
    use mcrs_minecraft_protocol_game::clientbound::{
        ClientboundLevelChunkWithLight, ClientboundLightUpdate,
    };
    use mcrs_minecraft_protocol_game::light_codec::{RowLight, unpack_light_data};

    use super::*;
    use crate::column::OPEN_SKY;
    use crate::column_decode_error::ColumnDecodeError;
    use crate::column_fixtures::{
        BIOME_REGISTRY_LEN, BLOCK_STATE_COUNT, EXTENT, air_section, biome, block, drained, encoded,
        light, observed, one_lit_cell, section_of_states, state, written,
    };
    use crate::section::AIR;
    use crate::sign_entity::SignEntity;

    #[test]
    fn a_relight_moves_a_remembered_column_to_a_new_handle() {
        let pos = ColumnPos::new(0, 0);
        let mut store = ColumnStore::default();
        store.insert(
            pos,
            Column::unlit(EXTENT.min_section_y, vec![None; EXTENT.sections]),
        );
        store.drain_changes(&mut Vec::new());
        let remembered = Arc::downgrade(store.get(pos).expect("resident"));

        let rows = EXTENT.sections + 2;
        let mut sky: Vec<RowLight> = (0..rows).map(|_| RowLight::Unchanged).collect();
        sky[1] = RowLight::Filled(one_lit_cell(0, 15));
        let block = (0..rows).map(|_| RowLight::Unchanged).collect();
        store.relight(pos, &ColumnLight { sky, block });

        assert_ne!(
            remembered.as_ptr(),
            Arc::as_ptr(store.get(pos).expect("resident"))
        );
    }

    #[test]
    fn a_decoded_packet_reads_back_where_it_put_its_blocks_and_its_light() {
        let cell = LocalPos::new(3, 5, 7).index();
        let mut states = vec![0u32; SectionPos::VOLUME];
        states[cell] = 42;
        let blob = [air_section(), section_of_states(&states)]
            .iter()
            .flat_map(written)
            .collect::<Vec<u8>>();

        let lit_row = 1u64 << 2;
        let packet = ClientboundLevelChunkWithLight {
            pos: ColumnPos::new(1, -2),
            chunk_data: ChunkData {
                data: &blob,
                ..Default::default()
            },
            light_data: LightData {
                sky_light_mask: Cow::Owned(vec![lit_row]),
                block_light_mask: Cow::Owned(vec![lit_row]),
                sky_light_arrays: Cow::Owned(vec![one_lit_cell(cell, 7)]),
                block_light_arrays: Cow::Owned(vec![one_lit_cell(cell, 2)]),
                ..Default::default()
            },
        };

        let bytes = encoded(&packet);
        let mut reader = bytes.as_slice();
        let packet = ClientboundLevelChunkWithLight::decode(&mut reader).expect("decode packet");
        assert!(reader.is_empty(), "{} bytes left unread", reader.len());

        let mut store = ColumnStore::default();
        store.enter(EXTENT);
        let column = Column::decode(
            &packet.chunk_data,
            &packet.light_data,
            EXTENT,
            BLOCK_STATE_COUNT,
            BIOME_REGISTRY_LEN,
        )
        .expect("decode the column");
        store.insert(packet.pos, column);

        let (x, z) = (
            (SectionPos::SIZE as i32) + 3,
            -2 * SectionPos::SIZE as i32 + 7,
        );
        assert_eq!(
            block(&store, x, 5, z),
            state(42),
            "the state the packet carried"
        );
        assert_eq!(block(&store, x + 1, 5, z), AIR, "its neighbour");
        assert_eq!(block(&store, x + 64, 5, z), AIR, "a column nobody sent");
        assert_eq!(light(&store, x, 5, z), 0x27, "sky 7 low, block 2 high");
        assert_eq!(
            light(&store, x, 5, z + 1),
            0x00,
            "an unlit cell of a lit section"
        );
        assert_eq!(light(&store, x, 5 + 32, z), OPEN_SKY, "above the dimension");
        assert!(
            store.stored_section(SectionPos::new(1, -1, -2)).is_none(),
            "a section of nothing but air is not resident"
        );
        assert!(store.stored_section(SectionPos::new(1, 0, -2)).is_some());
        assert_eq!(biome(&store, 1, 0, -2, (0, 0, 0)), 3);

        store.remove(packet.pos);
        assert!(store.is_empty(), "the forget packet takes the column back");
    }

    fn stone_with(biomes: PalettedContainer<u8, { Biomes::SIZE }>) -> ChunkSection {
        ChunkSection {
            non_empty_block_count: 1,
            fluid_count: 0,
            blocks: PalettedContainer::Homogeneous(VoxelId(1)),
            biomes,
        }
    }

    fn decoded(sections: &[ChunkSection], biomes: usize) -> Result<Column, ColumnDecodeError> {
        let blob = sections.iter().flat_map(written).collect::<Vec<u8>>();
        Column::decode(
            &ChunkData {
                data: &blob,
                ..Default::default()
            },
            &LightData::default(),
            EXTENT,
            BLOCK_STATE_COUNT,
            biomes,
        )
    }

    fn biomes_with_one_cell(base: u8, cell: (usize, usize, usize), value: u8) -> ChunkSection {
        let mut cells = vec![base; Biomes::ENTRY_COUNT];
        cells[Biomes::index(cell.0, cell.1, cell.2)] = value;
        stone_with(PalettedContainer::from_cells(&cells).unwrap())
    }

    #[test]
    fn a_decoded_column_holds_the_session_ids_of_the_biome_numbers_it_carries() {
        let biomes = BIOME_REGISTRY_LEN;

        let column = decoded(
            &[
                stone_with(PalettedContainer::Homogeneous(3)),
                biomes_with_one_cell(3, (3, 2, 1), 0),
            ],
            biomes,
        )
        .expect("decode the column");
        let pos = ColumnPos::new(1, -2);
        let mut store = ColumnStore::default();
        store.enter(EXTENT);
        store.insert(pos, column);

        assert_eq!(biome(&store, 1, -1, -2, (0, 0, 0)), 3);
        assert_eq!(biome(&store, 1, 0, -2, (0, 0, 0)), 3);
        assert_eq!(biome(&store, 1, 0, -2, (3, 2, 1)), 0);
    }

    #[test]
    fn a_column_naming_a_biome_the_session_registries_lack_is_refused() {
        let biomes = 8;

        let held = stone_with(PalettedContainer::Homogeneous(7));
        decoded(&[held.clone(), held.clone()], biomes).expect("every biome is held");

        let lacking = stone_with(PalettedContainer::Homogeneous(12));
        let Err(error) = decoded(&[held.clone(), lacking], biomes) else {
            panic!("a biome the session registries lack was accepted");
        };
        assert!(
            matches!(error, ColumnDecodeError::UnknownBiome(12)),
            "{error:?}"
        );

        let lacking_in_one_cell = biomes_with_one_cell(7, (0, 3, 2), 12);
        assert!(
            matches!(
                decoded(&[held, lacking_in_one_cell], biomes),
                Err(ColumnDecodeError::UnknownBiome(12))
            ),
            "a biome the session registries lack in one cell was accepted"
        );
    }

    #[test]
    fn a_column_is_refused_when_the_session_has_no_biomes() {
        let held = stone_with(PalettedContainer::Homogeneous(0));
        assert!(decoded(&[held.clone(), held], 0).is_err());
    }

    fn lit_store() -> (ColumnStore, ColumnPos) {
        let blob = [air_section(), air_section()]
            .iter()
            .flat_map(written)
            .collect::<Vec<u8>>();
        let rows = (1u64 << 1) | (1u64 << 2);
        let light = LightData {
            sky_light_mask: Cow::Owned(vec![rows]),
            block_light_mask: Cow::Owned(vec![rows]),
            sky_light_arrays: Cow::Owned(vec![
                one_lit_cell(lit_cell(), 6),
                one_lit_cell(lit_cell(), 7),
            ]),
            block_light_arrays: Cow::Owned(vec![
                one_lit_cell(lit_cell(), 1),
                one_lit_cell(lit_cell(), 2),
            ]),
            ..Default::default()
        };
        let column = Column::decode(
            &ChunkData {
                data: &blob,
                ..Default::default()
            },
            &light,
            EXTENT,
            BLOCK_STATE_COUNT,
            BIOME_REGISTRY_LEN,
        )
        .expect("decode the column");
        let pos = ColumnPos::new(1, -2);
        let mut store = ColumnStore::default();
        store.enter(EXTENT);
        store.insert(pos, column);
        (store, pos)
    }

    fn lit_cell() -> usize {
        LocalPos::new(3, 5, 7).index()
    }

    fn lit_at(sy: i32) -> (i32, i32, i32) {
        (19, sy * SectionPos::SIZE as i32 + 5, -25)
    }

    fn light_update(pos: ColumnPos, light_data: LightData<'_>) -> ColumnLight {
        let bytes = encoded(&ClientboundLightUpdate {
            x: VarInt(pos.x),
            z: VarInt(pos.z),
            light_data,
        });
        let mut reader = bytes.as_slice();
        let packet = ClientboundLightUpdate::decode(&mut reader).expect("decode packet");
        assert!(reader.is_empty(), "{} bytes left unread", reader.len());
        assert_eq!(ColumnPos::new(packet.x.0, packet.z.0), pos);
        unpack_light_data(&packet.light_data, EXTENT.sections + 2).expect("unpack")
    }

    #[test]
    fn an_update_rewrites_the_rows_it_carries_and_leaves_the_rest() {
        let (mut store, pos) = lit_store();
        let row = 1u64 << 2;
        let update = light_update(
            pos,
            LightData {
                sky_light_mask: Cow::Owned(vec![row]),
                block_light_mask: Cow::Owned(vec![row]),
                sky_light_arrays: Cow::Owned(vec![one_lit_cell(lit_cell(), 3)]),
                block_light_arrays: Cow::Owned(vec![one_lit_cell(lit_cell(), 5)]),
                ..Default::default()
            },
        );
        store.relight(pos, &update);

        let (x, y, z) = lit_at(0);
        assert_eq!(
            light(&store, x, y, z),
            0x53,
            "sky 7 fell to 3, which an or-merge could not do"
        );
        let (x, y, z) = lit_at(-1);
        assert_eq!(light(&store, x, y, z), 0x16, "the row the update left out");
    }

    #[test]
    fn an_empty_row_darkens_that_layer_only() {
        let (mut store, pos) = lit_store();
        let update = light_update(
            pos,
            LightData {
                empty_sky_light_mask: Cow::Owned(vec![1u64 << 2]),
                ..Default::default()
            },
        );
        store.relight(pos, &update);

        let (x, y, z) = lit_at(0);
        assert_eq!(light(&store, x, y, z), 0x20, "sky dark, block untouched");
        let (x, y, z) = lit_at(-1);
        assert_eq!(light(&store, x, y, z), 0x16);
    }

    fn relit_rows(changes: &[ColumnChange]) -> Vec<(ColumnPos, Vec<i32>)> {
        changes
            .iter()
            .filter_map(|change| match change {
                ColumnChange::Relit(pos, rows) => Some((*pos, rows.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_update_reports_the_rows_it_rewrote_so_the_renderer_can_follow() {
        let (mut store, pos) = lit_store();
        drained(&mut store);

        let update = light_update(
            pos,
            LightData {
                block_light_mask: Cow::Owned(vec![1u64 << 2]),
                block_light_arrays: Cow::Owned(vec![one_lit_cell(lit_cell(), 5)]),
                empty_sky_light_mask: Cow::Owned(vec![1u64 << 3]),
                ..Default::default()
            },
        );
        store.relight(pos, &update);

        assert_eq!(
            relit_rows(&drained(&mut store)),
            vec![(pos, vec![0])],
            "row 2 is section 0; darkening the already dark top padding row changes nothing"
        );

        let update = light_update(pos, LightData::default());
        store.relight(pos, &update);
        assert!(
            relit_rows(&drained(&mut store)).is_empty(),
            "an update that rewrites nothing is not a change"
        );
    }

    #[test]
    fn an_update_for_a_column_nobody_holds_is_dropped() {
        let (mut store, pos) = lit_store();
        let update = light_update(
            ColumnPos::new(9, 9),
            LightData {
                empty_sky_light_mask: Cow::Owned(vec![1u64 << 2]),
                ..Default::default()
            },
        );
        store.relight(ColumnPos::new(9, 9), &update);

        let (x, y, z) = lit_at(0);
        assert_eq!(
            light(&store, x, y, z),
            0x27,
            "the resident column is untouched"
        );
        assert!(store.holds(pos));
    }

    fn sign_compound(color: &str) -> mcrs_minecraft_nbt::compound::NbtCompound {
        let mut front = mcrs_minecraft_nbt::compound::NbtCompound::new();
        front.put_list(
            "messages",
            vec![mcrs_minecraft_nbt::tag::NbtTag::String(String::new()); 4],
        );
        front.put_string("color", color.to_owned());
        let mut compound = mcrs_minecraft_nbt::compound::NbtCompound::new();
        compound.put(
            "front_text",
            mcrs_minecraft_nbt::tag::NbtTag::Compound(front),
        );
        compound
    }

    #[test]
    fn a_sign_entity_comes_with_its_column_and_follows_its_updates() {
        let mut store = ColumnStore::default();
        store.enter(EXTENT);
        let at = BlockPos::new(17, 3, -2);
        let entries = [
            ChunkDataBlockEntity {
                packed_xz: 0x1e,
                y: 3,
                kind: BlockEntityType::Sign,
                data: Cow::Owned(sign_compound("red")),
            },
            ChunkDataBlockEntity {
                packed_xz: 0,
                y: 0,
                kind: BlockEntityType::Chest,
                data: Cow::Owned(Default::default()),
            },
        ];
        let column = Column::unlit(EXTENT.min_section_y, vec![None, None])
            .with_chunk_signs(ColumnPos::from(at), &entries);
        let signs: Vec<&SignEntity> = column.signs().collect();
        assert_eq!(signs.len(), 1);
        assert_eq!(signs[0].pos, at);
        assert_eq!(signs[0].texts.front_text.color, "red");
        store.insert(ColumnPos::from(at), column);
        assert!(store.has_sign(at));

        let texts = SignUpdate::from_compound(&sign_compound("blue")).unwrap();
        assert!(store.set_sign(at, texts.clone()));
        assert!(!store.set_sign(BlockPos::new(500, 3, 0), texts.clone()));
        assert!(!store.set_sign(BlockPos::new(17, 200, -2), texts));
        let column = store.get(ColumnPos::from(at)).unwrap();
        let sign = column.signs().next().unwrap();
        assert_eq!(sign.texts.front_text.color, "blue");

        assert!(store.remove_sign(at));
        assert!(!store.remove_sign(at));
        assert!(!store.has_sign(at));
    }

    #[test]
    fn a_new_dimension_of_the_same_height_departs_every_column() {
        let dimension = |name: &str| Dimension {
            name: name.to_owned(),
            extent: EXTENT,
            sky_light: true,
        };
        let column = || Column::unlit(EXTENT.min_section_y, vec![None; EXTENT.sections]);
        let (a, b) = (ColumnPos::new(0, 0), ColumnPos::new(1, 0));
        let mut store = ColumnStore::default();
        store.enter(dimension("minecraft:overworld"));
        store.insert(a, column());
        store.insert(b, column());
        drained(&mut store);

        store.enter(dimension("minecraft:the_nether"));
        let mut changes: Vec<_> = drained(&mut store).iter().map(observed).collect();
        changes.sort_by_key(|(_, pos, _)| *pos);
        assert_eq!(
            changes,
            vec![("departed", a, Vec::new()), ("departed", b, Vec::new())]
        );
        assert!(store.is_empty());

        store.insert(a, column());
        drained(&mut store);
        store.enter(dimension("minecraft:the_nether"));
        assert!(
            drained(&mut store).is_empty(),
            "a respawn into the same dimension keeps its columns"
        );
        assert!(store.holds(a));
    }
}
