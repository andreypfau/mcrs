use bevy::prelude::*;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_gui_screen::WorldShown;

pub fn show_world(players: Query<(), With<Player>>, mut shown: ResMut<WorldShown>) {
    shown.set_if_neq(WorldShown(!players.is_empty()));
}
