use std::path::Path;

use bevy_app::Last;
use bevy_ecs::entity::Entity;
use bevy_ecs::message::MessageReader;
use bevy_ecs::resource::Resource;
use bevy_ecs::system::ResMut;
use bevy_math::DVec3;
use mcrs_minecraft_command_engine::CommandPlugin;
use mcrs_minecraft_command_vanilla::{VanillaCommands, VanillaCommandsPlugin};
use mcrs_minecraft_core::{Direction, Look};
use mcrs_minecraft_damage::Vitals;
use mcrs_minecraft_engine_columns::ColumnStoreLink;
use mcrs_minecraft_engine_player::TeleportState;
use mcrs_minecraft_engine_player::UnloadedClient;
use mcrs_minecraft_engine_player::{PlayerSprinting, ShiftKey, player_network_id};
use mcrs_minecraft_engine_shared::{
    BlockActionAck, PacketPayload, PersistedRegistry, PersistedSnapshot, SavedSpawn,
};
use mcrs_minecraft_engine_world::entity::physics::Transform;
use mcrs_minecraft_engine_world::game_rules::GameRules;
use mcrs_minecraft_game_rule::GameRule;
use mcrs_minecraft_protocol::uuid::Uuid;
use mcrs_minecraft_protocol::{Bounded, VarInt};
use mcrs_minecraft_protocol_game::serverbound::{
    ClientCommandAction, PlayerCommandAction, PlayerInputFlags, ServerboundAcceptTeleportation,
    ServerboundChatCommand, ServerboundClientCommand, ServerboundMovePlayerPos,
    ServerboundPlayerCommand, ServerboundPlayerInput, ServerboundUseItemOn,
};
use mcrs_minecraft_protocol_game::{Hand, MoveFlags};
use mcrs_minecraft_save::{PlayerDat, RespawnData};
use mcrs_minecraft_server::{
    VanillaEntityAttributesPlugin, VanillaEntityPhysicsPlugin, VanillaRespawnPlugin,
};

use crate::commands::{load_stone_column, load_stone_column_at};
use crate::host_app::{self, Arrival, PlayServer, sent_to};
use mcrs_voxel::BlockPos;

const PLAYER: Uuid = Uuid::from_u128(1);

struct Case {
    name: &'static str,
    killed: bool,
}

#[test]
fn perform_respawn_respawns_a_dead_player_at_the_world_spawn_and_ignores_a_living_one() {
    for case in [
        Case {
            name: "dead",
            killed: true,
        },
        Case {
            name: "alive",
            killed: false,
        },
    ] {
        let mut app = host_app::make_host_app();
        app.add_plugins(CommandPlugin::<VanillaCommands>::new());
        app.add_plugins(VanillaCommandsPlugin);
        app.add_plugins((
            VanillaEntityPhysicsPlugin,
            VanillaEntityAttributesPlugin,
            VanillaRespawnPlugin,
        ));
        let mut server = PlayServer::start(app, &[(PLAYER, 2)], 0);
        load_stone_column(&mut server);
        let (anchor, _) = server.join(PLAYER, "player");
        let _ = server.ticks_all(5);
        let session = server.session_of(anchor).unwrap();
        let player = server.player(anchor);
        if case.killed {
            server.queue(
                anchor,
                &ServerboundChatCommand {
                    command: Bounded("kill @s"),
                },
            );
            let _ = server.ticks_all(2);
        }
        let before = *server.world().get::<Vitals>(player).unwrap();
        let from = server.world().get::<Transform>(player).unwrap().translation;

        server.queue(
            anchor,
            &ServerboundClientCommand {
                action: ClientCommandAction::PerformRespawn,
            },
        );
        let sent = sent_to(session, server.ticks_all(2));
        let respawns = sent
            .iter()
            .filter(|packet| matches!(packet, PacketPayload::Respawn(_)))
            .count();
        let vitals = *server.world().get::<Vitals>(player).unwrap();
        let at = server.world().get::<Transform>(player).unwrap().translation;

        if case.killed {
            assert_eq!(before.health, 0.0, "{}: the player is dead", case.name);
            assert_eq!(respawns, 1, "{}: PLD-NET-001 sends one respawn", case.name);
            assert_eq!(vitals, Vitals::new(20.0), "{}: alive again", case.name);
            let offset = at - DVec3::new(0.5, 64.0, 0.5);
            assert!(
                offset.x.abs() <= 10.0 && offset.z.abs() <= 10.0 && offset.y == 0.0,
                "{}: PLD-RSP-004 puts the player on the stone inside the respawn radius around the world spawn, got {at}",
                case.name
            );
        } else {
            assert_eq!(
                (respawns, vitals, at),
                (0, before, from),
                "{}: PLD-RSP-001 ignores the request of a living player",
                case.name
            );
        }
    }
}

