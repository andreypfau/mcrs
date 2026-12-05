use bevy_ecs::message::MessageReader;
use bevy_ecs::prelude::{Local, Query, Res, ResMut};
use mcrs_minecraft_engine_world::block_update::BlockPlaced;
use mcrs_minecraft_engine_world::entity::player::chunk_view::{ChunkTrackingView, SentChunkView};
use mcrs_minecraft_engine_world::voxel_update::BlockChange;
use mcrs_minecraft_engine_world::world::dimension::DimensionTypeConfig;
use mcrs_minecraft_engine_world::world::lifecycle::column_loading::ColumnLoading;
use mcrs_minecraft_engine_world::world::light_gate::LightGated;
use mcrs_minecraft_engine_world::world::storage::column::ColumnIndex;
use mcrs_voxel::ColumnPos;

use crate::column_production::{ColumnProduction, Lights};
use crate::column_snapshot::ColumnSnapshots;
use crate::column_store::ColumnStoreLink;
use crate::column_streams::ColumnStreams;
use crate::foreign_views::ForeignViews;

pub(crate) fn production_has_work(
    production: Res<ColumnProduction>,
    store: Res<ColumnStoreLink>,
    sent_views: Query<&SentChunkView>,
    foreign_views: Option<Res<ForeignViews>>,
    placed: MessageReader<BlockPlaced>,
) -> bool {
    let views = sent_views
        .iter()
        .filter_map(|view| view.0)
        .chain(foreign_views.iter().flat_map(|foreign| foreign.views()));
    !production.is_idle()
        || !store.is_idle()
        || !placed.is_empty()
        || !production.views_match(views)
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "the halo changes move out of the production state each run, and the loaded section data moves on to the column store and the light engine"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(4))]
pub(crate) fn advance_production(
    mut production: ResMut<ColumnProduction>,
    mut store: ResMut<ColumnStoreLink>,
    dims: Query<(
        &ColumnLoading,
        &ColumnIndex,
        &DimensionTypeConfig,
        Option<&ColumnStreams>,
    )>,
    snapshots: ColumnSnapshots,
    sent_views: Query<&SentChunkView>,
    foreign_views: Option<Res<ForeignViews>>,
    mut placed: MessageReader<BlockPlaced>,
    light_gated: Option<Res<LightGated>>,
    mut pending: Local<Vec<ColumnPos>>,
    mut views: Local<Vec<ChunkTrackingView>>,
) {
    let lights = match light_gated {
        Some(_) => Lights::Yes,
        None => Lights::No,
    };
    let store = &mut *store;
    let dim = dims.iter().next();
    let dim_row = dim.map(|(loading, index, rows, _)| (loading, index, rows));
    let loading = dim.map(|(loading, ..)| loading);
    views.extend(sent_views.iter().filter_map(|view| view.0));
    views.extend(foreign_views.iter().flat_map(|foreign| foreign.views()));
    production.screen(&mut views, dim.map(|(_, _, rows, _)| rows), store);
    let lit_by_data_layer = |column: ColumnPos| {
        dim.is_some_and(|(loading, _, _, streams)| {
            streams.is_some_and(|streams| streams.holds(column)) && !loading.lights(column)
        })
    };
    let halo_changes = production.take_halo_changes();
    let changes = placed
        .read()
        .map(|placed| BlockChange {
            pos: placed.block_pos,
            state: placed.new_state,
        })
        .chain(halo_changes);
    production.note_block_changes(changes, lit_by_data_layer, store, lights);
    production.take_store_answers(store, lights);
    production.take_snapshots(dim_row, &snapshots, store, lights, &mut pending);
    production.take_light(loading, store);
    production.move_wanted(loading, store, lights, &mut pending);
    let production = &*production;
    store.release_provisional(|column| {
        loading.is_some_and(|loading| loading.is_column_loaded(column))
            || production.is_viewed(column)
    });
    store.release_written(|column| {
        loading.is_some_and(|loading| loading.is_column_loaded(column)) || production.holds(column)
    });
}

