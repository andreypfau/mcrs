use bevy_ecs::prelude::*;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EscapeRule {
    #[default]
    Close,
    Refuse,
}
