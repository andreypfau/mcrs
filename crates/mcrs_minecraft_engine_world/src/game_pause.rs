use bevy_ecs::resource::Resource;
use bevy_ecs::system::Res;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GamePause {
    #[default]
    Running,
    Starting,
    Paused,
    Ending,
}

impl GamePause {
    #[must_use]
    pub fn runs_game_tick(self) -> bool {
        matches!(self, Self::Running | Self::Ending)
    }
}

#[must_use]
pub fn game_tick_runs(pause: Option<Res<GamePause>>) -> bool {
    pause.is_none_or(|pause| pause.runs_game_tick())
}
