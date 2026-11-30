use bevy::prelude::*;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_engine_inventory_menu::Menus;
use mcrs_minecraft_game_mode::Abilities;

use crate::menu_screen_kind::MenuScreenKind;

pub fn open_start_inventory(
    add: On<Add<Menus>>,
    players: Query<(&Menus, Option<&Abilities>), With<Player>>,
    mut commands: Commands,
) {
    let Ok((menus, abilities)) = players.get(add.entity) else {
        return;
    };
    let Some(menu) = menus.open() else {
        return;
    };
    MenuScreenKind::of(menus, abilities).open(commands.entity(menu));
    commands.entity(add.observer()).despawn();
}
