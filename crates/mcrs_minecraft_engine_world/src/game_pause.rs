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

    #[must_use]
    pub fn is_paused(self) -> bool {
        !self.runs_game_tick()
    }

    #[must_use]
    pub fn next(self, wish: PauseWish) -> Self {
        match (self.is_paused(), wish) {
            (false, PauseWish::Pause) => Self::Starting,
            (true, PauseWish::Pause) => Self::Paused,
            (true, PauseWish::Run) => Self::Ending,
            (false, PauseWish::Run) => Self::Running,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseWish {
    Run,
    Pause,
}

#[must_use]
pub fn game_tick_runs(pause: Option<Res<GamePause>>) -> bool {
    pause.is_none_or(|pause| pause.runs_game_tick())
}

#[must_use]
#[cfg_attr(mcrs_lint, mcrs::event_condition)]
pub fn pause_ends(pause: Option<Res<GamePause>>) -> bool {
    pause.is_some_and(|pause| *pause == GamePause::Ending)
}
