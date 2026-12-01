use bevy_ecs::entity::Entity;
use bevy_ecs::event::EntityEvent;

#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuOpenCheck {
    #[event_target]
    pub viewer: Entity,
    refused: bool,
}

impl MenuOpenCheck {
    pub(crate) fn new(viewer: Entity) -> Self {
        Self {
            viewer,
            refused: false,
        }
    }

    pub fn refuse(&mut self) {
        self.refused = true;
    }

    #[must_use]
    pub fn is_refused(&self) -> bool {
        self.refused
    }
}
