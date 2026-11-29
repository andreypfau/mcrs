use bevy::math::DVec3;
use bevy::prelude::*;
use mcrs_minecraft_engine_world::entity::physics::Rotation;

use crate::movement_input::MovementInput;

pub const TICKS_PER_SECOND: f64 = 20.0;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sprint {
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MovePacket {
    PosRot,
    Pos,
    Rot,
}

#[derive(Component, Debug, Clone, Copy, Default)]
pub struct LastSentMovement(Option<SentMovement>);

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LastSentInput(Option<MovementInput>);

impl LastSentInput {
    pub(crate) fn record(&mut self, input: MovementInput) -> bool {
        if self.0 == Some(input) {
            return false;
        }
        self.0 = Some(input);
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SentMovement {
    position: DVec3,
    rotation: Rotation,
}

impl LastSentMovement {
    pub(crate) fn place(&mut self, position: DVec3, rotation: Rotation) {
        self.0 = Some(SentMovement { position, rotation });
    }

    pub(crate) fn tick(&mut self, position: DVec3, rotation: Rotation) -> Option<MovePacket> {
        let last = self.0.as_mut()?;
        let moved = position != last.position;
        let turned = rotation != last.rotation;
        *last = SentMovement { position, rotation };
        match (moved, turned) {
            (true, true) => Some(MovePacket::PosRot),
            (true, false) => Some(MovePacket::Pos),
            (false, true) => Some(MovePacket::Rot),
            (false, false) => None,
        }
    }
}

#[derive(Resource, Clone, Copy)]
pub struct LookOverride {
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Resource, Clone, Copy)]
pub struct PositionOverride(pub DVec3);

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct LocalPlayerTick;
