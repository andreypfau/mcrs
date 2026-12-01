use std::collections::VecDeque;
use std::time::Duration;

use bevy::ecs::prelude::{On, Res, ResMut, Resource};
use bevy::log::{error, warn};
use bevy::math::IVec3;
use bevy::tasks::{AsyncComputeTaskPool, Task};
use mcrs_minecraft_biome_file::BiomeFile;
use mcrs_minecraft_block::block_entity_type_keys::BlockEntityType;
use mcrs_minecraft_block::definition::Blocks;
use mcrs_minecraft_block_entity::SignUpdate;
use mcrs_minecraft_dimension_environment::dimension_type::DimensionTypeFile;
use mcrs_minecraft_network::Instant;
use mcrs_minecraft_network::event::Received;
use mcrs_minecraft_protocol::Decode;
use mcrs_minecraft_protocol_game::ColumnPos;
use mcrs_minecraft_protocol_game::clientbound::{
    ClientboundBlockChangedAck, ClientboundBlockEntityData, ClientboundBlockUpdate,
    ClientboundChunkBatchFinished, ClientboundChunkBatchStart, ClientboundForgetLevelChunk,
    ClientboundLevelChunkWithLight, ClientboundLightUpdate, ClientboundLogin, ClientboundRespawn,
    ClientboundSectionBlocksUpdate,
};
use mcrs_minecraft_protocol_game::light_codec::{ColumnLight, unpack_light_data};
use mcrs_minecraft_protocol_game::player::PlayerSpawnInfo;
use mcrs_minecraft_registries::{CurrentRegistries, Registries};
use mcrs_minecraft_resource::Id;
use mcrs_voxel::{BlockPos, BlockStateId, SectionPos};

use crate::column::Column;
use crate::dimension::Dimension;
use crate::extent::Extent;
use crate::joined_game::CurrentDimension;
use crate::refused_chunk::RefusedChunk;
use crate::section::AIR;

#[derive(Resource)]
pub struct Arrivals {
    queue: VecDeque<Arrival>,
    extent: Option<Extent>,
    batch_started_at: Option<Instant>,
    nanos_per_column: f64,
    old_samples_weight: u32,
}

impl Default for Arrivals {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            extent: None,
            batch_started_at: None,
            nanos_per_column: START_NANOS_PER_COLUMN,
            old_samples_weight: 1,
        }
    }
}

pub(crate) enum Arrival {
    Enter(Dimension),
    Column(Task<Result<Option<(ColumnPos, Column)>, RefusedChunk>>),
    Light(ColumnPos, ColumnLight),
    Blocks(Vec<BlockChange>),
    Sign(BlockPos, SignUpdate),
    Acknowledge(i32),
    Forget(ColumnPos),
    BatchEnd {
        size: u32,
        elapsed: Option<Duration>,
    },
}

pub(crate) struct BlockChange {
    pub(crate) pos: BlockPos,
    pub(crate) state: BlockStateId,
}

const START_NANOS_PER_COLUMN: f64 = 2_000_000.0;
const MAX_OLD_SAMPLES_WEIGHT: u32 = 49;
const CLAMP_COEFFICIENT: f64 = 3.0;

const NANOS_PER_TICK_ON_COLUMNS: f64 = 35_000_000.0;

impl Arrivals {
    pub fn pending(&self) -> usize {
        self.queue.len()
    }

    pub(crate) fn clear(&mut self) {
        self.queue.clear();
        self.extent = None;
        self.batch_started_at = None;
    }

    pub(crate) fn holds_nothing(&self) -> bool {
        self.queue.is_empty() && self.extent.is_none() && self.batch_started_at.is_none()
    }

    fn enter(&mut self, registries: &Registries, spawn: &PlayerSpawnInfo) {
        let current = CurrentDimension::of(spawn);
        match dimension_of(registries, &current) {
            Some(dimension) => {
                self.extent = Some(dimension.extent);
                self.queue.push_back(Arrival::Enter(dimension));
            }
            None => error!(
                "dimension type {} has no extent: columns have nowhere to sit",
                spawn.dimension_type_id.number()
            ),
        }
    }

