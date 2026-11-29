use bevy::ecs::change_detection::{DetectChangesMut, Mut};
use bevy::ecs::message::MessageWriter;
use bevy::ecs::prelude::{Commands, Entity, Local, Res, ResMut, Single};
use bevy::tasks::futures::check_ready;
use mcrs_minecraft_block::definition::Blocks;
use mcrs_minecraft_light_engine::block_light::block_light_registry;
use mcrs_minecraft_network::client::{ClientConnection, ConnectionEnd, close_connection_later};
use mcrs_minecraft_protocol::WritePacket;
use mcrs_minecraft_protocol_game::ColumnPos;
use mcrs_minecraft_protocol_game::light_codec::ColumnLight;
use mcrs_minecraft_protocol_game::serverbound::ServerboundChunkBatchReceived;
use mcrs_voxel::{BlockPos, BlockStateId};

use crate::arrivals::{Arrival, Arrivals};
use crate::block_prediction::BlockPredictions;
use crate::client_light;
use crate::column_change::ColumnChange;
use crate::column_store::ColumnStore;
use crate::columns::Columns;
use crate::dimension_switch::DimensionSwitch;
use crate::light_check::LightCheck;
use crate::sign::sign_block;

fn drop_replaced_sign(
    store: &mut ColumnStore,
    blocks: Option<&Blocks>,
    at: BlockPos,
    state: BlockStateId,
) {
    if store.has_sign(at) && !blocks.is_some_and(|blocks| sign_block(blocks, state).is_some()) {
        store.remove_sign(at);
    }
}

struct ServerLight {
    pos: ColumnPos,
    update: ColumnLight,
}

struct LightStep<'a> {
    blocks: Option<&'a Blocks>,
    server: Vec<ServerLight>,
    due: &'a mut Vec<ColumnPos>,
    checks: &'a mut Vec<LightCheck>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Settling {
    NamedByServer,
    FrameEnd,
}

impl LightStep<'_> {
    fn settle(&mut self, mut store: Mut<'_, ColumnStore>, when: Settling) {
        if store.has_light_checks() {
            let store = store.as_mut();
            self.checks.clear();
            store.drain_light_checks(self.checks);
            if let Some(blocks) = self.blocks {
                client_light::relight(store, &block_light_registry(blocks), self.checks);
            }
        }
        let can_light = self.blocks.is_some() && store.extent().is_some();
        let named = when == Settling::NamedByServer;
        if can_light && store.has_unlit_arrivals() && !(named && self.server.is_empty()) {
            let store = store.as_mut();
            if named {
                store.take_unlit_among(self.server.iter().map(|server| server.pos), self.due);
            } else {
                store.take_unlit_arrivals(self.due);
            }
            if let (Some(blocks), false) = (self.blocks, self.due.is_empty()) {
                let mode = store.unlit_light();
                client_light::light_arrived(store, &block_light_registry(blocks), self.due, mode);
            }
            self.due.clear();
        }
        for server in self.server.drain(..) {
            store.relight(server.pos, &server.update);
        }
    }
}

