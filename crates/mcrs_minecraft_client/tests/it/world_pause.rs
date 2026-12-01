use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use bevy::input::InputPlugin;
use bevy::prelude::*;
use bevy::time::{TimePlugin, TimeUpdateStrategy};
use mcrs_minecraft_client::test_support::update_until;
use mcrs_minecraft_client_world::session::LocalServerStopped;
use mcrs_minecraft_client_world::{GuiTick, LocalWorldPause};
use mcrs_minecraft_engine_shared::GameTime;
use mcrs_minecraft_engine_world::game_pause::PauseWish;
use mcrs_minecraft_gui_screen::{GuiScreenPlugin, ScreenEntry, WorldPause};
use mcrs_minecraft_network::client::LeaveRequest;

use crate::local_world::LocalWorld;

const FRAME: Duration = Duration::from_millis(30);
const TICK: Duration = Duration::from_millis(50);
const SERVER_TICKS: u64 = 10;

static GAME_TIME: AtomicI64 = AtomicI64::new(0);
static SERVER_TICK_COUNT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug)]
struct Sides {
    game_time: i64,
    gui_tick: u64,
    overstep: Duration,
}

impl Sides {
    fn read(app: &App) -> Self {
        Self {
            game_time: GAME_TIME.load(Ordering::SeqCst),
            gui_tick: app.world().resource::<GuiTick>().0,
            overstep: app.world().resource::<Time<Fixed>>().overstep(),
        }
    }
}

fn watch_server(server: &mut App) {
    server.add_systems(FixedLast, (mirror_game_time, count_server_tick));
}

fn mirror_game_time(time: Option<Res<GameTime>>) {
    if let Some(time) = time {
        GAME_TIME.store(time.0, Ordering::SeqCst);
    }
}

fn count_server_tick() {
    SERVER_TICK_COUNT.fetch_add(1, Ordering::SeqCst);
}

fn add_screens(app: &mut App) {
    app.add_plugins((TimePlugin, InputPlugin, GuiScreenPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
        .insert_resource(Time::<Fixed>::from_duration(TICK));
}

fn pass_server_ticks(app: &mut App) -> u32 {
    let target = SERVER_TICK_COUNT.load(Ordering::SeqCst) + SERVER_TICKS;
    let mut frames = 0;
    while SERVER_TICK_COUNT.load(Ordering::SeqCst) < target {
        std::thread::sleep(Duration::from_millis(5));
        app.update();
        frames += 1;
    }
    frames
}

fn assert_both_tick(app: &mut App, phase: &str) {
    let before = Sides::read(app);
    let frames = pass_server_ticks(app);
    let after = Sides::read(app);
    assert!(
        after.game_time - before.game_time >= i64::try_from(SERVER_TICKS / 2).unwrap(),
        "{phase}: the server runs game ticks, from {before:?} to {after:?}"
    );
    let most = (FRAME * frames).as_millis() / TICK.as_millis() + 1;
    let ticks = after.gui_tick - before.gui_tick;
    assert!(
        ticks > 0 && u128::from(ticks) <= most,
        "{phase}: the client runs {ticks} world ticks in {frames} frames, at most {most}"
    );
}

#[test]
fn a_screen_that_pauses_stops_the_world_ticks_of_the_local_world_until_it_closes() {
    let mut world = LocalWorld::join("world-pause", watch_server, add_screens);
    let app = &mut world.app;
    assert_both_tick(app, "no screen");

    let running = app.world_mut().spawn(ScreenEntry::default()).id();
    app.update();
    assert_both_tick(app, "a screen that does not pause");

    let pausing = app
        .world_mut()
        .spawn((ScreenEntry::default(), WorldPause::Pause))
        .id();
    app.update();
    let start = Sides::read(app);
    pass_server_ticks(app);
    let paused = Sides::read(app);
    assert!(
        paused.game_time - start.game_time <= 1,
        "the server runs at most one game tick after the frame of the screen, from {start:?} to {paused:?}"
    );
    assert_eq!(
        (paused.gui_tick, paused.overstep),
        (start.gui_tick, start.overstep),
        "the client runs no world tick and keeps its partial tick"
    );

    app.world_mut().despawn(pausing);
    app.update();
    assert_both_tick(app, "the screen that pauses closed");

    app.world_mut().despawn(running);
    app.world_mut()
        .spawn((ScreenEntry::default(), WorldPause::Pause));
    app.update();
    pass_server_ticks(app);
    let paused = Sides::read(app);
    app.world_mut().write_message(LeaveRequest);
    update_until(app, |app| {
        let stopped = !app
            .world()
            .resource::<Messages<LocalServerStopped>>()
            .is_empty();
        assert!(
            stopped || app.world().resource::<LocalWorldPause>().0 == PauseWish::Pause,
            "the pause that the server received stays while the host leaves"
        );
        stopped
    });
    let left = Sides::read(app);
    assert_eq!(
        left.game_time, paused.game_time,
        "the server runs no game tick after the host leaves in a pause"
    );
    for _ in 0..4 {
        app.update();
    }
    assert!(
        Sides::read(app).gui_tick > left.gui_tick,
        "the client ticks again after the host leaves in a pause"
    );
    world.leave();
}