    pub(crate) fn push(&mut self, arrival: Arrival) {
        self.queue.push_back(arrival);
    }

    pub(crate) fn pop(&mut self) -> Option<Arrival> {
        self.queue.pop_front()
    }

    pub(crate) fn put_back(&mut self, arrival: Arrival) {
        self.queue.push_front(arrival);
    }

    pub(crate) fn drop_pending(&mut self) {
        self.queue.clear();
    }

    #[cfg(test)]
    pub(crate) fn columns_decoding(&self) -> bool {
        self.queue
            .iter()
            .any(|arrival| matches!(arrival, Arrival::Column(task) if !task.is_finished()))
    }

    pub(crate) fn rate_after_batch(&mut self, batch_size: u32, elapsed: Option<Duration>) -> f32 {
        if let (Some(elapsed), true) = (elapsed, batch_size > 0) {
            let measured = elapsed.as_nanos() as f64 / batch_size as f64;
            let clamped = measured.clamp(
                self.nanos_per_column / CLAMP_COEFFICIENT,
                self.nanos_per_column * CLAMP_COEFFICIENT,
            );
            let weight = self.old_samples_weight as f64;
            self.nanos_per_column = (self.nanos_per_column * weight + clamped) / (weight + 1.0);
            self.old_samples_weight = (self.old_samples_weight + 1).min(MAX_OLD_SAMPLES_WEIGHT);
        }
        (NANOS_PER_TICK_ON_COLUMNS / self.nanos_per_column) as f32
    }
}

fn dimension_of(registries: &Registries, current: &CurrentDimension) -> Option<Dimension> {
    let dimension_types = registries.registry::<DimensionTypeFile>()?;
    let dimension_type = dimension_types.get(Id::checked(
        current.dimension_type.number(),
        dimension_types.len(),
    )?)?;
    Some(Dimension {
        name: current.key.to_string(),
        extent: Extent {
            min_section_y: dimension_type.min_y >> SectionPos::BITS,
            sections: usize::try_from(dimension_type.height).ok()? / SectionPos::SIZE,
        },
        sky_light: dimension_type.has_skylight,
    })
}

pub(crate) fn on_login(
    event: On<Received<ClientboundLogin>>,
    registries: Option<Res<CurrentRegistries>>,
    mut arrivals: ResMut<Arrivals>,
) {
    if let (Some(login), Some(registries)) = (event.packet(), registries.as_deref()) {
        arrivals.enter(registries, &login.player_spawn_info);
    }
}

pub(crate) fn on_respawn(
    event: On<Received<ClientboundRespawn>>,
    registries: Option<Res<CurrentRegistries>>,
    mut arrivals: ResMut<Arrivals>,
) {
    if let (Some(respawn), Some(registries)) = (event.packet(), registries.as_deref()) {
        arrivals.enter(registries, &respawn.player_spawn_info);
    }
}

pub(crate) fn on_level_chunk(
    event: On<Received<ClientboundLevelChunkWithLight<'static>>>,
    blocks: Res<Blocks>,
    registries: Option<Res<CurrentRegistries>>,
    mut arrivals: ResMut<Arrivals>,
) {
    let extent = arrivals.extent;
    let biome_count = registries
        .as_deref()
        .and_then(|registries| registries.registry::<BiomeFile>())
        .map(|biomes| biomes.len());
    let data = event.data().clone();
    let block_state_count = blocks.state_count();
    let task = AsyncComputeTaskPool::get().spawn(async move {
        let mut bytes = &data[..];
        let packet =
            ClientboundLevelChunkWithLight::decode(&mut bytes).map_err(RefusedChunk::Packet)?;
        if !bytes.is_empty() {
            return Err(RefusedChunk::TrailingBytes(bytes.len()));
        }
        let Some(extent) = extent else {
            return Ok(None);
        };
        let Some(biome_count) = biome_count else {
            error!("a column arrived before the server's biome registry was built");
            return Ok(None);
        };
        let column = Column::decode(
            &packet.chunk_data,
            &packet.light_data,
            extent,
            block_state_count,
            biome_count,
        )
        .map_err(|error| RefusedChunk::Column {
            pos: packet.pos,
            error,
        })?;
        let column = column.with_chunk_signs(packet.pos, &packet.chunk_data.block_entities);
        Ok(Some((packet.pos, column)))
    });
    arrivals.push(Arrival::Column(task));
}