#[test]
fn perform_respawn_in_another_dimension_places_the_player_on_the_ground_of_the_world_spawn() {
    let mut app = host_app::make_host_app();
    app.add_plugins(CommandPlugin::<VanillaCommands>::new());
    app.add_plugins(VanillaCommandsPlugin);
    app.add_plugins((
        VanillaEntityPhysicsPlugin,
        VanillaEntityAttributesPlugin,
        VanillaRespawnPlugin,
    ));
    let mut server = PlayServer::start_in(
        app,
        &[
            ("minecraft:overworld", "minecraft:overworld"),
            ("minecraft:the_end", "minecraft:the_end"),
        ],
        &[(PLAYER, 2)],
        0,
    );
    load_stone_column(&mut server);
    let overworld = server.dim;
    let end = host_app::label_of(&server.app, "minecraft:the_end");
    server
        .world_in(overworld)
        .resource_mut::<GameRules>()
        .set(GameRule::RespawnRadius, 0);
    let (anchor, _) = server.join_in(end, PLAYER, "player");
    let session = server.session_of(anchor).unwrap();
    server.queue(
        anchor,
        &ServerboundChatCommand {
            command: Bounded("kill @s"),
        },
    );
    let _ = server.ticks_all(2);

    server.queue(
        anchor,
        &ServerboundClientCommand {
            action: ClientCommandAction::PerformRespawn,
        },
    );
    let sent = sent_to(session, server.ticks_all(6));

    let player = server
        .player_in(overworld, anchor)
        .expect("PLD-RSP-002 moves the player to the dimension of the world spawn");
    let at = server
        .world_in(overworld)
        .get::<Transform>(player)
        .unwrap()
        .translation;
    let told = sent.iter().rev().find_map(|packet| match packet {
        PacketPayload::PlayerPosition(position) => Some(position.position),
        _ => None,
    });
    let spawn = DVec3::new(0.5, 64.0, 0.5);
    assert_eq!(
        (at, told),
        (spawn, Some(spawn)),
        "PLD-RSP-004 puts the player on the stone of the target dimension and tells the client"
    );
}

#[test]
fn the_login_shows_the_death_screen_unless_immediate_respawn_is_on() {
    for immediate_respawn in [false, true] {
        let mut server = PlayServer::start(host_app::make_host_app(), &[], 0);
        let dim = server.dim;
        server
            .world_in(dim)
            .resource_mut::<GameRules>()
            .set(GameRule::ImmediateRespawn, i32::from(immediate_respawn));
        let (_, packets) = server.join(PLAYER, "player");
        let shown = packets.iter().find_map(|packet| match packet {
            PacketPayload::PlayerLogin(login) => Some(login.show_death_screen),
            _ => None,
        });
        assert_eq!(
            shown,
            Some(!immediate_respawn),
            "the death screen flag of the login is the negation of immediate_respawn={immediate_respawn}"
        );
    }
}

struct HoldCase {
    name: &'static str,
    spawn_x: i32,
    radius: i32,
    first: &'static [[i32; 2]],
    rest: &'static [[i32; 2]],
    entered: DVec3,
}

