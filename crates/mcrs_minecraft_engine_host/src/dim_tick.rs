use bevy_app::SubApp;
use bevy_ecs::change_detection::DetectChangesMut;
use bevy_ecs::component::ComponentId;
use bevy_ecs::message::{Message, Messages};
use bevy_ecs::resource::Resource;
use bevy_ecs::schedule::{ScheduleLabel, SystemSet};
use bevy_ecs::system::{Res, ResMut};
use bevy_ecs::world::World;
use mcrs_engine_cell::{SubAppWorld, Tick};
use mcrs_minecraft_core::Versioned;
use mcrs_minecraft_engine_registries::RegistrySnapshot;
use mcrs_minecraft_engine_world::entity::player::Player;
use mcrs_minecraft_engine_world::world::lifecycle::trace::{ColumnTraceLog, TraceEvent};
use mcrs_minecraft_engine_world::world::storage::column::ColumnPosComponent;
use mcrs_minecraft_environment::WorldClocks;
use mcrs_voxel::SectionPos;

use crate::cell_mail;
use crate::cell_mail::{CellInbox, CellMail};
use crate::channel_types::ToDim;
use crate::command_handoff::CommandHandoff;
use crate::dim_mail::DimMail;
use crate::held_joins::HeldJoins;
use crate::player_roster::{ForeignPlayers, OwnPlayers, RosterRow};
use crate::to_muxer::ClientOutput;
use mcrs_minecraft_engine_columns::{
    ColumnProduction, ColumnRequests, ColumnStoreInput, ColumnStoreLink, ColumnStoreOutput,
    GenerationWant, RemoteTicket,
};
use mcrs_minecraft_engine_player::OrderedPlayer;
use mcrs_minecraft_engine_player::{Departure, PlayerTransfer};
use mcrs_minecraft_engine_player::{PersistedSnapshotExt, PlayerSaveQueue};
use mcrs_minecraft_engine_shared::{
    BanList, ColumnRequest, EditBans, EditClock, EditOps, EditWhitelist, GameTime,
    InboundPlayerDespawn, InboundPlayerPacket, InboundPlayerSpawn, OpList, OutboundPlayerReleased,
    RunningDimensions, ServerEdit, TileEvents, Whitelist,
};
use mcrs_minecraft_engine_world::birth_clock::BirthClock;
use mcrs_minecraft_engine_world::entity_ids::{CellEntityIds, EntityIdRange};
use mcrs_minecraft_engine_world::game_pause::GamePause;
use mcrs_minecraft_engine_world::game_rules::GameRules;
use mcrs_minecraft_engine_world::tick_pace::TickPace;

#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TickDimensions;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TickDimensionsSet {
    Route,
    Tick,
}

pub type DimWorld = SubAppWorld<DimInput, DimOutput>;

pub struct DimInput {
    pub(crate) save: Option<mcrs_minecraft_engine_columns::SaveRequest>,
    pub(crate) game_time: GameTime,
    pub(crate) pause: GamePause,
    pub(crate) birth_clock: BirthClock,
    pub(crate) clocks: Option<WorldClocks>,
    pub(crate) ops: Option<OpList>,
    pub(crate) whitelist: Option<Whitelist>,
    pub(crate) bans: Option<BanList>,
    pub(crate) game_rules: Option<GameRules>,
    pub(crate) tick_pace: Option<TickPace>,
    pub(crate) registries: Option<Versioned<RegistrySnapshot>>,
    pub(crate) dimensions: Option<RunningDimensions>,
    pub(crate) players: Option<Vec<RosterRow>>,
    pub(crate) control: Vec<ToDim>,
    pub(crate) serverbound: Vec<InboundPlayerPacket>,
    pub(crate) entity_id_grant: Option<EntityIdRange>,
    pub(crate) column_requests: Vec<ColumnRequest>,
    pub(crate) cell_mail: CellMail,
    pub(crate) store_answers: Vec<ColumnStoreOutput>,
    pub(crate) generated_answers: Vec<ColumnStoreOutput>,
}

