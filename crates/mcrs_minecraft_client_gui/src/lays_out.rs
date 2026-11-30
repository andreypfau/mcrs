use bevy::prelude::*;
use mcrs_minecraft_font::ClientLanguage;
use mcrs_minecraft_gui_atlas::GuiAtlasLayout;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_screen::TopScreen;

use crate::menu::Menu;

pub(crate) fn lays_out<K: Component>() -> impl SystemCondition<()> {
    resource_exists::<GuiAtlasLayout>
        .and_then(resource_exists::<ClientLanguage>)
        .and_then(
            any_match_filter::<(With<K>, Or<(Without<Menu>, Added<TopScreen>)>)>
                .or_else(resource_changed::<GuiSize>)
                .or_else(resource_changed::<ClientLanguage>),
        )
}

pub(crate) fn spawned_without_menu<K: Component>() -> impl SystemCondition<()> {
    resource_exists::<GuiAtlasLayout>
        .and_then(resource_exists::<ClientLanguage>)
        .and_then(any_match_filter::<(Added<K>, Without<Menu>)>)
}