#[cfg_attr(mcrs_lint, mcrs::event_condition)]
pub(crate) fn columns_unsettled(arrivals: Res<Arrivals>, store: Res<ColumnStore>) -> bool {
    arrivals.pending() > 0
        || store.has_changes()
        || store.has_light_checks()
        || store.has_unlit_arrivals()
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::blocking_in_system,
        reason = "the chunk batch rate that the client reports to the server is measured in wall-clock time"
    )
)]
pub(crate) fn settle_columns(
    mut arrivals: ResMut<Arrivals>,
    mut store: ResMut<ColumnStore>,
    mut predictions: ResMut<BlockPredictions>,
    blocks: Option<Res<Blocks>>,
    mut changes: MessageWriter<ColumnChange>,
    mut drained: Local<Vec<ColumnChange>>,
    mut due: Local<Vec<ColumnPos>>,
    mut checks: Local<Vec<LightCheck>>,
    connection: Option<Single<(Entity, &mut ClientConnection)>>,
    mut commands: Commands,
) {
    let mut connection = connection.map(Single::into_inner);
    let arrivals = arrivals.bypass_change_detection();
    let mut light = LightStep {
        blocks: blocks.as_deref(),
        server: Vec::new(),
        due: &mut due,
        checks: &mut checks,
    };
    while let Some(arrival) = arrivals.pop() {
        match arrival {
            Arrival::Enter(dimension) => {
                light.settle(store.reborrow(), Settling::NamedByServer);
                if store.enter(dimension) == DimensionSwitch::Switched {
                    predictions.clear();
                }
            }
            Arrival::Forget(pos) => {
                light.settle(store.reborrow(), Settling::NamedByServer);
                store.remove(pos);
            }
            Arrival::Light(pos, update) => light.server.push(ServerLight { pos, update }),
            Arrival::Sign(at, texts) => {
                store.set_sign(at, texts);
            }
            Arrival::Blocks(changes) => {
                for change in changes {
                    if let Some(state) = predictions.server_update(change.pos, change.state) {
                        store.set_block(change.pos, state);
                        drop_replaced_sign(&mut store, blocks.as_deref(), change.pos, state);
                    }
                }
            }
            Arrival::Acknowledge(sequence) => {
                for settled in predictions.acknowledge(sequence) {
                    store.set_block(settled.pos, settled.server_state);
                    drop_replaced_sign(
                        &mut store,
                        blocks.as_deref(),
                        settled.pos,
                        settled.server_state,
                    );
                }
            }
            Arrival::BatchStart => arrivals.start_batch(),
            Arrival::BatchEnd(batch_size) => {
                let desired_chunks_per_tick = arrivals.rate_after_batch(batch_size);
                if let Some((_, connection)) = connection.as_mut() {
                    connection.write_packet(&ServerboundChunkBatchReceived {
                        desired_chunks_per_tick,
                    });
                }
            }
            Arrival::Column(mut task) => match check_ready(&mut task) {
                None => {
                    arrivals.put_back(Arrival::Column(task));
                    break;
                }
                Some(Ok(Some((pos, column)))) => {
                    light.settle(store.reborrow(), Settling::NamedByServer);
                    store.insert(pos, column);
                }
                Some(Ok(None)) => {}
                Some(Err(error)) => {
                    if let Some((entity, _)) = &connection {
                        close_connection_later(
                            commands.reborrow(),
                            *entity,
                            ConnectionEnd::Lost(format!("Internal Exception: {error}")),
                        );
                    }
                    arrivals.drop_pending();
                    break;
                }
            },
        }
    }
    light.settle(store.reborrow(), Settling::FrameEnd);
    store.bypass_change_detection().drain_changes(&mut drained);
    changes.write_batch(drained.drain(..));
}

#[cfg(test)]
mod tests {
    use bevy::app::{App, Update};
    use bevy::ecs::prelude::{IntoScheduleConfigs, Resource};
    use bevy::math::IVec3;
    use bevy::tasks::AsyncComputeTaskPool;
    use mcrs_minecraft_chunk::LightStorage;
    use mcrs_minecraft_protocol_game::chunk::LightChunk;
    use mcrs_minecraft_protocol_game::light_codec::RowLight;
    use mcrs_minecraft_volume::LightVolume;
    use mcrs_voxel::{LocalPos, SectionPos};

    use super::*;
    use crate::arrivals::BlockChange;
    use crate::column::Column;
    use crate::column_fixtures::{EXTENT, block, observed, one_lit_cell, state};
    use crate::dimension::Dimension;
    use crate::extent::Extent;
    use crate::section::{AIR, Section};
    use crate::section_light_change::SectionLightChange;
    use crate::unlit_column_light::UnlitColumnLight;

