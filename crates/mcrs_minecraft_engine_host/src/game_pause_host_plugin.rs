use bevy_app::{App, FixedFirst, FixedUpdate, Plugin};
use bevy_ecs::prelude::*;
use mcrs_minecraft_engine_world::game_pause::{GamePause, PauseWish, game_tick_runs};
use mcrs_minecraft_engine_world::pause_request::PauseRequest;
use mcrs_minecraft_engine_world::tick::GameTickSystems;

use crate::autosave::advance_autosave_cadence;
use crate::roster::PlayerRoster;

pub struct GamePauseHostPlugin;

impl Plugin for GamePauseHostPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PauseRequest>();
        app.init_resource::<GamePause>();
        app.configure_sets(FixedUpdate, GameTickSystems.run_if(game_tick_runs));
        app.add_systems(
            FixedFirst,
            follow_pause_request
                .run_if(pause_in_play)
                .before(advance_autosave_cadence),
        );
    }
}

fn pause_in_play(request: Res<PauseRequest>, pause: Res<GamePause>) -> bool {
    request.wish() == PauseWish::Pause || *pause != GamePause::Running
}

fn follow_pause_request(
    request: Res<PauseRequest>,
    roster: Option<Res<PlayerRoster>>,
    mut pause: ResMut<GamePause>,
) {
    let host_in_play = roster.is_some_and(|roster| roster.holds_players());
    let wish = if pause.is_paused() || host_in_play {
        request.wish()
    } else {
        PauseWish::Run
    };
    let next = pause.next(wish);
    pause.set_if_neq(next);
}