#[derive(Default)]
pub struct DimOutput {
    pub(crate) client: ClientOutput,
    pub(crate) traces: Vec<TraceEvent>,
    pub(crate) departures: Vec<Departure>,
    pub(crate) wants_entity_ids: bool,
    pub(crate) roster: Vec<RosterRow>,
    pub(crate) clock_edits: Vec<EditClock>,
    pub(crate) whitelist_edits: Vec<EditWhitelist>,
    pub(crate) ban_edits: Vec<EditBans>,
    pub(crate) ops_edits: Vec<EditOps>,
    pub(crate) server_edits: Vec<ServerEdit>,
    pub(crate) cell_mail: CellMail,
    pub(crate) store_inputs: Vec<ColumnStoreInput>,
    pub(crate) generation_asks: Vec<GenerationWant>,
    pub(crate) player_save_failed: bool,
}

impl DimOutput {
    pub(crate) fn merge(&mut self, other: Self) {
        self.client.append(other.client);
        self.departures.extend(other.departures);
        self.clock_edits.extend(other.clock_edits);
        self.whitelist_edits.extend(other.whitelist_edits);
        self.ban_edits.extend(other.ban_edits);
        self.ops_edits.extend(other.ops_edits);
        self.server_edits.extend(other.server_edits);
        self.player_save_failed |= other.player_save_failed;
    }
}

#[derive(Resource, Default)]
pub(crate) struct DimInbox {
    control: Vec<ToDim>,
    serverbound: Vec<InboundPlayerPacket>,
}

impl DimInbox {
    fn is_empty(&self) -> bool {
        self.control.is_empty() && self.serverbound.is_empty()
    }
}

pub(crate) fn dim_world(sub_app: SubApp) -> DimWorld {
    SubAppWorld::new(sub_app, apply_input, take_output).with_idle_check(is_idle)
}

fn is_idle(world: &mut World) -> bool {
    world
        .get_resource::<DimInbox>()
        .is_none_or(DimInbox::is_empty)
        && world
            .get_resource::<CellInbox>()
            .is_none_or(|inbox| inbox.0.is_empty())
        && world
            .get_resource::<ColumnRequests>()
            .is_none_or(|requests| requests.0.is_empty())
        && world
            .get_resource::<ColumnStoreLink>()
            .is_none_or(ColumnStoreLink::is_idle)
        && world
            .get_resource::<ColumnProduction>()
            .is_none_or(ColumnProduction::is_idle)
        && world
            .get_resource::<PlayerSaveQueue>()
            .is_none_or(PlayerSaveQueue::is_idle)
        && world
            .get_resource::<HeldJoins>()
            .is_none_or(|held| held.0.is_empty())
        && !holds_busy_entity(world)
}

fn holds_busy_entity(world: &World) -> bool {
    let busy: [Option<ComponentId>; 4] = [
        world.component_id::<Player>(),
        world.component_id::<RemoteTicket>(),
        world.component_id::<SectionPos>(),
        world.component_id::<ColumnPosComponent>(),
    ];
    let archetypes = world.archetypes();
    busy.iter().flatten().any(|id| {
        archetypes.component_index().get(id).is_some_and(|holding| {
            holding.keys().any(|&archetype| {
                archetypes
                    .get(archetype)
                    .is_some_and(|archetype| !archetype.is_empty())
            })
        })
    })
}