    #[derive(Resource, Default)]
    struct Seen<const READER: usize>(Vec<(&'static str, ColumnPos, Vec<i32>)>);

    fn read_into<const READER: usize>(
        mut changes: bevy::ecs::message::MessageReader<ColumnChange>,
        mut seen: ResMut<Seen<READER>>,
    ) {
        seen.0.extend(changes.read().map(observed));
    }

    #[test]
    fn cbk_prd_007_predicted_block_takes_state_at_acknowledgement() {
        let mut app = App::new();
        app.init_resource::<ColumnStore>()
            .init_resource::<Arrivals>()
            .init_resource::<BlockPredictions>()
            .add_message::<ColumnChange>()
            .add_systems(Update, settle_columns);
        let (stone, placed) = (state(1), state(2));
        let (broken, beside) = (BlockPos::new(3, 4, 5), BlockPos::new(4, 4, 5));
        let mut store = app.world_mut().resource_mut::<ColumnStore>();
        store.enter(EXTENT);
        store.insert(
            ColumnPos::new(0, 0),
            Column::unlit(EXTENT.min_section_y, vec![None; EXTENT.sections]),
        );
        store.set_block(broken, stone);
        let old = store
            .set_block(broken, AIR)
            .expect("the column holds stone");
        let mut predictions = app.world_mut().resource_mut::<BlockPredictions>();
        let sequence = predictions.next_sequence();
        predictions.record(sequence, broken, old);

        let mut arrivals = app.world_mut().resource_mut::<Arrivals>();
        let changes = [broken, beside].map(|pos| BlockChange { pos, state: placed });
        arrivals.push(Arrival::Blocks(changes.into()));
        app.update();
        let store = app.world().resource::<ColumnStore>();
        assert_eq!(block(store, 3, 4, 5), AIR, "the prediction holds the block");
        assert_eq!(block(store, 4, 4, 5), placed);

        let mut arrivals = app.world_mut().resource_mut::<Arrivals>();
        arrivals.push(Arrival::Acknowledge(sequence));
        app.update();
        let store = app.world().resource::<ColumnStore>();
        assert_eq!(block(store, 3, 4, 5), placed);
    }

    fn corpus_state(name: &str) -> BlockStateId {
        mcrs_minecraft_engine_registries::test_corpus()
            .0
            .default_state(name)
            .expect("the corpus holds the block")
    }

    fn cave_app() -> App {
        let mut app = App::new();
        app.init_resource::<ColumnStore>()
            .init_resource::<Arrivals>()
            .init_resource::<BlockPredictions>()
            .insert_resource(mcrs_minecraft_engine_registries::test_corpus().0.clone())
            .add_message::<ColumnChange>()
            .add_systems(Update, settle_columns);
        let stone = corpus_state("minecraft:stone");
        let mut ground = Section::air();
        ground.blocks.fill(stone);
        ground.states = vec![stone];
        let mut store = app.world_mut().resource_mut::<ColumnStore>();
        store.enter(Extent {
            min_section_y: 0,
            sections: 2,
        });
        store.insert(
            ColumnPos::new(0, 0),
            Column::unlit(0, vec![Some(ground), None]),
        );
        store.set_block(BlockPos::new(5, 14, 5), AIR);
        for sy in [1, 2] {
            store.set_section_light(
                SectionPos::new(0, sy, 0),
                SectionLightChange {
                    sky: Some(&LightStorage::Uniform(15)),
                    block: None,
                },
            );
        }
        store.drain_light_checks(&mut Vec::new());
        app
    }

    fn sky_and_block(app: &App, pos: BlockPos) -> (u8, u8) {
        let light = app
            .world()
            .resource::<ColumnStore>()
            .light(pos)
            .expect("the column is resident");
        (light & 0x0f, light >> 4)
    }

    fn server_sets(app: &mut App, pos: BlockPos, state: BlockStateId) {
        app.world_mut()
            .resource_mut::<Arrivals>()
            .push(Arrival::Blocks(vec![BlockChange { pos, state }]));
    }

    #[test]
    fn cbk_lgt_003_a_broken_roof_lets_the_sky_in_within_the_frame() {
        let mut app = cave_app();
        let cave = BlockPos::new(5, 14, 5);
        app.update();
        assert_eq!(sky_and_block(&app, cave), (0, 0));

        server_sets(&mut app, BlockPos::new(5, 15, 5), AIR);
        app.update();
        assert_eq!(sky_and_block(&app, cave), (15, 0));
    }

    #[test]
    fn cbk_lgt_001_a_placed_light_source_lights_and_its_break_darkens() {
        let mut app = cave_app();
        let source = BlockPos::new(5, 20, 5);
        server_sets(&mut app, source, corpus_state("minecraft:glowstone"));
        app.update();
        assert_eq!(sky_and_block(&app, source + IVec3::Y).1, 14);
        assert_eq!(sky_and_block(&app, BlockPos::new(5, 20, 15)).1, 5);

        server_sets(&mut app, source, AIR);
        app.update();
        assert_eq!(sky_and_block(&app, source + IVec3::Y), (15, 0));
    }

    #[test]
    fn cbk_lgt_009_server_light_of_the_frame_wins_over_the_local_light() {
        let mut app = cave_app();
        server_sets(&mut app, BlockPos::new(5, 15, 5), AIR);
        let rows = 4;
        let mut sky: Vec<RowLight> = (0..rows).map(|_| RowLight::Unchanged).collect();
        sky[1] = RowLight::Empty;
        let block = (0..rows).map(|_| RowLight::Unchanged).collect();
        app.world_mut()
            .resource_mut::<Arrivals>()
            .push(Arrival::Light(
                ColumnPos::new(0, 0),
                ColumnLight { sky, block },
            ));
        app.update();
        assert_eq!(sky_and_block(&app, BlockPos::new(5, 14, 5)), (0, 0));
    }

    fn unlit_app(mode: UnlitColumnLight) -> App {
        let mut app = App::new();
        app.init_resource::<ColumnStore>()
            .init_resource::<Arrivals>()
            .init_resource::<BlockPredictions>()
            .init_resource::<Seen<0>>()
            .insert_resource(mcrs_minecraft_engine_registries::test_corpus().0.clone())
            .add_message::<ColumnChange>()
            .add_systems(
                Update,
                (settle_columns, read_into::<0>.after(settle_columns)),
            );
        let mut store = app.world_mut().resource_mut::<ColumnStore>();
        store.set_unlit_light(mode);
        store.enter(Extent {
            min_section_y: 0,
            sections: 2,
        });
        app
    }

    fn unlit_column(lamp: Option<BlockPos>) -> Column {
        let upper = lamp.map(|at| {
            let glow = corpus_state("minecraft:glowstone");
            let mut section = Section::air();
            section.blocks[LocalPos::from(at).index()] = glow;
            section.states.push(glow);
            section
        });
        Column::unlit(0, vec![None, upper])
    }

    fn arrive(app: &mut App, column: ColumnPos, lamp: Option<BlockPos>) {
        app.world_mut()
            .resource_mut::<ColumnStore>()
            .insert(column, unlit_column(lamp));
    }

    fn layer_light(chunk: LightChunk, block: bool) -> ColumnLight {
        let rows = 4;
        let filled = || (0..rows).map(|_| RowLight::Filled(chunk)).collect();
        let none = || (0..rows).map(|_| RowLight::Unchanged).collect();
        if block {
            ColumnLight {
                sky: none(),
                block: filled(),
            }
        } else {
            ColumnLight {
                sky: filled(),
                block: none(),
            }
        }
    }

    const LAMP: BlockPos = BlockPos::new(5, 20, 5);

    #[test]
    fn cbk_lgt_014_a_column_without_light_is_lit_from_its_blocks() {
        let mut app = unlit_app(UnlitColumnLight::Block);
        arrive(&mut app, ColumnPos::new(0, 0), Some(LAMP));
        app.update();
        assert_eq!(sky_and_block(&app, LAMP + IVec3::Y).1, 14);
        assert_eq!(sky_and_block(&app, BlockPos::new(5, 20, 15)).1, 5);
        assert_eq!(sky_and_block(&app, BlockPos::new(15, 20, 15)).1, 0);
    }

    #[test]
    fn cbk_lgt_015_the_form_for_block_light_leaves_the_sky_alone() {
        let above = BlockPos::new(5, 25, 5);
        let mut app = unlit_app(UnlitColumnLight::Block);
        arrive(&mut app, ColumnPos::new(0, 0), Some(LAMP));
        app.update();
        assert_eq!(sky_and_block(&app, above).0, 0);

        let mut app = unlit_app(UnlitColumnLight::BlockAndSky);
        arrive(&mut app, ColumnPos::new(0, 0), Some(LAMP));
        app.update();
        assert_eq!(sky_and_block(&app, above), (15, 10));
    }

    #[test]
    fn cbk_lgt_013_with_the_option_off_nothing_is_calculated() {
        let mut app = unlit_app(UnlitColumnLight::Off);
        arrive(&mut app, ColumnPos::new(0, 0), Some(LAMP));
        app.update();
        assert_eq!(sky_and_block(&app, LAMP + IVec3::Y), (0, 0));
        assert!(!app.world().resource::<ColumnStore>().has_unlit_arrivals());
    }

    #[test]
    fn cbk_lgt_016_light_crosses_into_a_held_column_and_out_of_it() {
        let edge = BlockPos::new(15, 20, 5);
        let mut app = unlit_app(UnlitColumnLight::Block);
        arrive(&mut app, ColumnPos::new(1, 0), None);
        app.update();
        arrive(&mut app, ColumnPos::new(0, 0), Some(edge));
        app.update();
        assert_eq!(sky_and_block(&app, BlockPos::new(16, 20, 5)).1, 14);
        assert_eq!(sky_and_block(&app, BlockPos::new(17, 20, 5)).1, 13);

        let mut app = unlit_app(UnlitColumnLight::Block);
        arrive(&mut app, ColumnPos::new(0, 0), Some(edge));
        app.update();
        arrive(&mut app, ColumnPos::new(1, 0), None);
        app.update();
        assert_eq!(sky_and_block(&app, BlockPos::new(16, 20, 5)).1, 14);
    }

    #[test]
    fn cbk_lgt_016_a_held_column_whose_light_does_not_move_is_not_relit() {
        let mut app = unlit_app(UnlitColumnLight::Block);
        arrive(
            &mut app,
            ColumnPos::new(0, 0),
            Some(BlockPos::new(15, 20, 5)),
        );
        app.update();
        app.world_mut().resource_mut::<Seen<0>>().0.clear();
        arrive(&mut app, ColumnPos::new(-1, 0), None);
        app.update();
        let seen = &app.world().resource::<Seen<0>>().0;
        assert!(
            !seen
                .iter()
                .any(|(kind, pos, _)| *kind == "relit" && *pos == ColumnPos::new(0, 0)),
            "{seen:?}"
        );
    }

    #[test]
    fn cbk_lgt_017_columns_that_arrive_in_one_frame_are_lit_in_one_step() {
        let mut app = unlit_app(UnlitColumnLight::Block);
        let pool = AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
        for x in 0..4 {
            for z in 0..4 {
                let pos = ColumnPos::new(x, z);
                let lamp = match (x, z) {
                    (1, 1) => Some(BlockPos::new(31, 20, 21)),
                    (2, 1) => Some(BlockPos::new(40, 20, 21)),
                    _ => None,
                };
                let column = unlit_column(lamp);
                let task = pool.spawn(async move { Ok(Some((pos, column))) });
                app.world_mut()
                    .resource_mut::<Arrivals>()
                    .push(Arrival::Column(task));
            }
        }
        while app.world().resource::<Arrivals>().columns_decoding() {
            std::thread::yield_now();
        }
        app.update();
        assert_eq!(app.world().resource::<Arrivals>().pending(), 0);
        assert_each_section_relit_once(&app);
        assert_eq!(sky_and_block(&app, BlockPos::new(32, 20, 21)).1, 14);
        assert_eq!(sky_and_block(&app, BlockPos::new(36, 20, 21)).1, 11);
    }

    fn assert_each_section_relit_once(app: &App) {
        let seen = &app.world().resource::<Seen<0>>().0;
        let mut rows: Vec<(ColumnPos, i32)> = seen
            .iter()
            .filter(|(kind, ..)| *kind == "relit")
            .flat_map(|(_, pos, rows)| rows.iter().map(|&row| (*pos, row)))
            .collect();
        let relit = rows.len();
        rows.sort_by_key(|(pos, row)| (pos.x, pos.z, *row));
        rows.dedup();
        assert_eq!(
            rows.len(),
            relit,
            "a section was lit more than once: {seen:?}"
        );
    }

    #[test]
    fn cbk_lgt_014_a_column_taken_while_the_light_cannot_run_stays_for_later() {
        let mut app = unlit_app(UnlitColumnLight::Block);
        let blocks = app
            .world_mut()
            .remove_resource::<Blocks>()
            .expect("the app holds the blocks");
        arrive(&mut app, ColumnPos::new(0, 0), Some(LAMP));
        app.update();
        assert!(app.world().resource::<ColumnStore>().has_unlit_arrivals());
        assert_eq!(sky_and_block(&app, LAMP + IVec3::Y).1, 0);

        app.insert_resource(blocks);
        app.update();
        assert_eq!(sky_and_block(&app, LAMP + IVec3::Y).1, 14);
        assert!(!app.world().resource::<ColumnStore>().has_unlit_arrivals());
    }

    #[test]
    fn cbk_lgt_017_a_column_named_early_does_not_light_the_ones_still_waiting() {
        let lamp_a = BlockPos::new(15, 20, 5);
        let lamp_b = BlockPos::new(17, 20, 5);
        let mut app = unlit_app(UnlitColumnLight::Block);
        arrive(&mut app, ColumnPos::new(0, 0), Some(lamp_a));
        arrive(&mut app, ColumnPos::new(1, 0), Some(lamp_b));
        let rows = 4;
        let unchanged = || (0..rows).map(|_| RowLight::Unchanged).collect::<Vec<_>>();
        let mut arrivals = app.world_mut().resource_mut::<Arrivals>();
        arrivals.push(Arrival::Light(
            ColumnPos::new(0, 0),
            ColumnLight {
                sky: unchanged(),
                block: unchanged(),
            },
        ));
        arrivals.push(Arrival::Forget(ColumnPos::new(9, 9)));
        app.update();
        assert_each_section_relit_once(&app);
        assert_eq!(sky_and_block(&app, BlockPos::new(16, 20, 5)).1, 14);
        assert_eq!(sky_and_block(&app, BlockPos::new(18, 20, 5)).1, 14);
    }

    #[test]
    fn cbk_lgt_017_a_block_change_in_a_column_that_waits_is_lit_once() {
        let mut app = unlit_app(UnlitColumnLight::Block);
        arrive(&mut app, ColumnPos::new(0, 0), Some(LAMP));
        let glow = corpus_state("minecraft:glowstone");
        server_sets(&mut app, BlockPos::new(10, 20, 10), glow);
        app.update();
        assert_each_section_relit_once(&app);
        assert_eq!(sky_and_block(&app, LAMP + IVec3::Y).1, 14);
        assert_eq!(sky_and_block(&app, BlockPos::new(10, 21, 10)).1, 14);
    }

    #[test]
    fn cbk_lgt_015_a_dimension_without_sky_keeps_the_sky_of_a_held_column() {
        let mut app = unlit_app(UnlitColumnLight::BlockAndSky);
        app.world_mut()
            .resource_mut::<ColumnStore>()
            .enter(Dimension {
                name: String::new(),
                extent: Extent {
                    min_section_y: 0,
                    sections: 2,
                },
                sky_light: false,
            });
        let mut held = unlit_column(None);
        held.relight(&layer_light(LightChunk::new([0xff; 2048]), false));
        app.world_mut()
            .resource_mut::<ColumnStore>()
            .insert(ColumnPos::new(1, 0), held);
        app.update();
        arrive(
            &mut app,
            ColumnPos::new(0, 0),
            Some(BlockPos::new(15, 20, 5)),
        );
        app.update();
        assert_eq!(sky_and_block(&app, BlockPos::new(16, 20, 5)), (15, 14));
        assert_eq!(sky_and_block(&app, BlockPos::new(20, 5, 5)).0, 15);
    }

    #[test]
    fn cbk_lgt_016_a_column_that_replaces_a_held_one_leaves_no_light_of_the_old_one() {
        let edge = BlockPos::new(15, 20, 5);
        let mut app = unlit_app(UnlitColumnLight::Block);
        arrive(&mut app, ColumnPos::new(1, 0), None);
        arrive(&mut app, ColumnPos::new(0, 0), Some(edge));
        app.update();
        assert_eq!(sky_and_block(&app, BlockPos::new(16, 20, 5)).1, 14);

        arrive(&mut app, ColumnPos::new(0, 0), None);
        app.update();
        for pos in [edge, BlockPos::new(14, 20, 5), BlockPos::new(16, 20, 5)] {
            assert_eq!(sky_and_block(&app, pos).1, 0, "{pos:?}");
        }
    }

    #[test]
    fn cbk_lgt_014_a_column_replaced_or_removed_before_the_step_is_not_lit() {
        let sky_cell = BlockPos::new(0, 0, 0);
        let mut app = unlit_app(UnlitColumnLight::BlockAndSky);
        arrive(&mut app, ColumnPos::new(0, 0), Some(LAMP));
        arrive(&mut app, ColumnPos::new(5, 5), Some(LAMP));
        let mut store = app.world_mut().resource_mut::<ColumnStore>();
        let mut provided = unlit_column(Some(LAMP));
        provided.relight(&layer_light(one_lit_cell(0, 15), false));
        store.insert(ColumnPos::new(0, 0), provided);
        store.remove(ColumnPos::new(5, 5));
        app.update();
        assert_eq!(sky_and_block(&app, sky_cell), (15, 0));
        assert_eq!(sky_and_block(&app, LAMP + IVec3::Y), (0, 0));
        assert!(!app.world().resource::<ColumnStore>().has_unlit_arrivals());
    }

    #[test]
    fn cbk_lgt_014_the_form_for_block_light_lights_a_column_that_came_with_sky_light() {
        let above = BlockPos::new(5, 25, 5);
        let mut app = unlit_app(UnlitColumnLight::Block);
        let mut column = unlit_column(Some(LAMP));
        column.relight(&layer_light(LightChunk::new([0xff; 2048]), false));
        app.world_mut()
            .resource_mut::<ColumnStore>()
            .insert(ColumnPos::new(0, 0), column);
        app.update();
        assert_eq!(sky_and_block(&app, above), (15, 10));

        let mut column = unlit_column(Some(LAMP));
        column.relight(&layer_light(one_lit_cell(0, 7), true));
        app.world_mut()
            .resource_mut::<ColumnStore>()
            .insert(ColumnPos::new(0, 0), column);
        app.update();
        assert_eq!(sky_and_block(&app, LAMP + IVec3::Y).1, 0);
    }

    #[test]
    fn cbk_lgt_017_a_batch_over_a_few_frames_lights_each_column_once_and_settles() {
        let mut app = unlit_app(UnlitColumnLight::BlockAndSky);
        let columns: Vec<ColumnPos> = (0..10)
            .flat_map(|x| (0..10).map(move |z| ColumnPos::new(x, z)))
            .collect();
        for frame in columns.chunks(25) {
            for &column in frame {
                let lamp = (column.x + column.z) % 7 == 0;
                let at = BlockPos::new(column.x * 16 + 8, 20, column.z * 16 + 8);
                arrive(&mut app, column, lamp.then_some(at));
            }
            app.update();
        }
        app.world_mut().resource_mut::<Seen<0>>().0.clear();
        for _ in 0..3 {
            app.update();
        }
        let seen = &app.world().resource::<Seen<0>>().0;
        assert!(seen.is_empty(), "the world kept changing: {seen:?}");
        assert!(!app.world().resource::<ColumnStore>().has_unlit_arrivals());
        assert_eq!(sky_and_block(&app, BlockPos::new(8, 21, 8)).1, 14);
        assert_eq!(sky_and_block(&app, BlockPos::new(8 + 16 * 7, 21, 8)).1, 14);
    }

    #[test]
    fn two_readers_each_see_every_change_in_order() {
        use bevy::ecs::change_detection::DetectChanges;

        let mut app = App::new();
        app.init_resource::<ColumnStore>()
            .init_resource::<Arrivals>()
            .init_resource::<BlockPredictions>()
            .init_resource::<Seen<0>>()
            .init_resource::<Seen<1>>()
            .add_message::<ColumnChange>()
            .add_systems(
                Update,
                (
                    settle_columns,
                    (read_into::<0>, read_into::<1>).after(settle_columns),
                ),
            );
        let pos = ColumnPos::new(4, -7);
        let column = || Column::unlit(EXTENT.min_section_y, vec![None; EXTENT.sections]);

        app.world_mut()
            .resource_mut::<ColumnStore>()
            .insert(pos, column());
        app.update();

        let rows = EXTENT.sections + 2;
        let mut sky: Vec<RowLight> = (0..rows).map(|_| RowLight::Unchanged).collect();
        sky[1] = RowLight::Filled(one_lit_cell(0, 15));
        let block = (0..rows).map(|_| RowLight::Unchanged).collect();
        let mut store = app.world_mut().resource_mut::<ColumnStore>();
        store.relight(pos, &ColumnLight { sky, block });
        store.insert(pos, column());
        store.remove(pos);
        app.update();

        let expected = vec![
            ("arrived", pos, Vec::new()),
            ("relit", pos, vec![-1]),
            ("departed", pos, Vec::new()),
            ("arrived", pos, Vec::new()),
            ("departed", pos, Vec::new()),
        ];
        assert_eq!(app.world().resource::<Seen<0>>().0, expected);
        assert_eq!(app.world().resource::<Seen<1>>().0, expected);

        let changed = app.world().resource_ref::<ColumnStore>().last_changed();
        app.update();
        assert_eq!(
            app.world().resource::<Seen<0>>().0,
            expected,
            "a frame where nothing lands writes nothing"
        );
        assert_eq!(app.world().resource::<Seen<1>>().0, expected);
        assert_eq!(
            app.world().resource_ref::<ColumnStore>().last_changed(),
            changed,
            "settling nothing leaves the store's change tick where it was"
        );
    }
}
