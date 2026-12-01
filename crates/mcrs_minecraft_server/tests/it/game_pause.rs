use bevy_app::Last;
use bevy_ecs::entity::Entity;
use bevy_ecs::message::MessageReader;
use bevy_ecs::query::With;
use bevy_ecs::resource::Resource;
use bevy_ecs::system::ResMut;
use bevy_time::TimeUpdateStrategy;
use mcrs_minecraft_command_engine::CommandPlugin;
use mcrs_minecraft_command_vanilla::{VanillaCommands, VanillaCommandsPlugin};
use mcrs_minecraft_command_world::WorldCommandsPlugin;
use mcrs_minecraft_engine_entity_motion::MotionState;
use mcrs_minecraft_engine_host::{
    AutosaveCadence, AutosavePlugin, GamePauseHostPlugin, ServerStateHostPlugin, ToDim,
    WorldClockHostPlugin,
};
use mcrs_minecraft_engine_item::Dropped;
use mcrs_minecraft_engine_shared::{ColumnChange, GameTime, InboundPlayerDespawn, PacketPayload};
use mcrs_minecraft_engine_world::game_pause::{GamePause, PauseWish};
use mcrs_minecraft_engine_world::pause_request::PauseRequest;
use mcrs_minecraft_engine_world::world::dimension::Dimension;
use mcrs_minecraft_environment::{AdvanceTime, WorldClockPlugin};
use mcrs_minecraft_item_table::{DefinitionFile, ItemTable, bake};
use mcrs_minecraft_protocol::Bounded;
use mcrs_minecraft_protocol::uuid::Uuid;
use mcrs_minecraft_protocol_game::serverbound::ServerboundChatCommand;
use mcrs_minecraft_protocol_game::text::TextContent;
use mcrs_minecraft_server::{VanillaEntityPhysicsPlugin, VanillaItemEntityPlugin};
use mcrs_voxel::{BlockPos, BlockStateId};

use crate::commands::load_stone_column;
use crate::host_app::{self, PlayServer};
use crate::persistence::block_at;
use crate::support::chats;

const OPERATOR: Uuid = Uuid::from_u128(1);
const FILLED: BlockPos = BlockPos::new(1, 100, 1);

fn items() -> ItemTable {
    let files: Vec<String> = ["air", "stone"]
        .iter()
        .zip(0..)
        .map(|(name, id)| {
            format!(
                r#"{{"minecraft:item":{{"description":{{"identifier":"minecraft:{name}","protocol_id":{id}}},"components":{{"minecraft:max_stack_size":64}}}}}}"#
            )
        })
        .collect();
    bake(
        files.iter().map(|bytes| DefinitionFile {
            name: "test",
            bytes: bytes.as_bytes(),
        }),
        &ItemTable::leak([]),
    )
    .expect("the test items bake")
    .table
}

fn start() -> PlayServer {
    let mut app = host_app::make_host_app();
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.insert_resource(items());
    app.add_plugins(ServerStateHostPlugin);
    app.add_plugins(WorldClockPlugin);
    app.insert_resource(AdvanceTime(true));
    app.add_plugins(WorldClockHostPlugin);
    app.add_plugins(AutosavePlugin);
    app.add_plugins(GamePauseHostPlugin);
    app.add_plugins(CommandPlugin::<VanillaCommands>::new());
    app.add_plugins(VanillaCommandsPlugin);
    app.add_plugins(WorldCommandsPlugin);
    app.add_plugins(VanillaEntityPhysicsPlugin);
    app.add_plugins(VanillaItemEntityPlugin);
    let mut server = PlayServer::start(app, &[(OPERATOR, 4)], 0);
    let sub_app = host_app::sub_app(&mut server.app, server.dim);
    sub_app.init_resource::<Changes>();
    sub_app.add_systems(Last, capture);
    server
}

fn command(server: &mut PlayServer, operator: Entity, line: &str) -> Vec<PacketPayload> {
    server.queue(
        operator,
        &ServerboundChatCommand {
            command: Bounded(line),
        },
    );
    server.ticks(operator, 2)
}

fn replies(packets: &[PacketPayload]) -> Vec<String> {
    chats(packets)
        .into_iter()
        .map(|reply| match &reply.content {
            TextContent::Translate { translate, .. } => translate.to_string(),
            other => panic!("a translated answer: {other:?}"),
        })
        .collect()
}

#[derive(Resource, Default)]
struct Changes(Vec<PacketPayload>);

fn capture(mut changes: MessageReader<ColumnChange>, mut captured: ResMut<Changes>) {
    captured
        .0
        .extend(changes.read().map(|change| change.payload.clone()));
}

fn changes_filled(server: &mut PlayServer) -> bool {
    let changes = std::mem::take(&mut server.world().resource_mut::<Changes>().0);
    changes.iter().any(|payload| match payload {
        PacketPayload::BlockUpdate(update) => update.block_pos == FILLED,
        PacketPayload::SectionBlocksUpdate(_) => true,
        _ => false,
    })
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    game_time: i64,
    pig: f64,
    item: f64,
}

