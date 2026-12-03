use bevy_ecs::change_detection::DetectChanges;
use bevy_ecs::entity::Entity;
use bevy_ecs::message::{MessageReader, MessageWriter, Messages};
use bevy_ecs::prelude::{Commands, Component, Has, Populated, Query, Ref, Res, ResMut, With};
use bevy_ecs::resource::Resource;
use mcrs_minecraft_engine_world::block_update::BlockPlaced;
use mcrs_minecraft_engine_world::owned_columns::{self, OwnedColumns};
use mcrs_minecraft_engine_world::world::lifecycle::column_loading::ColumnLoading;
use mcrs_minecraft_engine_world::world::light_gate::{ColumnLightSettled, LightGated};
use mcrs_minecraft_engine_world::world::storage::block_entity::{BlockEntity, InSection};
use mcrs_minecraft_engine_world::world::storage::column::{
    ColumnIndex, ColumnSections, SectionLookup,
};
use mcrs_minecraft_engine_world::world::storage::section_stage::SectionStage;

use crate::column_asks::{ColumnHold, Hold};
use crate::column_snapshot::{ColumnSnapshots, section_rows};
use crate::column_store::ColumnStoreLink;
use crate::column_ticks_answer::ColumnTicksAnswer;
use crate::column_ticks_ask::{ColumnTicksAsk, TickHandoff};
use crate::stored_columns_landing::TakenFromStore;
use mcrs_minecraft_engine_shared::GameTime;
use mcrs_minecraft_simulation::GameTick;

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveRequest {
    Dirty,
    All,
}

#[derive(Component, Clone, Copy, Debug, Default)]
#[component(storage = "SparseSet")]
pub struct ColumnLightFinal;

#[derive(Component, Clone, Copy, Debug, Default)]
#[component(storage = "SparseSet")]
pub struct SectionChanged;

pub(crate) fn mark_final_light(
    mut settled: MessageReader<ColumnLightSettled>,
    indices: Query<&ColumnIndex>,
    mut commands: Commands,
) {
    for &ColumnLightSettled(column) in settled.read() {
        for index in &indices {
            if let Some(slot) = index.get(&column) {
                commands.entity(slot.entity).try_insert(ColumnLightFinal);
            }
        }
    }
}

pub(crate) fn mark_changed_sections(
    mut placed: MessageReader<BlockPlaced>,
    changed: Query<(), bevy_ecs::prelude::Without<SectionChanged>>,
    mut commands: Commands,
) {
    for placed in placed.read() {
        if changed.contains(placed.chunk) {
            commands.entity(placed.chunk).try_insert(SectionChanged);
        }
    }
}

pub(crate) fn mark_changed_block_entities(
    changed: Populated<(&InSection, Ref<BlockEntity>), bevy_ecs::prelude::Changed<BlockEntity>>,
    unmarked: Query<(), bevy_ecs::prelude::Without<SectionChanged>>,
    mut commands: Commands,
) {
    for (InSection(section), entity) in &changed {
        if entity.is_added() || !unmarked.contains(*section) {
            continue;
        }
        commands.entity(*section).try_insert(SectionChanged);
    }
}

type SectionMarks = (
    &'static SectionStage,
    Has<TakenFromStore>,
    Has<SectionChanged>,
);

type ColumnMarks = (&'static ColumnSections, Has<ColumnLightFinal>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Unchanged,
    Kept,
    Generated,
}

pub fn columns_cooling(dims: Query<&ColumnLoading>) -> bool {
    dims.iter().any(|loading| !loading.cooling().is_empty())
}

