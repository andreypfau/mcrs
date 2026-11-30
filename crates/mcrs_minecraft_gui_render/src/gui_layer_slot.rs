use bevy::prelude::Entity;

use mcrs_minecraft_gui_scene::GuiBand;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct LayerSlot {
    pub(crate) band: GuiBand,
    pub(crate) depth: usize,
    pub(crate) part: u8,
    pub(crate) entity: Entity,
}
