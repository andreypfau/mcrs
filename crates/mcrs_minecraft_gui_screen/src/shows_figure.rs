use bevy_ecs::prelude::*;
use bevy_math::IRect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FigurePlacement {
    pub rect: IRect,
    pub units_per_block: f32,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct ShowsFigure(pub Option<FigurePlacement>);
