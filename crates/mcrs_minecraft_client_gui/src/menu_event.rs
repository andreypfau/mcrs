use bevy::prelude::{Entity, Message};

use crate::menu_event_kind::MenuEventKind;

#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuEvent {
    pub screen: Entity,
    pub kind: MenuEventKind,
}
