use bevy_ecs::prelude::*;

#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuiScale(pub u32);
