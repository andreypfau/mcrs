use bevy_ecs::entity::Entity;
use bevy_ecs::message::MessageReader;
use bevy_ecs::prelude::{
    Commands, Component, Has, Local, ParamSet, Query, Res, ResMut, Resource, Single, With,
};
use mcrs_engine_store::{ChunkVersion, StoreOutput, VersionedChunk};
use mcrs_minecraft_engine_world::world::dimension::{Dimension, InDimension};
use mcrs_minecraft_engine_world::world::storage::block_entity::spawn_block_entities;
use mcrs_minecraft_engine_world::world::storage::column::ColumnIndex;
use mcrs_minecraft_engine_world::world::storage::entity_ticking::EntityTicking;
use mcrs_minecraft_engine_world::world::storage::random_ticks::RandomTickIndex;
use mcrs_minecraft_engine_world::world::storage::section::SectionIndex;
use mcrs_minecraft_engine_world::world::storage::section_stage::{
    SectionStage, SectionStageChanged, SectionStages,
};
use mcrs_voxel::{ColumnPos, SectionPos};
use rustc_hash::FxHashMap;

use crate::column_asks::ColumnOrigin;
use crate::column_store::{
    ColumnRead, ColumnStoreLink, ColumnStoreOutput, FetchedAnswer, Produced, ReadFrom,
};
use crate::column_ticks::LandedTicks;
use crate::heightmap::PendingColumnHeightmaps;
use crate::stored_column::{ColumnRecord, ColumnStructures, RawBlockEntities};
use mcrs_minecraft_region_disk::stored_column::{StoredColumn, StoredSection};

#[derive(Component, Clone, Copy, Debug, Default)]
#[component(storage = "SparseSet")]
pub struct TakenFromStore;

#[derive(Resource, Default, Debug)]
pub struct PendingColumnFacts(pub FxHashMap<(Entity, ColumnPos), (ColumnStructures, ColumnRecord)>);

pub(crate) fn column_facts_pending(pending: Res<PendingColumnFacts>) -> bool {
    !pending.0.is_empty()
}

pub(crate) fn attach_column_facts(
    mut pending: ResMut<PendingColumnFacts>,
    indices: Query<&ColumnIndex>,
    mut commands: Commands,
) {
    for ((dim, column), (structures, extras)) in pending.0.drain() {
        let Some(slot) = indices.get(dim).ok().and_then(|index| index.get(&column)) else {
            continue;
        };
        commands
            .entity(slot.entity)
            .try_insert((structures, extras));
    }
}

