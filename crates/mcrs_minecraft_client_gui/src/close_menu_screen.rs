use bevy::prelude::*;
use bevy::window::CursorOptions;
use bevy::window::PrimaryWindow;
use mcrs_minecraft_network::event::Received;
use mcrs_minecraft_protocol_game::clientbound::ClientboundContainerClose;

use crate::cursor_grab;
use crate::menu_screen_kind::MenuScreenKind;
use crate::menu_screen_kind::MenuScreens;

pub(crate) fn close_menu_screen(
    received: On<Received<ClientboundContainerClose>>,
    screens: MenuScreens,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    if received.packet().is_none() || screens.is_empty() {
        return;
    }
    for screen in screens.iter() {
        MenuScreenKind::close(commands.entity(screen));
    }
    if let Ok(mut cursor) = cursor.single_mut() {
        cursor_grab::grab(&mut cursor, true);
    }
}
