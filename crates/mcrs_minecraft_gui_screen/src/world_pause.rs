use bevy_ecs::prelude::*;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WorldPause {
    Pause,
    #[default]
    Run,
}