pub(crate) fn fetch_loading_columns(
    mut stages: ParamSet<(MessageReader<SectionStageChanged>, SectionStages)>,
    mut loading: Local<Vec<SectionStageChanged>>,
    mut store: ResMut<ColumnStoreLink>,
) {
    for change in stages.p0().read() {
        match change.to {
            SectionStage::Unloading => {
                store.release_refused(ColumnPos::from(change.pos), change.section);
            }
            SectionStage::Loading if change.from != Some(SectionStage::Fetching) => {
                loading.push(*change);
            }
            _ => {}
        }
    }
    let mut stages = stages.p1();
    for change in loading.drain(..) {
        let column = ColumnPos::from(change.pos);
        if (store.origin(column) == ColumnOrigin::Generation && !store.generates())
            || stages.get(change.section) != Some(SectionStage::Loading)
            || store.refuses(column, change.section)
        {
            continue;
        }
        stages.set(change.section, SectionStage::Fetching);
        store.take(column, change.section);
    }
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates only for a column that the store returns in this tick, and the landed sections move into the section entities"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(3))]
pub(crate) fn land_stored_columns(
    dim: Single<(Entity, &mut SectionIndex), With<Dimension>>,
    mut random_ticks: Option<ResMut<RandomTickIndex>>,
    mut store: ResMut<ColumnStoreLink>,
    mut stages: SectionStages,
    positions: Query<(&SectionPos, Has<EntityTicking>)>,
    mut pending_heightmaps: ResMut<PendingColumnHeightmaps>,
    mut pending_facts: ResMut<PendingColumnFacts>,
    mut commands: Commands,
    mut answers: Local<Vec<StoreOutput<ColumnPos, StoredColumn>>>,
    mut landed_ticks: Option<ResMut<LandedTicks>>,
) {
    let (dim, section_index) = dim.into_inner();
    let section_index = section_index.into_inner();
    answers.extend(store.outputs());
    for answer in answers.drain(..) {
        if let StoreOutput::Failed { key } = answer {
            refuse_column(&mut store, key, &mut stages);
            continue;
        }
        let (column, version) = match &answer {
            StoreOutput::Found { key, chunk } => (*key, chunk.version),
            StoreOutput::Provisional { key, .. } => {
                store.hold_provisional(*key);
                (*key, ChunkVersion::default())
            }
            StoreOutput::Missing { key }
            | StoreOutput::Unreadable { key }
            | StoreOutput::Failed { key } => (*key, ChunkVersion::default()),
        };
        if store
            .read_of(column)
            .is_none_or(|read| version < read.at_least)
        {
            continue;
        }
        let missing = matches!(
            answer,
            StoreOutput::Missing { .. } | StoreOutput::Unreadable { .. }
        );
        if missing
            && store
                .read_of(column)
                .is_some_and(|read| read.from == ReadFrom::Store)
            && store.read_generated(column)
        {
            continue;
        }
        let Some(read) = store.take_read(column) else {
            continue;
        };
        let generated =
            read.from == ReadFrom::Generation && matches!(answer, StoreOutput::Found { .. });
        let from = match answer {
            StoreOutput::Provisional { .. } => ReadFrom::Generation,
            _ => read.from,
        };
        let found = found_chunk(answer);
        store.check_interest(column);
        let answer = match found {
            Some(chunk) => {
                if generated {
                    store.keep_provisional(column, chunk.chunk.clone());
                }
                let (kept, landed) = match read.produced {
                    Produced::Yes if read.sections.is_empty() => (Some(chunk), None),
                    Produced::Yes => (Some(chunk.clone()), Some(chunk.chunk)),
                    Produced::No => (None, Some(chunk.chunk)),
                };
                if let Some(stored) = landed {
                    let landing = Landing {
                        dim,
                        index: &mut *section_index,
                        random_ticks: random_ticks.as_deref_mut(),
                        facts: &mut pending_facts,
                        column,
                        sections: &read.sections,
                        from,
                    };
                    land_column(
                        landing,
                        stored,
                        &mut stages,
                        &positions,
                        commands.reborrow(),
                        &mut pending_heightmaps,
                        landed_ticks.as_deref_mut(),
                    );
                }
                kept.map(|chunk| match from {
                    ReadFrom::Store => FetchedAnswer::Stored(chunk),
                    ReadFrom::Generation => FetchedAnswer::Generated(chunk.chunk),
                })
            }
            None => {
                drop_sections(&read, &mut stages);
                Some(FetchedAnswer::Unheld)
            }
        };
        if read.produced == Produced::Yes
            && let Some(answer) = answer
        {
            store.push_fetched(column, answer);
        }
    }
}

fn found_chunk(answer: ColumnStoreOutput) -> Option<VersionedChunk<StoredColumn>> {
    match answer {
        StoreOutput::Found { chunk, .. } => Some(chunk),
        StoreOutput::Provisional { chunk, .. } => Some(VersionedChunk {
            version: ChunkVersion::default(),
            chunk,
        }),
        StoreOutput::Missing { .. }
        | StoreOutput::Unreadable { .. }
        | StoreOutput::Failed { .. } => None,
    }
}

fn refuse_column(store: &mut ColumnStoreLink, column: ColumnPos, stages: &mut SectionStages) {
    if store
        .read_of(column)
        .is_none_or(|read| read.from != ReadFrom::Generation)
    {
        return;
    }
    let Some(mut read) = store.take_read(column) else {
        return;
    };
    read.sections.retain(|&section| {
        let held = stages.get(section) == Some(SectionStage::Fetching);
        if held {
            stages.set(section, SectionStage::Loading);
        }
        held
    });
    store.check_interest(column);
    store.refuse(column, read.sections);
    if read.produced == Produced::Yes {
        store.push_fetched(column, FetchedAnswer::Unheld);
    }
}

fn drop_sections(read: &ColumnRead, stages: &mut SectionStages) {
    let next = match read.from {
        ReadFrom::Store => SectionStage::Loading,
        ReadFrom::Generation => SectionStage::Unloading,
    };
    for &section in &read.sections {
        if stages.get(section) == Some(SectionStage::Fetching) {
            stages.set(section, next);
        }
    }
}

struct Landing<'a> {
    dim: Entity,
    index: &'a mut SectionIndex,
    random_ticks: Option<&'a mut RandomTickIndex>,
    facts: &'a mut PendingColumnFacts,
    column: ColumnPos,
    sections: &'a [Entity],
    from: ReadFrom,
}