#[cfg(test)]
mod tests {
    use bevy_ecs::entity::Entity;
    use bevy_ecs::message::MessageRegistry;
    use bevy_ecs::system::RunSystemOnce;
    use bevy_ecs::world::World;
    use mcrs_engine_store::{ChunkVersion, StoreOutput, VersionedChunk};
    use mcrs_minecraft_engine_world::block_update::BlockPlaced;
    use mcrs_minecraft_engine_world::world::dimension::Dimension;
    use mcrs_minecraft_engine_world::world::storage::section::SectionIndex;
    use mcrs_minecraft_engine_world::world::storage::section_stage::SectionStageChanged;
    use mcrs_voxel::SectionPos;

    use super::*;
    use crate::heightmap::PendingColumnHeightmaps;
    use crate::stored_columns_landing::tests::empty_column;
    use crate::stored_columns_landing::{PendingColumnFacts, land_stored_columns};

    #[test]
    fn a_generating_world_forgets_the_writes_of_columns_that_nothing_uses() {
        let held = ColumnPos::new(0, 0);
        let left: Vec<ColumnPos> = (1..=8).map(|x| ColumnPos::new(x, -x)).collect();
        for generates in [true, false] {
            let mut store = ColumnStoreLink::new(None);
            if generates {
                store.generate_through_world();
            }
            store.take(held, Entity::PLACEHOLDER);
            for &column in left.iter().chain([&held]) {
                store.put(column, empty_column());
            }
            let mut world = World::new();
            MessageRegistry::register_message::<BlockPlaced>(&mut world);
            MessageRegistry::register_message::<SectionStageChanged>(&mut world);
            world.init_resource::<PendingColumnHeightmaps>();
            world.init_resource::<PendingColumnFacts>();
            world.spawn((Dimension, SectionIndex::new()));
            world.insert_resource(ColumnProduction::default());
            world.insert_resource(store);
            world.run_system_once(advance_production).unwrap();

            let store = world.resource::<ColumnStoreLink>();
            assert!(
                store.last_written(held).is_some(),
                "a column with a read keeps its write"
            );
            for &column in &left {
                assert_eq!(
                    store.last_written(column).is_some(),
                    !generates,
                    "only a world that generates can forget a write, generates {generates}"
                );
            }

            let mut store = world.resource_mut::<ColumnStoreLink>();
            let Some(version) = store.last_written(held) else {
                panic!("the held column keeps its write");
            };
            store.receive(vec![StoreOutput::Found {
                key: held,
                chunk: VersionedChunk {
                    version,
                    chunk: empty_column(),
                },
            }]);
            world.run_system_once(land_stored_columns).unwrap();
            world.run_system_once(advance_production).unwrap();
            assert_eq!(
                world
                    .resource::<ColumnStoreLink>()
                    .last_written(held)
                    .is_some(),
                !generates,
                "a write is forgotten once its read lands, generates {generates}"
            );
        }
    }

    #[test]
    fn a_column_that_waits_for_a_failed_neighbour_does_not_fetch_it_again() {
        let waiting = ColumnPos::new(0, 0);
        let failed = ColumnPos::new(1, 0);
        let mut store = ColumnStoreLink::new(None);
        store.generate_through_world();
        let mut production = ColumnProduction::default();
        production.want(waiting, &store);
        let mut world = World::new();
        MessageRegistry::register_message::<BlockPlaced>(&mut world);
        MessageRegistry::register_message::<SectionStageChanged>(&mut world);
        world.init_resource::<PendingColumnHeightmaps>();
        world.init_resource::<PendingColumnFacts>();
        world.insert_resource(LightGated);
        world.spawn((Dimension, SectionIndex::new()));
        world.spawn(SentChunkView(Some(ChunkTrackingView::new(
            SectionPos::new(0, 0, 0),
            4,
            4,
        ))));
        world.insert_resource(production);
        world.insert_resource(store);
        world.run_system_once(advance_production).unwrap();
        let answers = [
            StoreOutput::Missing { key: waiting },
            StoreOutput::Found {
                key: waiting,
                chunk: VersionedChunk {
                    version: ChunkVersion::default(),
                    chunk: empty_column(),
                },
            },
            StoreOutput::Missing { key: failed },
            StoreOutput::Failed { key: failed },
        ];
        for answer in answers {
            world
                .resource_mut::<ColumnStoreLink>()
                .receive(vec![answer]);
            world.run_system_once(land_stored_columns).unwrap();
            world.run_system_once(advance_production).unwrap();
        }

        assert!(
            world
                .resource::<ColumnStoreLink>()
                .read_of(failed)
                .is_none(),
            "a neighbour whose generation failed is not fetched again for the same ask"
        );
        assert!(
            !world.resource::<ColumnProduction>().wants(waiting),
            "the column that waits for the failed neighbour stays unsent until a new ask"
        );
    }