#[test]
fn a_player_without_a_saved_position_waits_for_the_spawn_columns_and_enters_on_the_surface() {
    for case in [
        HoldCase {
            name: "one spawn column",
            spawn_x: 0,
            radius: 0,
            first: &[],
            rest: &[[0, 0]],
            entered: DVec3::new(0.5, 64.0, 0.5),
        },
        HoldCase {
            name: "spawn column between loaded corners",
            spawn_x: 1,
            radius: 15,
            first: &[[-1, -1], [1, -1], [-1, 0], [1, 0]],
            rest: &[[0, -1], [0, 0]],
            entered: DVec3::new(1.5, 64.0, 0.5),
        },
    ] {
        let mut app = host_app::make_host_app();
        app.add_plugins((
            VanillaEntityPhysicsPlugin,
            VanillaEntityAttributesPlugin,
            VanillaRespawnPlugin,
        ));
        let mut server = PlayServer::start(app, &[], 0);
        let dim = server.dim;
        server
            .world()
            .resource_mut::<GameRules>()
            .set(GameRule::RespawnRadius, case.radius);
        server.world().insert_resource(SavedSpawn(RespawnData {
            pos: [case.spawn_x, 0, 0],
            ..RespawnData::default()
        }));
        server
            .world()
            .resource_mut::<ColumnStoreLink>()
            .generate_through_world();
        let arrival = Arrival {
            uuid: PLAYER,
            name: "player",
            position: DVec3::ZERO,
            view_distance: 2,
        };
        let anchor = host_app::admit_unplaced(&mut server.app, dim, &arrival);
        let session = server.session_of(anchor).unwrap();
        for [x, z] in case.first {
            load_stone_column_at(&mut server, *x, *z);
        }
        let mut sent = server.ticks_all(3);
        let before_columns = server.player_in(dim, anchor);

        for [x, z] in case.rest {
            load_stone_column_at(&mut server, *x, *z);
        }
        sent.extend(server.ticks_all(3));

        let player = server.player_in(dim, anchor);
        let at = player.map(|player| server.world().get::<Transform>(player).unwrap().translation);
        let first_told = sent_to(session, sent)
            .into_iter()
            .find_map(|packet| match packet {
                PacketPayload::PlayerPosition(position) => Some(position.position),
                _ => None,
            });
        assert_eq!(
            (before_columns.is_some(), at, first_told),
            (false, Some(case.entered), Some(case.entered)),
            "{}: SAVE-PLAYER-001 and PLD-RSP-007: the join waits for every spawn column, then enters on the stone and sends no earlier position",
            case.name
        );
    }
}

#[derive(Resource, Default)]
struct Acks(Vec<BlockActionAck>);