fn snapshot(server: &mut PlayServer) -> Snapshot {
    let game_time = server.app.world().resource::<GameTime>().0;
    let world = server.world();
    let pig = world
        .query::<&MotionState>()
        .iter(world)
        .map(|state| state.0.body.position.y)
        .next()
        .expect("the pig exists");
    let item = world
        .query::<&Dropped>()
        .iter(world)
        .map(|dropped| dropped.pos.y)
        .next()
        .expect("the item exists");
    Snapshot {
        game_time,
        pig,
        item,
    }
}

fn filled_block(server: &mut PlayServer) -> Option<BlockStateId> {
    let world = server.world();
    let dimension = world
        .query_filtered::<Entity, With<Dimension>>()
        .single(world)
        .expect("one dimension");
    block_at(world, dimension, FILLED)
}

fn set_host(server: &mut PlayServer, wish: PauseWish) {
    server
        .app
        .world_mut()
        .resource_mut::<PauseRequest>()
        .set_host(wish);
}

#[test]
fn menu_pause_011_a_paused_local_world_keeps_commands_and_stops_the_game_tick() {
    let mut server = start();
    load_stone_column(&mut server);
    let (operator, _) = server.join(OPERATOR, "op");
    command(&mut server, operator, "summon minecraft:pig 4 100 4");
    command(
        &mut server,
        operator,
        "summon minecraft:item 6 100 6 {Item:{id:\"minecraft:stone\",count:1}}",
    );
    server.ticks(operator, 2);

    let before = snapshot(&mut server);
    set_host(&mut server, PauseWish::Pause);
    server.ticks(operator, 1);
    assert_eq!(
        snapshot(&mut server),
        before,
        "the first paused tick runs no game tick"
    );
    assert_eq!(
        *server.app.world().resource::<GamePause>(),
        GamePause::Starting
    );
    assert!(
        server.app.world().resource::<AutosaveCadence>().is_due(),
        "a pause saves at its start"
    );
    let paused = snapshot(&mut server);
    server.ticks(operator, 5);
    assert_eq!(snapshot(&mut server), paused, "nothing advances in a pause");

    let packets = command(
        &mut server,
        operator,
        "fill 1 100 1 1 100 1 minecraft:stone",
    );
    assert_eq!(replies(&packets), ["commands.fill.success"]);
    let stone = filled_block(&mut server).expect("the filled section is loaded");
    assert_ne!(stone, BlockStateId::AIR, "the command writes in a pause");
    assert!(
        !changes_filled(&mut server),
        "the block update waits for the end of the pause"
    );

    set_host(&mut server, PauseWish::Run);
    let resumed = server.ticks(operator, 1);
    let set_time = resumed
        .iter()
        .find_map(|packet| match packet {
            PacketPayload::SetTime(set_time) => Some(set_time.game_time),
            _ => None,
        })
        .expect("the first tick after a pause sends the time");
    assert_eq!(set_time, paused.game_time);
    assert!(
        changes_filled(&mut server),
        "the held block update goes out"
    );
    assert_eq!(filled_block(&mut server), Some(stone));
    server.ticks(operator, 2);
    let running = snapshot(&mut server);
    assert!(running.game_time > paused.game_time, "time advances again");
    assert!(running.pig < paused.pig, "the pig falls again");
    assert!(running.item < paused.item, "the item falls again");
}

fn pause_and_save(server: &mut PlayServer) -> (GamePause, bool) {
    let world = server.app.world();
    (
        *world.resource::<GamePause>(),
        world.resource::<AutosaveCadence>().is_due(),
    )
}

#[test]
fn menu_pause_011_a_pause_needs_the_host_to_start_and_outlasts_its_leave() {
    let mut server = start();
    load_stone_column(&mut server);
    set_host(&mut server, PauseWish::Pause);
    let before_login: Vec<_> = (0..3)
        .map(|_| {
            server.ticks_all(1);
            pause_and_save(&mut server)
        })
        .collect();
    assert_eq!(
        before_login,
        [(GamePause::Running, false); 3],
        "a pause wish before the host joins starts no pause and no save"
    );

    let (operator, _) = server.join(OPERATOR, "op");
    assert!(
        server.app.world().resource::<GamePause>().is_paused(),
        "the wish pauses the world once the host is in play"
    );
    let paused = server.app.world().resource::<GameTime>().0;

    let session = server.session_of(operator).expect("the host has a session");
    let dim = server.dim;
    server.submit_to(dim, ToDim::Despawn(InboundPlayerDespawn { session }));
    server.ticks_all(4);
    assert_eq!(server.player_in(dim, operator), None, "the host has left");
    assert_eq!(
        (
            *server.app.world().resource::<GamePause>(),
            server.app.world().resource::<GameTime>().0,
        ),
        (GamePause::Paused, paused),
        "the pause outlasts the leave of the host"
    );
}