pub(crate) fn ask_cold_column_ticks(
    dims: Query<(&ColumnLoading, &ColumnIndex)>,
    columns: Query<&ColumnSections>,
    owned: Option<Res<OwnedColumns>>,
    mut store: ResMut<ColumnStoreLink>,
    mut asks: MessageWriter<ColumnTicksAsk>,
) {
    for (loading, index) in &dims {
        for &column in loading.cooling() {
            if loading.is_column_loaded(column) {
                continue;
            }
            store.check_interest(column);
            if !owned_columns::owns(owned.as_deref(), column) {
                continue;
            }
            store.report(ColumnHold {
                column,
                hold: Hold::Cold,
            });
            let Some(slot) = index.get(&column) else {
                continue;
            };
            let Some(rows) = columns.get(slot.entity).ok().and_then(section_rows) else {
                continue;
            };
            asks.write(ColumnTicksAsk {
                column,
                entity: slot.entity,
                rows,
                handoff: TickHandoff::Take,
            });
        }
    }
}

pub(crate) fn ask_saved_column_ticks(
    dims: Query<(&ColumnLoading, &ColumnIndex)>,
    columns: Query<&ColumnSections>,
    owned: Option<Res<OwnedColumns>>,
    request: Res<SaveRequest>,
    mut asks: MessageWriter<ColumnTicksAsk>,
) {
    let handoff = match *request {
        SaveRequest::Dirty => TickHandoff::Copy,
        SaveRequest::All => TickHandoff::Take,
    };
    for (loading, index) in &dims {
        for column in loading.loaded_columns() {
            if !owned_columns::owns(owned.as_deref(), column) {
                continue;
            }
            let Some(slot) = index.get(&column) else {
                continue;
            };
            let Some(rows) = columns.get(slot.entity).ok().and_then(section_rows) else {
                continue;
            };
            asks.write(ColumnTicksAsk {
                column,
                entity: slot.entity,
                rows,
                handoff,
            });
        }
    }
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "each snapshot is built only for a column that cools in this tick, and it moves into the column store"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(3))]
pub(crate) fn write_cold_columns(
    columns: Query<ColumnMarks>,
    marks: Query<SectionMarks>,
    snapshots: ColumnSnapshots,
    light_gated: Option<Res<LightGated>>,
    mut store: ResMut<ColumnStoreLink>,
    mut asks: ResMut<Messages<ColumnTicksAsk>>,
    mut answers: ResMut<Messages<ColumnTicksAnswer>>,
    time: Res<GameTime>,
) {
    let now = GameTick(time.0);
    let mut answers = answers.drain().peekable();
    for ask in asks.drain() {
        let taken = answers.next_if(|answer| answer.entity == ask.entity);
        let Ok((column_sections, light_final)) = columns.get(ask.entity) else {
            continue;
        };
        let Some(origin) = origin(column_sections, &marks) else {
            continue;
        };
        let unlit = light_gated.is_some() && !light_final;
        let ticks_changed = taken.as_ref().is_some_and(|taken| taken.changed);
        match origin {
            Origin::Unchanged if !ticks_changed => continue,
            Origin::Generated if unlit && !ticks_changed => continue,
            Origin::Unchanged | Origin::Generated | Origin::Kept => {}
        }
        if let Some(mut stored) = snapshots.take_unlit(ask.entity) {
            stored.last_update = now.0;
            if let Some(taken) = taken {
                stored.ticks = taken.ticks;
            }
            store.put(ask.column, stored);
        }
    }
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "runs only on a save request, and each snapshot moves into the column store"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(4))]
pub(crate) fn save_dirty_loaded_columns(
    columns: Query<ColumnMarks>,
    marks: Query<SectionMarks>,
    snapshots: ColumnSnapshots,
    mut store: ResMut<ColumnStoreLink>,
    mut asks: ResMut<Messages<ColumnTicksAsk>>,
    mut answers: ResMut<Messages<ColumnTicksAnswer>>,
    time: Res<GameTime>,
    mut commands: Commands,
    request: Option<Res<SaveRequest>>,
) {
    if request.as_deref() != Some(&SaveRequest::Dirty) {
        return;
    }
    let now = GameTick(time.0);
    let mut answers = answers.drain().peekable();
    for ask in asks.drain() {
        let copied = answers.next_if(|answer| answer.entity == ask.entity);
        let Ok((column_sections, _)) = columns.get(ask.entity) else {
            continue;
        };
        let dirty = dirty_sections(column_sections, &marks);
        let ticks_changed = copied.as_ref().is_some_and(|copied| copied.changed);
        if dirty.is_empty() && !ticks_changed {
            continue;
        }
        let Some(mut stored) = snapshots.take_unlit(ask.entity) else {
            continue;
        };
        stored.last_update = now.0;
        if let Some(copied) = copied {
            stored.ticks = copied.ticks;
        }
        store.put(ask.column, stored);
        for section in dirty {
            commands.entity(section).remove::<SectionChanged>();
        }
    }
    commands.remove_resource::<SaveRequest>();
}

