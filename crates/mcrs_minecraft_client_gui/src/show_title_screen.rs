use bevy::prelude::*;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_gui_screen::ScreenStack;

use crate::title_draw::TitleLayer;
use crate::title_screen::TitleScreen;

pub(crate) fn show_title_screen(
    stack: Res<ScreenStack>,
    players: Query<(), With<Player>>,
    titles: Query<(), With<TitleScreen>>,
    mut shown_before: Local<bool>,
    commands: Commands,
) {
    if !stack.is_empty() || !players.is_empty() || !titles.is_empty() {
        return;
    }
    let title = if *shown_before {
        TitleScreen::AGAIN
    } else {
        TitleScreen::FIRST
    };
    *shown_before = true;
    spawn_title_screen(commands, title);
}

pub(crate) fn spawn_title_screen(mut commands: Commands, title: TitleScreen) {
    commands.spawn((title, children![TitleLayer]));
}