fn land_column(
    mut landing: Landing<'_>,
    stored: StoredColumn,
    stages: &mut SectionStages,
    positions: &Query<(&SectionPos, Has<EntityTicking>)>,
    mut commands: Commands<'_, '_>,
    pending_heightmaps: &mut PendingColumnHeightmaps,
    landed_ticks: Option<&mut LandedTicks>,
) {
    let StoredColumn {
        min_section_y,
        sections,
        block_entities,
        unknown_block_entities,
        heightmaps,
        structures,
        inhabited_time,
        last_update,
        retrogen,
        post_processing,
        upgrade_data,
        blending_data,
        mut ticks,
        ..
    } = stored;
    let mut contents: Vec<Option<StoredSection>> = sections.into_iter().map(Some).collect();
    let mut landed_rows: Vec<i32> = Vec::new();
    for &section in landing.sections {
        if stages.get(section) != Some(SectionStage::Fetching) {
            continue;
        }
        let Ok((&pos, random_ticked)) = positions.get(section) else {
            continue;
        };
        let y = pos.y;
        let content = y
            .checked_sub(min_section_y)
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| contents.get_mut(index))
            .and_then(Option::take);
        let Some(content) = content else {
            stages.set(section, SectionStage::Loading);
            continue;
        };
        let random_ticks = landing.random_ticks.as_deref_mut();
        if !landing
            .index
            .land(pos, section, content.blocks, random_ticks, random_ticked)
        {
            stages.set(section, SectionStage::Loading);
            continue;
        }
        let mut entity = commands.entity(section);
        entity.try_insert(content.biomes);
        if landing.from == ReadFrom::Store {
            entity.try_insert(TakenFromStore);
        }
        stages.set(section, SectionStage::Loaded);
        landed_rows.push(y);
    }
    let block_entities = block_entities
        .into_iter()
        .filter(|entry| landed_rows.contains(&(entry.position().y >> SectionPos::BITS)))
        .collect();
    let dim = InDimension(landing.dim);
    spawn_block_entities(commands.reborrow(), dim, block_entities);
    let mut raw_by_row: std::collections::BTreeMap<i32, Vec<_>> = std::collections::BTreeMap::new();
    for entry in unknown_block_entities {
        if let Some(y) = entry.get_int("y") {
            raw_by_row
                .entry(y >> SectionPos::BITS)
                .or_default()
                .push(entry);
        }
    }
    for &section in landing.sections {
        let Ok((&pos, _)) = positions.get(section) else {
            continue;
        };
        if let Some(raw) = raw_by_row.remove(&pos.y) {
            commands.entity(section).try_insert(RawBlockEntities(raw));
        }
    }
    if !landed_rows.is_empty() {
        landing.facts.0.insert(
            (landing.dim, landing.column),
            (
                ColumnStructures(structures),
                ColumnRecord {
                    inhabited_time,
                    last_update,
                    retrogen,
                    post_processing,
                    upgrade_data,
                    blending_data,
                },
            ),
        );
    }
    if let Some(landed_ticks) = landed_ticks {
        ticks.retain_rows(&landed_rows);
        landed_ticks.land(landing.column, ticks);
    }
    if !landing.sections.is_empty() {
        pending_heightmaps
            .0
            .insert((landing.dim, landing.column), heightmaps);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use mcrs_minecraft_resource::ResourceLocationBuf;

    use crate::column_generation::{GenerationPin, GenerationWant};
    use bevy_ecs::message::{MessageRegistry, Messages};
    use bevy_ecs::system::RunSystemOnce;
    use bevy_ecs::world::World;
    use mcrs_engine_store::StoreInput;

    use mcrs_minecraft_region_disk::column_ticks::ColumnTicks;

    pub(crate) fn empty_column() -> StoredColumn {
        StoredColumn {
            status: mcrs_minecraft_anvil::ChunkStatus::Full,
            is_light_on: false,
            inhabited_time: 0,
            last_update: 0,
            min_section_y: 0,
            sections: Vec::new(),
            block_entities: Vec::new(),
            unknown_block_entities: Vec::new(),
            heightmaps: mcrs_minecraft_heightmap::ColumnHeightmapSet::new(0, 0),
            retrogen: None,
            structures: Default::default(),
            post_processing: Vec::new(),
            upgrade_data: Default::default(),
            blending_data: None,
            ticks: ColumnTicks::default(),
        }
    }

    #[test]
    fn column_facts_live_once_on_the_column_and_survive_the_snapshot() {
        use crate::column_snapshot::ColumnSnapshots;
        use mcrs_minecraft_anvil::{ChunkStructures, RetroGen};
        use mcrs_minecraft_engine_world::palette::{BiomePalette, ChunkBlocks, SectionStates};
        use mcrs_minecraft_engine_world::world::dimension::DimensionTypeConfig;
        use mcrs_minecraft_engine_world::world::storage::column::reconcile_columns;
        use mcrs_voxel::BlockStateId;

        const ROWS: i32 = 3;
        let column = ColumnPos::new(1, 2);
        let mut world = World::new();
        MessageRegistry::register_message::<SectionStageChanged>(&mut world);
        world.init_resource::<PendingColumnHeightmaps>();
        world.init_resource::<PendingColumnFacts>();
        let mut index = SectionIndex::new();
        let dim = world.spawn_empty().id();
        let sections: Vec<Entity> = (0..ROWS)
            .map(|y| {
                let pos = SectionPos::new(column.x, y, column.z);
                let section = world
                    .spawn((SectionStage::Fetching, pos, InDimension(dim)))
                    .id();
                index.insert(pos, section);
                section
            })
            .collect();
        world.entity_mut(dim).insert((
            Dimension,
            index,
            ColumnIndex::default(),
            DimensionTypeConfig::new(0, 16 * ROWS as u32),
        ));

        let mut stored = empty_column();
        stored.sections = (0..ROWS)
            .map(|_| StoredSection {
                blocks: ChunkBlocks::new(SectionStates::homogeneous(BlockStateId::AIR)),
                biomes: BiomePalette::default(),
                block_light: None,
                sky_light: None,
            })
            .collect();
        stored.inhabited_time = 77;
        stored.retrogen = Some(RetroGen {
            target_status: mcrs_minecraft_anvil::ChunkStatus::Full,
            statuses_to_rerun: Vec::new(),
            has_below_zero_retrogen: false,
            missing_bedrock: Vec::new(),
        });
        stored.structures = ChunkStructures {
            references: [(
                ResourceLocationBuf::read("minecraft:village").unwrap(),
                [ColumnPos::new(0, 0)].into(),
            )]
            .into(),
            ..Default::default()
        };
        let expected_structures = stored.structures.clone();

        let mut store = ColumnStoreLink::new(None);
        for &section in &sections {
            store.take(column, section);
        }
        store.receive(vec![StoreOutput::Found {
            key: column,
            chunk: VersionedChunk {
                version: ChunkVersion::default(),
                chunk: stored,
            },
        }]);
        world.insert_resource(store);
        world.run_system_once(land_stored_columns).unwrap();
        world.run_system_once(reconcile_columns).unwrap();
        world.run_system_once(attach_column_facts).unwrap();

        assert_eq!(world.query::<&ColumnStructures>().iter(&world).count(), 1);
        assert_eq!(world.query::<&ColumnRecord>().iter(&world).count(), 1);
        let entity = world.get::<ColumnIndex>(dim).unwrap()[&column].entity;
        let maps = mcrs_minecraft_heightmap::ColumnHeightmapSet::new(0, 0);
        world
            .entity_mut(entity)
            .insert((maps.surface, maps.solid, maps.motion, maps.no_leaves));
        let snapshot = world
            .run_system_once(move |snapshots: ColumnSnapshots| snapshots.take(entity))
            .unwrap()
            .expect("the column is whole");
        assert_eq!(snapshot.structures, expected_structures);
        assert_eq!(snapshot.inhabited_time, 77);
        assert!(snapshot.retrogen.is_some());
        assert_eq!(snapshot.sections.len(), ROWS as usize);
    }

    #[test]
    fn sections_from_a_generated_or_a_provisional_answer_land_as_generated() {
        let column = ColumnPos::new(1, 2);
        let mut world = World::new();
        MessageRegistry::register_message::<SectionStageChanged>(&mut world);
        world.init_resource::<PendingColumnHeightmaps>();
        world.init_resource::<PendingColumnFacts>();
        let mut index = SectionIndex::new();
        let dim = world.spawn_empty().id();
        let sections: Vec<Entity> = (0..2)
            .map(|y| {
                let pos = SectionPos::new(column.x, y, column.z);
                let section = world
                    .spawn((SectionStage::Fetching, pos, InDimension(dim)))
                    .id();
                index.insert(pos, section);
                section
            })
            .collect();
        world.entity_mut(dim).insert((Dimension, index));
        let mut stored = empty_column();
        stored.sections = (0..2)
            .map(|_| StoredSection {
                blocks: mcrs_minecraft_engine_world::palette::ChunkBlocks::new(
                    mcrs_minecraft_engine_world::palette::SectionStates::homogeneous(
                        mcrs_voxel::BlockStateId::AIR,
                    ),
                ),
                biomes: Default::default(),
                block_light: None,
                sky_light: None,
            })
            .collect();

        let mut store = ColumnStoreLink::new(None);
        store.generate_through_world();
        store.take(column, sections[0]);
        store.receive(vec![StoreOutput::Missing { key: column }]);
        world.insert_resource(store);
        world.run_system_once(land_stored_columns).unwrap();
        world
            .resource_mut::<ColumnStoreLink>()
            .receive(vec![StoreOutput::Found {
                key: column,
                chunk: VersionedChunk {
                    version: ChunkVersion::default(),
                    chunk: stored.clone(),
                },
            }]);
        world.run_system_once(land_stored_columns).unwrap();

        let mut store = world.resource_mut::<ColumnStoreLink>();
        store.take(column, sections[1]);
        store.receive(vec![StoreOutput::Provisional {
            key: column,
            chunk: stored,
        }]);
        world.run_system_once(land_stored_columns).unwrap();

        let mut sent = Vec::new();
        world.resource_mut::<ColumnStoreLink>().take_sent(&mut sent);
        let kept = sent
            .iter()
            .filter(
                |input| matches!(input, StoreInput::PutProvisional { key, .. } if *key == column),
            )
            .count();
        assert_eq!(kept, 1, "only the answer of the world generator is kept");
        for section in sections {
            assert_eq!(
                world.get::<SectionStage>(section),
                Some(&SectionStage::Loaded)
            );
            assert!(!world.entity(section).contains::<TakenFromStore>());
        }
    }

    fn move_section(world: &mut World, section: Entity, to: SectionStage) {
        let from = world.get::<SectionStage>(section).copied();
        let pos = *world.get::<SectionPos>(section).unwrap();
        let dim = world.get::<InDimension>(section).unwrap().0;
        world.entity_mut(section).insert(to);
        let mut messages = world.resource_mut::<Messages<SectionStageChanged>>();
        messages.clear();
        messages.write(SectionStageChanged {
            section,
            pos,
            dim,
            from,
            to,
        });
        world.run_system_once(fetch_loading_columns).unwrap();
    }

    #[test]
    fn a_column_whose_generation_failed_keeps_its_sections_loading_until_the_last_one_leaves() {
        let column = ColumnPos::new(1, 2);
        let mut world = World::new();
        MessageRegistry::register_message::<SectionStageChanged>(&mut world);
        world.init_resource::<PendingColumnHeightmaps>();
        world.init_resource::<PendingColumnFacts>();
        let mut index = SectionIndex::new();
        let dim = world.spawn_empty().id();
        let [first, second] = [0, 1].map(|y| {
            let pos = SectionPos::new(column.x, y, column.z);
            let section = world.spawn((pos, InDimension(dim))).id();
            index.insert(pos, section);
            section
        });
        world.entity_mut(dim).insert((Dimension, index));
        let mut store = ColumnStoreLink::new(None);
        store.generate_through_world();
        world.insert_resource(store);

        move_section(&mut world, first, SectionStage::Loading);
        world
            .resource_mut::<ColumnStoreLink>()
            .receive(vec![StoreOutput::Missing { key: column }]);
        world.run_system_once(land_stored_columns).unwrap();
        let mut asks = Vec::new();
        world
            .resource_mut::<ColumnStoreLink>()
            .take_generation_asks(&mut asks);
        assert_eq!(
            asks,
            [GenerationWant {
                column,
                pin: GenerationPin::Ticket
            }],
            "a column read for its sections goes to the world generator pinned by its ticket"
        );

        world
            .resource_mut::<ColumnStoreLink>()
            .receive(vec![StoreOutput::Failed { key: column }]);
        world.run_system_once(land_stored_columns).unwrap();
        assert_eq!(
            world.get::<SectionStage>(first),
            Some(&SectionStage::Loading),
            "a refused section waits for its ticket to leave"
        );
        move_section(&mut world, second, SectionStage::Loading);
        assert_eq!(
            world.get::<SectionStage>(second),
            Some(&SectionStage::Loading)
        );
        let mut store = world.resource_mut::<ColumnStoreLink>();
        store.take_sent(&mut Vec::new());
        assert!(store.reads.is_empty());
        assert!(store.is_idle());

        move_section(&mut world, first, SectionStage::Unloading);
        move_section(&mut world, first, SectionStage::Loading);
        assert!(
            world.resource::<ColumnStoreLink>().reads.is_empty(),
            "the column stays refused while one of its sections is held"
        );
        move_section(&mut world, first, SectionStage::Unloading);
        move_section(&mut world, second, SectionStage::Unloading);
        move_section(&mut world, second, SectionStage::Loading);
        assert_eq!(
            world.get::<SectionStage>(second),
            Some(&SectionStage::Fetching),
            "a new ticket asks for the column again"
        );
        assert!(
            world
                .resource::<ColumnStoreLink>()
                .reads
                .contains_key(&column)
        );
    }

    #[test]
    fn a_slow_store_keeps_its_reads_in_the_window_and_every_column_lands() {
        use std::collections::VecDeque;

        use crate::column_store::GET_WINDOW;

        let columns: Vec<ColumnPos> = (0..i32::try_from(GET_WINDOW * 3).unwrap())
            .map(|x| ColumnPos::new(x, 0))
            .collect();
        let mut world = World::new();
        MessageRegistry::register_message::<SectionStageChanged>(&mut world);
        world.init_resource::<PendingColumnHeightmaps>();
        world.init_resource::<PendingColumnFacts>();
        let mut index = SectionIndex::new();
        let dim = world.spawn_empty().id();
        let mut store = ColumnStoreLink::new(None);
        let sections: Vec<Entity> = columns
            .iter()
            .map(|column| {
                let pos = SectionPos::new(column.x, 0, column.z);
                let section = world
                    .spawn((SectionStage::Fetching, pos, InDimension(dim)))
                    .id();
                index.insert(pos, section);
                store.take(*column, section);
                section
            })
            .collect();
        world.entity_mut(dim).insert((Dimension, index));
        world.insert_resource(store);
        let mut stored = empty_column();
        stored.sections = vec![StoredSection {
            blocks: mcrs_minecraft_engine_world::palette::ChunkBlocks::new(
                mcrs_minecraft_engine_world::palette::SectionStates::homogeneous(
                    mcrs_voxel::BlockStateId::AIR,
                ),
            ),
            biomes: Default::default(),
            block_light: None,
            sky_light: None,
        }];

        let mut disk: VecDeque<ColumnPos> = VecDeque::new();
        let mut sent = Vec::new();
        for _ in 0..columns.len() {
            world.resource_mut::<ColumnStoreLink>().take_sent(&mut sent);
            disk.extend(sent.drain(..).filter_map(|input| match input {
                StoreInput::Get { key } => Some(key),
                _ => None,
            }));
            assert!(
                disk.len() <= GET_WINDOW,
                "{} reads wait in the store, over the window of {GET_WINDOW}",
                disk.len()
            );
            let answers: Vec<_> = disk
                .drain(..disk.len().min(2))
                .map(|key| StoreOutput::Found {
                    key,
                    chunk: VersionedChunk {
                        version: ChunkVersion::default(),
                        chunk: stored.clone(),
                    },
                })
                .collect();
            if answers.is_empty() {
                break;
            }
            world.resource_mut::<ColumnStoreLink>().receive(answers);
            world.run_system_once(land_stored_columns).unwrap();
        }

        for section in sections {
            assert_eq!(
                world.get::<SectionStage>(section),
                Some(&SectionStage::Loaded)
            );
        }
        assert!(world.resource::<ColumnStoreLink>().reads.is_empty());
    }
}