fn dirty_sections(column: &ColumnSections, marks: &Query<SectionMarks>) -> Vec<Entity> {
    column
        .iter()
        .filter_map(|lookup| match lookup {
            SectionLookup::Loaded(section)
                if marks.get(section).is_ok_and(|(_, _, changed)| changed) =>
            {
                Some(section)
            }
            _ => None,
        })
        .collect()
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "runs only on a save request, and each snapshot moves into the column store"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(3))]
pub(crate) fn save_all_loaded_columns(
    snapshots: ColumnSnapshots,
    mut store: ResMut<ColumnStoreLink>,
    mut asks: ResMut<Messages<ColumnTicksAsk>>,
    mut answers: ResMut<Messages<ColumnTicksAnswer>>,
    time: Res<GameTime>,
    mut commands: Commands,
    request: Option<Res<SaveRequest>>,
    changed_sections: Query<Entity, With<SectionChanged>>,
) {
    if request.as_deref() != Some(&SaveRequest::All) {
        return;
    }
    let now = GameTick(time.0);
    let mut answers = answers.drain().peekable();
    for ask in asks.drain() {
        let taken = answers.next_if(|answer| answer.entity == ask.entity);
        if let Some(mut stored) = snapshots.take_unlit(ask.entity) {
            stored.last_update = now.0;
            if let Some(taken) = taken {
                stored.ticks = taken.ticks;
            }
            store.put(ask.column, stored);
        }
    }
    for section in &changed_sections {
        commands.entity(section).remove::<SectionChanged>();
    }
    commands.remove_resource::<SaveRequest>();
}

