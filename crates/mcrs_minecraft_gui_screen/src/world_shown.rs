use bevy_ecs::prelude::*;

#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WorldShown {
    #[default]
    Hidden,
    Shown,
}