fn capture_acks(mut acks: MessageReader<BlockActionAck>, mut captured: ResMut<Acks>) {
    captured.0.extend(acks.read().copied());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dying {
    Killed,
    KilledInJoinWindow,
    JoinsWithNoHealth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Acted {
    moved: bool,
    used: bool,
}

const IGNORED: Acted = Acted {
    moved: false,
    used: false,
};

const APPLIED: Acted = Acted {
    moved: true,
    used: true,
};

fn accept_pending(server: &mut PlayServer, anchor: Entity) {
    let player = server.player(anchor);
    let world = server.world();
    let at = world.get::<Transform>(player).unwrap().translation;
    let Some(id) = world
        .get::<TeleportState>(player)
        .and_then(|teleport| teleport.pending())
        .map(|pending| pending.id)
    else {
        return;
    };
    server.queue(
        anchor,
        &ServerboundAcceptTeleportation {
            teleport_id: VarInt(id),
            position: at.into(),
            look: Look::default(),
        },
    );
    let _ = server.ticks_all(2);
}

fn act(server: &mut PlayServer, anchor: Entity) -> Acted {
    let player = server.player(anchor);
    let session = server.session_of(anchor).unwrap();
    let from = server.world().get::<Transform>(player).unwrap().translation;
    server.world().resource_mut::<Acks>().0.clear();
    server.queue(
        anchor,
        &ServerboundMovePlayerPos {
            position: (from + DVec3::X).into(),
            flags: MoveFlags::new().with_on_ground(true),
        },
    );
    server.queue(
        anchor,
        &ServerboundUseItemOn {
            hand: Hand::Main,
            block_pos: BlockPos::new(8, 63, 8),
            face: Direction::Up,
            cursor_x: 0.5,
            cursor_y: 1.0,
            cursor_z: 0.5,
            inside_block: false,
            world_border_hit: false,
            sequence: VarInt(1),
        },
    );
    let _ = server.ticks_all(2);
    let at = server.world().get::<Transform>(player).unwrap().translation;
    let acks = &server.world().resource::<Acks>().0;
    Acted {
        moved: at != from,
        used: acks.iter().any(|ack| ack.session == session),
    }
}

fn join_dying(server: &mut PlayServer, dying: Dying) -> Entity {
    let anchor = match dying {
        Dying::Killed | Dying::KilledInJoinWindow => server.join(PLAYER, "player").0,
        Dying::JoinsWithNoHealth => {
            let mut dat = PlayerDat::default();
            dat.root.put_float("Health", 0.0);
            let registry = server.app.world().resource::<PersistedRegistry>();
            let file =
                PersistedSnapshot::from_dat(&dat, registry, Path::new("player.dat")).unwrap();
            let arrival = Arrival {
                uuid: PLAYER,
                name: "player",
                position: DVec3::new(8.5, 64.0, 8.5),
                view_distance: 2,
            };
            let anchor = host_app::admit_with_file(&mut server.app, server.dim, &arrival, &file);
            let _ = server.ticks_all(3);
            anchor
        }
    };
    if dying != Dying::KilledInJoinWindow {
        server.load(anchor);
    }
    let _ = server.ticks_all(2);
    accept_pending(server, anchor);
    if let Dying::Killed | Dying::KilledInJoinWindow = dying {
        server.queue(
            anchor,
            &ServerboundChatCommand {
                command: Bounded("kill @s"),
            },
        );
        let _ = server.ticks_all(2);
    }
    anchor
}

#[test]
fn a_dead_player_cannot_act_until_its_respawn_and_the_load_window_after_it() {
    let rows = [
        Dying::Killed,
        Dying::KilledInJoinWindow,
        Dying::JoinsWithNoHealth,
    ];
    let mut seen = Vec::new();
    for dying in rows {
        let mut app = host_app::make_host_app();
        app.add_plugins(CommandPlugin::<VanillaCommands>::new());
        app.add_plugins(VanillaCommandsPlugin);
        app.add_plugins((
            VanillaEntityPhysicsPlugin,
            VanillaEntityAttributesPlugin,
            VanillaRespawnPlugin,
        ));
        let mut server = PlayServer::start(app, &[(PLAYER, 2)], 0);
        load_stone_column(&mut server);
        let sub_app = host_app::sub_app(&mut server.app, server.dim);
        sub_app.init_resource::<Acks>();
        sub_app.add_systems(Last, capture_acks);
        let anchor = join_dying(&mut server, dying);
        let player = server.player(anchor);
        assert_eq!(
            server.world().get::<Vitals>(player).unwrap().health,
            0.0,
            "{dying:?}: the player is dead"
        );

        server.load(anchor);
        let _ = server.ticks_all(61);
        let dead = act(&mut server, anchor);

        server.queue(
            anchor,
            &ServerboundClientCommand {
                action: ClientCommandAction::PerformRespawn,
            },
        );
        let _ = server.ticks_all(2);
        accept_pending(&mut server, anchor);
        let window = act(&mut server, anchor);

        server.load(anchor);
        let _ = server.ticks_all(1);
        let loaded = act(&mut server, anchor);

        seen.push((dying, [dead, window, loaded]));
    }
    assert_eq!(
        seen,
        rows.map(|dying| (dying, [IGNORED, IGNORED, APPLIED])),
        "dead after player_loaded and 60 ticks, then the load window after the respawn, then player_loaded"
    );
}

#[test]
fn the_respawn_ends_a_sprint_and_a_sneak_whose_release_came_while_dead() {
    let mut app = host_app::make_host_app();
    app.add_plugins(CommandPlugin::<VanillaCommands>::new());
    app.add_plugins(VanillaCommandsPlugin);
    app.add_plugins((
        VanillaEntityPhysicsPlugin,
        VanillaEntityAttributesPlugin,
        VanillaRespawnPlugin,
    ));
    let mut server = PlayServer::start(app, &[(PLAYER, 2)], 0);
    load_stone_column(&mut server);
    let (anchor, _) = server.join(PLAYER, "player");
    server.load(anchor);
    let _ = server.ticks_all(2);
    let entity_id = player_network_id(server.session_of(anchor).unwrap());
    server.queue(
        anchor,
        &ServerboundPlayerCommand {
            entity_id: VarInt(entity_id),
            action: PlayerCommandAction::StartSprinting,
            data: VarInt(0),
        },
    );
    server.queue(
        anchor,
        &ServerboundPlayerInput {
            input: PlayerInputFlags::new().with_shift(true),
        },
    );
    let _ = server.ticks_all(2);
    let player = server.player(anchor);
    let held = (
        *server.world().get::<PlayerSprinting>(player).unwrap(),
        *server.world().get::<ShiftKey>(player).unwrap(),
    );
    server.queue(
        anchor,
        &ServerboundChatCommand {
            command: Bounded("kill @s"),
        },
    );
    let _ = server.ticks_all(2);
    server.queue(
        anchor,
        &ServerboundPlayerCommand {
            entity_id: VarInt(entity_id),
            action: PlayerCommandAction::StopSprinting,
            data: VarInt(0),
        },
    );
    server.queue(
        anchor,
        &ServerboundPlayerInput {
            input: PlayerInputFlags::new(),
        },
    );
    server.queue(
        anchor,
        &ServerboundClientCommand {
            action: ClientCommandAction::PerformRespawn,
        },
    );
    let _ = server.ticks_all(2);
    let player = server.player(anchor);
    let respawned = (
        *server.world().get::<PlayerSprinting>(player).unwrap(),
        *server.world().get::<ShiftKey>(player).unwrap(),
    );

    assert_eq!(
        [held, respawned],
        [
            (PlayerSprinting(true), ShiftKey(true)),
            (PlayerSprinting(false), ShiftKey(false))
        ],
        "PLD-DTH-003 drops the releases of a dead player, so the accepted respawn ends the sprint and the sneak"
    );
}

fn loaded_alive(server: &mut PlayServer, dims: [Entity; 2], anchor: Entity) -> bool {
    dims.into_iter().any(|dim| {
        let Some(player) = server.player_in(dim, anchor) else {
            return false;
        };
        let world = server.world_in(dim);
        world.get::<Vitals>(player).is_some_and(Vitals::is_alive)
            && world.get::<UnloadedClient>(player).is_none()
    })
}

#[test]
fn the_load_window_after_a_respawn_ends_60_ticks_after_the_accepted_request() {
    let mut seen = Vec::new();
    let rows = [
        ("minecraft:overworld", Dying::Killed),
        ("minecraft:overworld", Dying::KilledInJoinWindow),
        ("minecraft:the_end", Dying::Killed),
    ];
    for (died_in, dying) in rows {
        let mut app = host_app::make_host_app();
        app.add_plugins(CommandPlugin::<VanillaCommands>::new());
        app.add_plugins(VanillaCommandsPlugin);
        app.add_plugins((
            VanillaEntityPhysicsPlugin,
            VanillaEntityAttributesPlugin,
            VanillaRespawnPlugin,
        ));
        let mut server = PlayServer::start_in(
            app,
            &[
                ("minecraft:overworld", "minecraft:overworld"),
                ("minecraft:the_end", "minecraft:the_end"),
            ],
            &[(PLAYER, 2)],
            0,
        );
        load_stone_column(&mut server);
        let dims = [
            server.dim,
            host_app::label_of(&server.app, "minecraft:the_end"),
        ];
        server
            .world_in(dims[0])
            .resource_mut::<GameRules>()
            .set(GameRule::RespawnRadius, 0);
        let death_dim = host_app::label_of(&server.app, died_in);
        let (anchor, _) = server.join_in(death_dim, PLAYER, "player");
        if dying != Dying::KilledInJoinWindow {
            server.load(anchor);
        }
        let _ = server.ticks_all(10);
        server.queue(
            anchor,
            &ServerboundChatCommand {
                command: Bounded("kill @s"),
            },
        );
        let _ = server.ticks_all(2);
        server.queue(
            anchor,
            &ServerboundClientCommand {
                action: ClientCommandAction::PerformRespawn,
            },
        );

        let loaded_at = (0..80).find(|_| {
            let _ = server.ticks_all(1);
            loaded_alive(&mut server, dims, anchor)
        });
        seen.push((died_in, dying, loaded_at));
    }
    assert_eq!(
        seen,
        rows.map(|(died_in, dying)| (died_in, dying, Some(60))),
        "PLD-DTH-003: a respawn in the same or in another dimension opens a fresh load window, and without player_loaded the window ends 60 ticks after the tick of the request"
    );
}
