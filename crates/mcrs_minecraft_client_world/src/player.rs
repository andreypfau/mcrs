use bevy::prelude::*;
use mcrs_minecraft_attack_cooldown::AttackCounter;

use crate::attack_counter_plugin::LastMainHandKind;
use crate::frame_target::FrameTarget;
use crate::last_sent_hotbar_slot::LastSentHotbarSlot;
use crate::player_load::PlayerLoad;

#[derive(Component)]
#[require(
    LastSentHotbarSlot,
    PlayerLoad,
    AttackCounter,
    LastMainHandKind,
    FrameTarget
)]
pub struct Player;

pub fn look_direction(yaw: f32, pitch: f32) -> Vec3 {
    let (pitch, yaw) = (pitch.to_radians(), -yaw.to_radians());
    Vec3::new(
        yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    )
}
