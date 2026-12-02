use bevy::prelude::*;
use mcrs_minecraft_engine_world::game_pause::PauseWish;

#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalWorldPause(pub PauseWish);

impl Default for LocalWorldPause {
    fn default() -> Self {
        Self(PauseWish::Run)
    }
}

#[must_use]
pub fn world_ticks_run(pause: Option<Res<LocalWorldPause>>) -> bool {
    pause.is_none_or(|pause| pause.0 == PauseWish::Run)
}