fn apply_input(world: &mut World, _tick: Tick, input: DimInput) {
    if let Some(request) = input.save {
        world.insert_resource(request);
    }
    if let Some(mut time) = world.get_resource_mut::<GameTime>() {
        time.set_if_neq(input.game_time);
    }
    match world.get_resource_mut::<GamePause>() {
        Some(mut pause) => {
            pause.set_if_neq(input.pause);
        }
        None => world.insert_resource(input.pause),
    }
    world.insert_resource(input.birth_clock);
    if let Some(clocks) = input.clocks {
        world.insert_resource(clocks);
    }
    if let Some(ops) = input.ops {
        world.insert_resource(ops);
    }
    if let Some(whitelist) = input.whitelist {
        world.insert_resource(whitelist);
    }
    if let Some(bans) = input.bans {
        world.insert_resource(bans);
    }
    if let Some(game_rules) = input.game_rules {
        world.insert_resource(game_rules);
    }
    if let Some(tick_pace) = input.tick_pace {
        world.insert_resource(tick_pace);
    }
    if let Some(registries) = input.registries {
        mcrs_minecraft_engine_registries::apply_registries(world, registries);
    }
    if let Some(dimensions) = input.dimensions {
        world.insert_resource(dimensions);
    }
    if let Some(foreign) = world.get_resource_mut::<ForeignPlayers>() {
        foreign
            .map_unchanged(|foreign| &mut foreign.0)
            .set_if_neq(input.players.unwrap_or_default());
    }
    if let Some(range) = input.entity_id_grant
        && let Some(mut ids) = world.get_resource_mut::<CellEntityIds>()
    {
        ids.add(range);
    }
    if let Some(mut inbox) = world.get_resource_mut::<DimInbox>() {
        inbox.control.extend(input.control);
        inbox.serverbound.extend(input.serverbound);
    }
    if !input.cell_mail.is_empty()
        && let Some(mut inbox) = world.get_resource_mut::<CellInbox>()
    {
        let mut mail = input.cell_mail;
        inbox.0.append(&mut mail);
    }
    if !input.column_requests.is_empty()
        && let Some(mut requests) = world.get_resource_mut::<ColumnRequests>()
    {
        requests.0.extend(input.column_requests);
    }
    if !input.store_answers.is_empty()
        && let Some(mut store) = world.get_resource_mut::<ColumnStoreLink>()
    {
        store.receive(input.store_answers);
    }
    if !input.generated_answers.is_empty()
        && let Some(mut store) = world.get_resource_mut::<ColumnStoreLink>()
    {
        store.receive_generated(input.generated_answers);
    }
}

fn take_output(world: &mut World) -> DimOutput {
    let mut output = DimOutput::default();
    world.remove_resource::<mcrs_minecraft_engine_columns::SaveRequest>();
    mcrs_minecraft_engine_player::depart_players(world, &mut output.departures);
    cell_mail::take_cell_mail(world, &mut output.cell_mail);
    if !output.departures.is_empty() || !output.cell_mail.crossings.is_empty() {
        mcrs_minecraft_engine_player::flush_player_saves(world);
    }
    drain_into(world, &mut output.client.packets);
    if let Some(mut released) = world.get_resource_mut::<Messages<OutboundPlayerReleased>>() {
        output
            .client
            .released
            .extend(released.drain().map(|released| released.session));
    }
    drain_into(world, &mut output.client.attached);
    output.player_save_failed = world
        .get_resource_mut::<PlayerSaveQueue>()
        .is_some_and(|mut queue| queue.take_failed());
    if let Some(log) = world.get_resource::<ColumnTraceLog>() {
        output.traces.extend(log.drain());
    }
    if let Some(mut events) = world.get_resource_mut::<TileEvents>() {
        output.client.tiles = events.take();
    }
    output.wants_entity_ids = world
        .get_resource::<CellEntityIds>()
        .is_some_and(CellEntityIds::wants_range);
    if let Some(mut own) = world.get_resource_mut::<OwnPlayers>() {
        output.roster = std::mem::take(&mut own.0);
        let departures = &output.departures;
        output.roster.retain(|row| {
            !departures
                .iter()
                .any(|departure| departure.session == row.session)
        });
    }
    if let Some(mut mail) = world.get_resource_mut::<DimMail>() {
        output.client.orders = std::mem::take(&mut mail.orders);
        output.clock_edits = std::mem::take(&mut mail.clock_edits);
        output.whitelist_edits = std::mem::take(&mut mail.whitelist_edits);
        output.ban_edits = std::mem::take(&mut mail.ban_edits);
        output.ops_edits = std::mem::take(&mut mail.ops_edits);
        output.server_edits = std::mem::take(&mut mail.server_edits);
        output.client.handoffs = std::mem::take(&mut mail.handoffs);
    }
    drain_into(world, &mut output.client.views);
    drain_into(world, &mut output.client.column_versions);
    drain_into(world, &mut output.client.column_changes);
    drain_into(world, &mut output.client.positions);
    drain_into(world, &mut output.client.block_acks);
    if let Some(mut store) = world.get_resource_mut::<ColumnStoreLink>() {
        store.take_sent(&mut output.store_inputs);
        store.take_generation_asks(&mut output.generation_asks);
    }
    output
}

fn drain_into<M: Message>(world: &mut World, out: &mut Vec<M>) {
    if let Some(mut messages) = world.get_resource_mut::<Messages<M>>() {
        out.extend(messages.drain());
    }
}

