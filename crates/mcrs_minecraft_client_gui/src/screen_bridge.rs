use bevy::prelude::*;
use mcrs_minecraft_gui_screen::EscapeRule;
use mcrs_minecraft_gui_screen::ScreenEntry;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[require(ScreenEntry, EscapeRule = EscapeRule::Refuse)]
pub(crate) struct ScreenBridge;

pub(crate) fn close_screen_bridge(
    bridge: Single<Entity, With<ScreenBridge>>,
    mut commands: Commands,
) {
    commands.entity(*bridge).try_despawn();
}
