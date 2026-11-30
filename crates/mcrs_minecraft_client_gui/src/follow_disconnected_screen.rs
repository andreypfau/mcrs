use bevy::prelude::*;
use mcrs_minecraft_client_widget::WidgetEvent;

use crate::disconnected_screen::{self, DisconnectedScreen};
use crate::menu_event::MenuEvent;
use crate::menu_event_kind::MenuEventKind;

pub(crate) fn follow_disconnected_screen(
    mut events: MessageReader<MenuEvent>,
    screens: Query<(), With<DisconnectedScreen>>,
    mut commands: Commands,
) {
    for event in events.read() {
        if screens.contains(event.screen)
            && let MenuEventKind::Widget(WidgetEvent::Activated {
                widget: disconnected_screen::BACK,
                ..
            }) = event.kind
        {
            commands.entity(event.screen).try_despawn();
        }
    }
}