pub(crate) fn on_light_update(
    event: On<Received<ClientboundLightUpdate<'static>>>,
    mut arrivals: ResMut<Arrivals>,
) {
    let (Some(update), Some(extent)) = (event.packet(), arrivals.extent) else {
        return;
    };
    let pos = ColumnPos::new(update.x.0, update.z.0);
    match unpack_light_data(&update.light_data, extent.sections + 2) {
        Ok(light) => arrivals.push(Arrival::Light(pos, light)),
        Err(error) => error!("light update for column {pos:?}: {error:#}"),
    }
}

pub(crate) fn on_block_update(
    event: On<Received<ClientboundBlockUpdate>>,
    blocks: Res<Blocks>,
    mut arrivals: ResMut<Arrivals>,
) {
    if let Some(update) = event.packet() {
        let change = BlockChange {
            pos: update.block_pos,
            state: sent_state(update.block_state_id.0, &blocks),
        };
        arrivals.push(Arrival::Blocks(vec![change]));
    }
}

pub(crate) fn on_block_entity_data(
    event: On<Received<ClientboundBlockEntityData>>,
    mut arrivals: ResMut<Arrivals>,
) {
    let Some(update) = event.packet() else {
        return;
    };
    let Some((kind, data)) = &update.data else {
        warn!(
            "block entity update at {:?} that this client cannot read",
            update.pos
        );
        return;
    };
    if !matches!(kind, BlockEntityType::Sign | BlockEntityType::HangingSign) {
        return;
    }
    match SignUpdate::from_compound(data) {
        Ok(texts) => arrivals.push(Arrival::Sign(update.pos, texts)),
        Err(error) => error!("sign update at {:?}: {error}", update.pos),
    }
}

pub(crate) fn on_section_blocks_update(
    event: On<Received<ClientboundSectionBlocksUpdate<'static>>>,
    blocks: Res<Blocks>,
    mut arrivals: ResMut<Arrivals>,
) {
    let Some(update) = event.packet() else {
        return;
    };
    let origin = update.chunk_pos.0 * SectionPos::SIZE as i32;
    let changes = update
        .blocks
        .iter()
        .map(|entry| BlockChange {
            pos: BlockPos::from(
                origin
                    + IVec3::new(
                        i32::from(entry.off_x()),
                        i32::from(entry.off_y()),
                        i32::from(entry.off_z()),
                    ),
            ),
            state: sent_state(entry.block_state(), &blocks),
        })
        .collect();
    arrivals.push(Arrival::Blocks(changes));
}

pub(crate) fn on_block_changed_ack(
    event: On<Received<ClientboundBlockChangedAck>>,
    mut arrivals: ResMut<Arrivals>,
) {
    if let Some(ack) = event.packet() {
        arrivals.push(Arrival::Acknowledge(ack.sequence.0));
    }
}

fn sent_state(number: u16, blocks: &Blocks) -> BlockStateId {
    BlockStateId::checked(number, blocks.state_count()).unwrap_or(AIR)
}

pub(crate) fn on_forget(
    event: On<Received<ClientboundForgetLevelChunk>>,
    mut arrivals: ResMut<Arrivals>,
) {
    if let Some(forget) = event.packet() {
        arrivals.push(Arrival::Forget(ColumnPos::new(forget.x, forget.z)));
    }
}

