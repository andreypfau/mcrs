use bevy_ecs::entity::Entity;
use mcrs_minecraft_command_engine::CommandPlugin;
use mcrs_minecraft_command_vanilla::{VanillaCommands, VanillaCommandsPlugin};
use mcrs_minecraft_damage::Vitals;
use mcrs_minecraft_engine_world::entity::physics::Transform;
use mcrs_minecraft_protocol::Bounded;
use mcrs_minecraft_protocol::uuid::Uuid;
use mcrs_minecraft_protocol_game::serverbound::ServerboundChatCommand;
use mcrs_minecraft_protocol_game::text::{Color, IntoText, Text};
use mcrs_minecraft_server::{
    VanillaEntityAttributesPlugin, VanillaEntityPhysicsPlugin, VanillaRespawnPlugin,
};

use crate::commands::load_stone_column;
use crate::host_app::{self, PlayServer};
use crate::support::chats;

const DEAD: Uuid = Uuid::from_u128(1);
const LIVE: Uuid = Uuid::from_u128(2);

#[derive(Clone, Copy)]
enum Runner {
    Dead,
    Live,
}

struct Case {
    line: &'static str,
    runner: Runner,
    reply: fn() -> Text,
    dead_moves: bool,
    live_moves: bool,
}

struct Fixture {
    server: PlayServer,
    dead: Entity,
    live: Entity,
}

impl Fixture {
    fn start() -> Self {
        let mut app = host_app::make_host_app();
        app.add_plugins(CommandPlugin::<VanillaCommands>::new());
        app.add_plugins(VanillaCommandsPlugin);
        app.add_plugins((
            VanillaEntityPhysicsPlugin,
            VanillaEntityAttributesPlugin,
            VanillaRespawnPlugin,
        ));
        let mut server = PlayServer::start(app, &[(DEAD, 2), (LIVE, 2)], 0);
        load_stone_column(&mut server);
        let (dead, _) = server.join(DEAD, "Dead");
        let (live, _) = server.join(LIVE, "Live");
        let _ = server.ticks_all(5);
        let mut world = Self { server, dead, live };
        world.run(live, "tp @s ~5 ~ ~");
        world.run(dead, "kill @s");
        let _ = world.server.ticks_all(2);
        let player = world.server.player(dead);
        assert!(
            !world
                .server
                .world()
                .get::<Vitals>(player)
                .unwrap()
                .has_health(),
            "the kill leaves the player dead"
        );
        world
    }

    fn run(&mut self, anchor: Entity, line: &str) -> Vec<Text> {
        chats(&self.server.send(
            anchor,
            &ServerboundChatCommand {
                command: Bounded(line),
            },
        ))
    }

    fn position(&mut self, anchor: Entity) -> Transform {
        let player = self.server.player(anchor);
        *self.server.world().get::<Transform>(player).unwrap()
    }
}

fn not_found(key: &'static str) -> Text {
    Text::translate(key, vec![]).color(Color::RED)
}

#[test]
fn a_blocked_command_selects_no_dead_player_and_the_others_still_do() {
    let cases = [
        Case {
            line: "tp @p ~ ~10 ~",
            runner: Runner::Dead,
            reply: || {
                Text::translate(
                    "commands.teleport.success.location.single",
                    vec![
                        "Live".into_text(),
                        "8.500000".into_text(),
                        "74.000000".into_text(),
                        "8.500000".into_text(),
                    ],
                )
            },
            dead_moves: false,
            live_moves: true,
        },
        Case {
            line: "tp Dead ~ ~10 ~",
            runner: Runner::Live,
            reply: || not_found("argument.entity.notfound.entity"),
            dead_moves: false,
            live_moves: false,
        },
        Case {
            line: "tp Live Dead",
            runner: Runner::Live,
            reply: || {
                Text::translate(
                    "commands.teleport.success.entity.single",
                    vec!["Live".into_text(), "Dead".into_text()],
                )
            },
            dead_moves: false,
            live_moves: true,
        },
        Case {
            line: "gamemode adventure Dead",
            runner: Runner::Live,
            reply: || not_found("argument.entity.notfound.player"),
            dead_moves: false,
            live_moves: false,
        },
        Case {
            line: "gamemode adventure @s",
            runner: Runner::Dead,
            reply: || not_found("argument.entity.notfound.player"),
            dead_moves: false,
            live_moves: false,
        },
        Case {
            line: "gamemode adventure",
            runner: Runner::Dead,
            reply: || not_found("argument.entity.notfound.player"),
            dead_moves: false,
            live_moves: false,
        },
        Case {
            line: "tp ~ ~10 ~",
            runner: Runner::Dead,
            reply: || not_found("argument.entity.notfound.entity"),
            dead_moves: false,
            live_moves: false,
        },
        Case {
            line: "kill @e[type=player]",
            runner: Runner::Live,
            reply: || Text::translate("commands.kill.success.single", vec!["Live".into_text()]),
            dead_moves: false,
            live_moves: false,
        },
        Case {
            line: "kill Dead",
            runner: Runner::Live,
            reply: || Text::translate("commands.kill.success.single", vec!["Dead".into_text()]),
            dead_moves: false,
            live_moves: false,
        },
    ];
    for case in cases {
        let mut world = Fixture::start();
        let dead_before = world.position(world.dead);
        let live_before = world.position(world.live);
        let mode_before = world.server.game_mode(world.dead);
        let runner = match case.runner {
            Runner::Dead => world.dead,
            Runner::Live => world.live,
        };
        let replies = world.run(runner, case.line);
        assert_eq!(replies.first(), Some(&(case.reply)()), "{}", case.line);
        let dead_moved = world.position(world.dead) != dead_before;
        let live_moved = world.position(world.live) != live_before;
        assert_eq!(
            (dead_moved, live_moved),
            (case.dead_moves, case.live_moves),
            "{}",
            case.line
        );
        assert_eq!(
            world.server.game_mode(world.dead),
            mode_before,
            "{}",
            case.line
        );
    }
}