fn origin(column: &ColumnSections, marks: &Query<SectionMarks>) -> Option<Origin> {
    let mut any_taken = false;
    let mut all_taken = true;
    let mut any_changed = false;
    for lookup in column.iter() {
        let SectionLookup::Loaded(section) = lookup else {
            return None;
        };
        let (stage, taken, changed) = marks.get(section).ok()?;
        if *stage != SectionStage::Loaded {
            return None;
        }
        any_taken |= taken;
        all_taken &= taken;
        any_changed |= changed;
    }
    Some(if all_taken && !any_changed {
        Origin::Unchanged
    } else if any_taken || any_changed {
        Origin::Kept
    } else {
        Origin::Generated
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_app::App;
    use bevy_ecs::change_detection::DetectChangesMut;
    use mcrs_engine_cell::CellIndex;
    use mcrs_engine_store::StoreInput;
    use mcrs_minecraft_block_entity::{ContainerData, GeneratedBlockEntity};
    use mcrs_minecraft_engine_world::owned_columns::region_partition;
    use mcrs_minecraft_engine_world::world::storage::column::ColumnSlot;
    use mcrs_voxel::{BlockPos, ColumnPos};
    use std::num::NonZeroU32;

    #[derive(Resource, Default)]
    struct Dirty(Vec<Entity>);

    fn collect_dirty(
        columns: Query<&ColumnSections>,
        marks: Query<SectionMarks>,
        mut out: ResMut<Dirty>,
    ) {
        out.0.clear();
        for column in &columns {
            out.0 = dirty_sections(column, &marks);
        }
    }

    #[test]
    fn only_a_changed_section_is_dirty() {
        let mut app = App::new();
        app.init_resource::<Dirty>();
        app.add_systems(bevy_app::Update, collect_dirty);
        let section = app.world_mut().spawn(SectionStage::Loaded).id();
        let mut column = ColumnSections::new(0, 1);
        column.set_loaded(0, section);
        app.world_mut().spawn(column);
        app.update();
        assert!(app.world().resource::<Dirty>().0.is_empty());

        app.world_mut().entity_mut(section).insert(SectionChanged);
        app.update();
        assert_eq!(app.world().resource::<Dirty>().0, [section]);
    }

    #[test]
    fn a_block_entity_that_changed_marks_its_section_but_a_landed_one_does_not() {
        let mut app = App::new();
        app.add_systems(bevy_app::Update, mark_changed_block_entities);
        let section = app.world_mut().spawn_empty().id();
        let entity = app
            .world_mut()
            .spawn((
                InSection(section),
                BlockEntity(GeneratedBlockEntity::Chest(ContainerData::looted(
                    BlockPos::new(0, 0, 0),
                    "minecraft:chests/simple_dungeon".to_string(),
                    0,
                ))),
            ))
            .id();
        app.update();
        assert!(!app.world().entity(section).contains::<SectionChanged>());

        app.world_mut()
            .get_mut::<BlockEntity>(entity)
            .unwrap()
            .map_unchanged(|entity| &mut entity.0)
            .set_if_neq(GeneratedBlockEntity::Chest(ContainerData::looted(
                BlockPos::new(0, 0, 0),
                "minecraft:chests/abandoned_mineshaft".to_string(),
                1,
            )));
        app.update();
        assert!(app.world().entity(section).contains::<SectionChanged>());
    }

    #[test]
    fn a_dirty_save_copies_ticks_and_a_full_save_takes_them() {
        for (request, expected) in [
            (SaveRequest::Dirty, TickHandoff::Copy),
            (SaveRequest::All, TickHandoff::Take),
        ] {
            let mut app = App::new();
            app.add_message::<ColumnTicksAsk>();
            app.insert_resource(request);
            app.add_systems(bevy_app::Update, ask_saved_column_ticks);
            let column = ColumnPos::new(0, 0);
            let entity = app.world_mut().spawn(ColumnSections::new(0, 1)).id();
            let mut loading = ColumnLoading::bounded(0..=0);
            loading.add_ticket(column);
            let mut index = ColumnIndex::default();
            index.insert(
                column,
                ColumnSlot {
                    entity,
                    section_count: 1,
                },
            );
            app.world_mut().spawn((loading, index));
            app.update();

            let handoffs: Vec<TickHandoff> = app
                .world_mut()
                .resource_mut::<Messages<ColumnTicksAsk>>()
                .drain()
                .map(|ask| ask.handoff)
                .collect();
            assert_eq!(handoffs, [expected], "{request:?} asks the wrong handoff");
        }
    }

    #[test]
    fn a_held_column_that_cools_in_a_cell_that_does_not_own_it_is_released() {
        let column = ColumnPos::new(0, 0);
        let partition = region_partition(NonZeroU32::new(2).expect("two cells"));
        let owned = (0..2)
            .map(|index| OwnedColumns::new(partition, CellIndex(index)))
            .find(|owned| !owned.owns(column))
            .expect("one of two cells does not own the column");
        let mut store = ColumnStoreLink::new(Some(owned));
        store.hold_provisional(column);
        store.release_provisional(|_| true);
        let mut app = App::new();
        app.add_message::<ColumnTicksAsk>();
        app.insert_resource(owned);
        app.insert_resource(store);
        app.add_systems(bevy_app::Update, ask_cold_column_ticks);
        let mut loading = ColumnLoading::bounded(0..=0);
        loading.add_ticket(column);
        loading.remove_ticket(column);
        app.world_mut().spawn((loading, ColumnIndex::default()));
        app.update();

        let mut store = app.world_mut().resource_mut::<ColumnStoreLink>();
        store.release_provisional(|_| false);
        let mut sent = Vec::new();
        store.take_sent(&mut sent);
        assert!(
            sent.iter()
                .any(|input| matches!(input, StoreInput::Release { key } if *key == column)),
            "a column that cooled in this cell is released"
        );
    }
}
