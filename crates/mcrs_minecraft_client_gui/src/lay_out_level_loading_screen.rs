use bevy::prelude::*;
use bevy::time::Real;
use mcrs_minecraft_client_widget::{GuiExtent, GuiInput, WidgetEvent};
use mcrs_minecraft_font::{ClientLanguage, Font};
use mcrs_minecraft_gui_scene::GuiPointer;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::gui_clock;

use crate::level_loading_screen::{LevelLoadingScreen, level_loading_screen};
use crate::menu::Menu;
use crate::widgets_of::widgets_of;

pub(crate) fn lay_out_level_loading_screen(
    screens: Query<(Entity, Option<&Menu>), With<LevelLoadingScreen>>,
    (size, pointer, time): (Res<GuiSize>, Res<GuiPointer>, Res<Time<Real>>),
    (language, font): (Res<ClientLanguage>, Res<Font>),
    mut commands: Commands,
    mut events: Local<Vec<WidgetEvent>>,
) {
    let extent = GuiExtent::new(size.width, size.height);
    for (screen, shown) in &screens {
        let input = shown.map_or_else(
            || GuiInput::new(pointer.point()),
            |menu| menu.widgets.input(),
        );
        let Some(widgets) = widgets_of(
            extent,
            input,
            [level_loading_screen(extent, &language, &font)],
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
