use bevy::prelude::*;
use bevy::time::Real;
use mcrs_minecraft_client_widget::{GuiExtent, GuiInput, WidgetEvent};
use mcrs_minecraft_font::{ClientLanguage, Font, Span};
use mcrs_minecraft_gui_scene::GuiPointer;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::WHITE;
use mcrs_minecraft_gui_scene::gui_clock;

use crate::disconnected_screen::{DisconnectedScreen, disconnected_screen};
use crate::menu::Menu;
use crate::session_screens::{DisconnectReason, Reason};
use crate::widgets_of::widgets_of;

pub(crate) fn lay_out_disconnected_screen(
    screens: Query<(Entity, Option<&Menu>), With<DisconnectedScreen>>,
    (size, pointer, time): (Res<GuiSize>, Res<GuiPointer>, Res<Time<Real>>),
    (language, font): (Res<ClientLanguage>, Res<Font>),
    reason: Res<DisconnectReason>,
    mut commands: Commands,
    mut events: Local<Vec<WidgetEvent>>,
) {
    let extent = GuiExtent::new(size.width, size.height);
    let title_key = reason
        .0
        .as_ref()
        .map_or("disconnect.lost", Reason::title_key);
    let spans: Vec<Span> = reason
        .0
        .iter()
        .map(|reason| Span::new(reason.text(&language), WHITE))
        .collect();
    for (screen, shown) in &screens {
        let input = shown.map_or_else(
            || GuiInput::new(pointer.point()),
            |menu| menu.widgets.input(),
        );
        let Some(widgets) = disconnected_screen(extent, &language, &font, title_key, &spans)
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
