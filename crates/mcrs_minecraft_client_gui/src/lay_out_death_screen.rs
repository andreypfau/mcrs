use bevy::prelude::*;
use bevy::time::Real;
use mcrs_minecraft_client_widget::{GuiExtent, GuiInput, WidgetEvent};
use mcrs_minecraft_client_world::hardcore_mode::HardcoreMode;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_font::{ClientLanguage, Font};
use mcrs_minecraft_gui_scene::GuiPointer;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::gui_clock;

use crate::death_screen::DeathScreen;
use crate::menu::Menu;
use crate::widgets_of::widgets_of;

pub(crate) fn lay_out_death_screen(
    screens: Query<(Entity, &DeathScreen, Option<&Menu>)>,
    (size, pointer, time): (Res<GuiSize>, Res<GuiPointer>, Res<Time<Real>>),
    (language, font): (Res<ClientLanguage>, Res<Font>),
    hardcore: Query<&HardcoreMode, With<Player>>,
    mut commands: Commands,
    mut events: Local<Vec<WidgetEvent>>,
) {
    let extent = GuiExtent::new(size.width, size.height);
    let hardcore = hardcore.single().copied().unwrap_or_default();
    for (screen, death, shown) in &screens {
        let input = shown.map_or_else(
            || GuiInput::new(pointer.point()),
            |menu| menu.widgets.input(),
        );
        let Some(widgets) = widgets_of(
            extent,
            input,
            death.widgets(extent, &language, &font, hardcore),
        ) else {
            continue;
        };
        let mut built = Menu::new(widgets);
        built
            .widgets
            .focus_initial(None, gui_clock(&time), &mut events);
        events.clear();
        commands.entity(screen).try_insert(built);
    }
}
