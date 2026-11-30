use bevy::math::DVec3;
use bevy::prelude::*;

use mcrs_minecraft_engine_item::Selected;
use mcrs_minecraft_engine_world::entity::physics::{
    Rotation, Transform as PhysicsTransform, Velocity,
};

use crate::local_player::{LastSentMovement, Sprint};
use crate::player::Player;
use crate::previous_position::PreviousPosition;

pub fn player_at(position: DVec3, yaw: f32, pitch: f32) -> impl Bundle {
    let physics =
        PhysicsTransform::from_translation(position).with_rotation(Rotation::new(yaw, pitch));
    (
        Player,
        physics,
        PreviousPosition(position),
        Velocity(DVec3::ZERO),
        Sprint::default(),
        LastSentMovement::default(),
        Selected::default(),
    )
}
