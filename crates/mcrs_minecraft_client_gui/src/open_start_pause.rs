use bevy::prelude::*;

use crate::pause_screen::PauseScreen;

pub fn open_start_pause(mut commands: Commands) {
    commands.spawn(PauseScreen);
}