    #[test]
    fn a_written_column_dropped_for_a_failed_neighbour_forgets_its_write() {
        let waiting = ColumnPos::new(0, 0);
        let failed = ColumnPos::new(1, 0);
        let mut store = ColumnStoreLink::new(None);
        store.generate_through_world();
        store.put(waiting, empty_column());
        let mut production = ColumnProduction::default();
        production.want(waiting, &store);
        let mut world = World::new();
        MessageRegistry::register_message::<BlockPlaced>(&mut world);
        MessageRegistry::register_message::<SectionStageChanged>(&mut world);
        world.init_resource::<PendingColumnHeightmaps>();
        world.init_resource::<PendingColumnFacts>();
        world.insert_resource(LightGated);
        world.spawn((Dimension, SectionIndex::new()));
        world.spawn(SentChunkView(Some(ChunkTrackingView::new(
            SectionPos::new(0, 0, 0),
            4,
            4,
        ))));
        world.insert_resource(production);
        world.insert_resource(store);
        world.run_system_once(advance_production).unwrap();
        let Some(version) = world.resource::<ColumnStoreLink>().last_written(waiting) else {
            panic!("a wanted column keeps its write");
        };
        let answers = [
            StoreOutput::Found {
                key: waiting,
                chunk: VersionedChunk {
                    version,
                    chunk: empty_column(),
                },
            },
            StoreOutput::Missing { key: failed },
            StoreOutput::Failed { key: failed },
        ];
        for answer in answers {
            world
                .resource_mut::<ColumnStoreLink>()
                .receive(vec![answer]);
            world.run_system_once(land_stored_columns).unwrap();
            world.run_system_once(advance_production).unwrap();
        }

        assert!(
            !world.resource::<ColumnProduction>().wants(waiting),
            "the column that waits for the failed neighbour is dropped"
        );
        assert!(
            world
                .resource::<ColumnStoreLink>()
                .last_written(waiting)
                .is_none(),
            "a dropped column keeps no write in a world that generates"
        );
    }

    #[test]
    fn a_refused_column_in_the_loaded_area_leaves_no_production_work() {
        let column = ColumnPos::new(0, 0);
        let mut world = World::new();
        MessageRegistry::register_message::<BlockPlaced>(&mut world);
        let mut loading = ColumnLoading::bounded(0..=0);
        loading.add_ticket(column);
        world.spawn((
            loading,
            ColumnIndex::default(),
            DimensionTypeConfig::new(0, 16),
        ));
        let store = ColumnStoreLink::new(None);
        let mut production = ColumnProduction::default();
        production.want(column, &store);
        world.insert_resource(store);
        world.insert_resource(production);
        world.run_system_once(advance_production).unwrap();
        assert!(
            !world.resource::<ColumnProduction>().is_idle(),
            "a loaded column waits for its sections"
        );

        world
            .resource_mut::<ColumnStoreLink>()
            .refuse(column, vec![Entity::PLACEHOLDER]);
        world.run_system_once(advance_production).unwrap();
        assert!(
            world.resource::<ColumnProduction>().is_idle(),
            "a column whose generation failed leaves no production work"
        );
    }
}
