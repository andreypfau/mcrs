use bevy::prelude::*;
use mcrs_minecraft_dimension::{Dimension, DimensionType};
use mcrs_minecraft_protocol_game::player::PlayerSpawnInfo;
use mcrs_minecraft_resource::{Id, ResourceKeyBuf};

#[derive(Component, Clone, Debug)]
pub struct JoinedGame {
    pub player_id: i32,
    pub dimensions: Vec<ResourceKeyBuf<Dimension>>,
}

#[derive(Component, Clone, Debug)]
pub struct CurrentDimension {
    pub key: ResourceKeyBuf<Dimension>,
    pub dimension_type: Id<DimensionType>,
}

impl CurrentDimension {
    pub fn of(spawn: &PlayerSpawnInfo) -> Self {
        CurrentDimension {
            key: spawn.dimension.clone(),
            dimension_type: spawn.dimension_type_id,
        }
    }
}
