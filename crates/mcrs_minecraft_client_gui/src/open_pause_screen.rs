use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};
use mcrs_minecraft_client_world::screen::Screen;
use mcrs_minecraft_client_world::session::LocalServer;
use mcrs_minecraft_gui_scene::DebugModifier;
use mcrs_minecraft_gui_screen::ScreenStack;

use crate::cursor_grab::grab;
use crate::pause_overlay::PauseOverlay;
use crate::pause_screen::PauseScreen;

pub(crate) fn open_pause_screen(
    screen: Res<Screen>,
    stack: Res<ScreenStack>,
    keys: Res<ButtonInput<KeyCode>>,
    local_server: Option<Res<LocalServer>>,
    mut modifier: ResMut<DebugModifier>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    if *screen != Screen::None || !stack.is_empty() {
        return;
    }
    let chord = keys.pressed(KeyCode::F3);
    if chord {
        modifier.set_if_neq(DebugModifier { used: true });
    }
    if chord && local_server.is_some() {
        commands.spawn(PauseOverlay);
    } else {
        commands.spawn(PauseScreen);
    }
    grab(&mut cursor, false);
}