pub(crate) fn on_batch_start(
    _: On<Received<ClientboundChunkBatchStart>>,
    mut arrivals: ResMut<Arrivals>,
) {
    use bevy::ecs::change_detection::DetectChangesMut;

    arrivals.bypass_change_detection().batch_started_at = Some(Instant::now());
}

pub(crate) fn on_batch_finished(
    event: On<Received<ClientboundChunkBatchFinished>>,
    mut arrivals: ResMut<Arrivals>,
) {
    if let Some(finished) = event.packet() {
        let elapsed = arrivals
            .batch_started_at
            .take()
            .map(|started| started.elapsed());
        arrivals.push(Arrival::BatchEnd {
            size: finished.batch_size.0.max(0) as u32,
            elapsed,
        });
    }
}

#[cfg(test)]
mod tests {
    use mcrs_minecraft_resource::{ResourceKeyBuf, ResourceLocationBuf};

    use super::*;
    use crate::column_fixtures::{EXTENT, drained, observed};
    use crate::column_store::ColumnStore;
    use crate::columns::Columns;

    #[test]
    fn clearing_departs_every_column_and_drops_what_was_on_its_way() {
        let column = || Column::unlit(EXTENT.min_section_y, vec![None; EXTENT.sections]);
        let (a, b) = (ColumnPos::new(0, 0), ColumnPos::new(1, 0));
        let mut store = ColumnStore::default();
        store.enter(EXTENT);
        store.insert(a, column());
        store.insert(b, column());
        drained(&mut store);

        store.clear();
        let mut departed: Vec<_> = drained(&mut store).iter().map(observed).collect();
        departed.sort_by_key(|(_, pos, _)| *pos);
        assert_eq!(
            departed,
            vec![("departed", a, Vec::new()), ("departed", b, Vec::new())]
        );
        assert!(store.is_empty());
        assert!(store.extent().is_none());
        assert!(store.holds_nothing());

        let mut arrivals = Arrivals {
            extent: Some(EXTENT),
            batch_started_at: Some(Instant::now()),
            ..Arrivals::default()
        };
        arrivals.push(Arrival::Forget(a));
        assert!(!arrivals.holds_nothing());
        arrivals.clear();
        assert_eq!(arrivals.pending(), 0);
        assert!(arrivals.extent.is_none());
        assert!(arrivals.holds_nothing());
    }

    #[test]
    fn the_vertical_extent_comes_from_the_dimension_type_the_login_named() {
        use mcrs_minecraft_dimension::Dimension;
        use mcrs_minecraft_dimension::dimension_keys::{OVERWORLD, THE_NETHER};
        use mcrs_minecraft_game_mode::GameMode;

        let registries = mcrs_minecraft_game_registries::registry_load::test_registries();
        let types = registries.registry::<DimensionTypeFile>().unwrap();
        let named = |key: &str, dimension: ResourceKeyBuf<Dimension>| {
            let id = types
                .by_name(&ResourceLocationBuf::read(key).unwrap())
                .unwrap();
            CurrentDimension::of(&PlayerSpawnInfo::new(
                Id::checked(id.number(), types.len()).unwrap(),
                dimension,
                GameMode::Survival,
            ))
        };

        let overworld = named("minecraft:overworld", OVERWORLD.into());
        let reach = |current| {
            dimension_of(registries, current)
                .map(|dimension| (dimension.extent, dimension.sky_light))
        };
        assert_eq!(
            reach(&overworld),
            Some((
                Extent {
                    min_section_y: -4,
                    sections: 24,
                },
                true
            ))
        );
        let nether = named("minecraft:the_nether", THE_NETHER.into());
        assert_eq!(
            reach(&nether),
            Some((
                Extent {
                    min_section_y: 0,
                    sections: 16,
                },
                false
            ))
        );
        let past = CurrentDimension::of(&PlayerSpawnInfo::new(
            Id::checked(types.len() as u16, types.len() + 1).unwrap(),
            OVERWORLD.into(),
            GameMode::Survival,
        ));
        assert_eq!(reach(&past), None, "no such dimension type");
    }
}
