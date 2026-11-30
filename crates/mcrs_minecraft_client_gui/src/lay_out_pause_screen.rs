use bevy::prelude::*;
use bevy::time::Real;
use mcrs_minecraft_client_widget::{GuiExtent, GuiInput, WidgetEvent};
use mcrs_minecraft_client_world::session::LocalServer;
use mcrs_minecraft_font::{ClientLanguage, Font};
use mcrs_minecraft_gui_scene::GuiPointer;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::gui_clock;

use crate::menu::Menu;
use crate::pause_screen::{PauseScreen, pause_screen};
use crate::widgets_of::widgets_of;

fn last_button_key(local_server: Option<&LocalServer>) -> &'static str {
    if local_server.is_some() {
        "menu.returnToMenu"
    } else {
        "menu.disconnect"
    }
}

pub(crate) fn lay_out_pause_screen(
    screens: Query<(Entity, Option<&Menu>), With<PauseScreen>>,
    (size, pointer, time): (Res<GuiSize>, Res<GuiPointer>, Res<Time<Real>>),
    (language, font): (Res<ClientLanguage>, Res<Font>),
    local_server: Option<Res<LocalServer>>,
    mut commands: Commands,
    mut events: Local<Vec<WidgetEvent>>,
) {
    let extent = GuiExtent::new(size.width, size.height);
    let last_key = last_button_key(local_server.as_deref());
    for (screen, shown) in &screens {
        let input = shown.map_or_else(
            || GuiInput::new(pointer.point()),
            |menu| menu.widgets.input(),
        );
        let Some(widgets) = pause_screen(extent, &language, &font, last_key)
            .and_then(|widgets| widgets_of(extent, input, widgets))
        else {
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