pub(crate) fn drain_dim_inbox(
    mut inbox: ResMut<DimInbox>,
    mut held: Option<ResMut<HeldJoins>>,
    mut spawns: ResMut<Messages<InboundPlayerSpawn>>,
    mut despawns: ResMut<Messages<InboundPlayerDespawn>>,
    mut serverbound: ResMut<Messages<InboundPlayerPacket>>,
    mut transfers: ResMut<Messages<PlayerTransfer>>,
    mut orders: ResMut<Messages<OrderedPlayer>>,
    mut handoffs: ResMut<Messages<CommandHandoff>>,
) {
    let inbox = &mut *inbox;
    for message in inbox.control.drain(..) {
        match message {
            ToDim::Spawn(spawn) => match held.as_deref_mut() {
                Some(held) if matches!(spawn.snapshot.pos(), Ok(None)) => held.0.push(spawn),
                _ => {
                    spawns.write(spawn);
                }
            },
            ToDim::Despawn(despawn) => {
                despawns.write(despawn);
            }
            ToDim::Transfer(transfer) => {
                transfers.write(*transfer);
            }
            ToDim::Order(order) => {
                orders.write(order);
            }
            ToDim::Command(handoff) => {
                handoffs.write(*handoff);
            }
        }
    }
    serverbound.write_batch(inbox.serverbound.drain(..));
}

pub(crate) fn inbox_holds_messages(inbox: Res<DimInbox>) -> bool {
    !inbox.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcrs_minecraft_engine_columns::SaveRequest;

    fn input(save: Option<SaveRequest>) -> DimInput {
        DimInput {
            save,
            game_time: GameTime(0),
            pause: GamePause::Running,
            birth_clock: BirthClock(0),
            clocks: None,
            ops: None,
            whitelist: None,
            bans: None,
            game_rules: None,
            tick_pace: None,
            registries: None,
            dimensions: None,
            players: None,
            control: Vec::new(),
            serverbound: Vec::new(),
            entity_id_grant: None,
            column_requests: Vec::new(),
            cell_mail: CellMail::default(),
            store_answers: Vec::new(),
            generated_answers: Vec::new(),
        }
    }

    #[test]
    fn a_save_request_lasts_one_tick_in_a_world_without_a_column_store() {
        let mut world = World::new();
        apply_input(&mut world, Tick::default(), input(Some(SaveRequest::Dirty)));
        assert!(world.contains_resource::<SaveRequest>());

        take_output(&mut world);
        assert!(!world.contains_resource::<SaveRequest>());
    }

    #[test]
    fn a_departing_player_waits_for_the_running_write_of_its_file() {
        use mcrs_minecraft_engine_player::{persistence_test_app, temp_world_dir, test_profile};
        use mcrs_minecraft_engine_world::entity::physics::Transform;
        use mcrs_minecraft_engine_world::entity::player::ChangeDimensionRequest;
        use mcrs_minecraft_engine_world::session::{Owner, PlayerSession};
        use mcrs_minecraft_entity_key::EntityUuid;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let dir = temp_world_dir();
        let mut app = persistence_test_app(&dir);
        app.add_message::<ChangeDimensionRequest>();
        let world = app.world_mut();
        let player = world
            .spawn((
                Player,
                Owner(PlayerSession(1)),
                EntityUuid(test_profile().id),
                Transform::default(),
                mcrs_minecraft_game_mode::PlayerGameMode::default(),
                mcrs_minecraft_engine_shared::PlayerFlying(false),
                mcrs_minecraft_engine_shared::PlayerOpLevel(0),
                mcrs_minecraft_engine_player::TeleportState::default(),
                test_profile(),
            ))
            .id();
        world.write_message(ChangeDimensionRequest {
            player,
            to: mcrs_minecraft_resource::ResourceKeyBuf::from_location(
                mcrs_minecraft_resource::ResourceLocationBuf::new("minecraft", "the_nether")
                    .unwrap(),
            ),
            transform: Transform::default(),
        });
        let (open, gate) = std::sync::mpsc::channel();
        let done = Arc::new(AtomicBool::new(false));
        world.insert_resource(PlayerSaveQueue::gated(gate, done.clone()));
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let _ = open.send(());
        });

        let output = take_output(world);

        assert_eq!(output.departures.len(), 1);
        assert!(done.load(Ordering::SeqCst), "the write finished first");
        let _ = std::fs::remove_dir_all(dir);
    }
}
