use bevy_ecs::prelude::*;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BackdropInset(pub i32);
