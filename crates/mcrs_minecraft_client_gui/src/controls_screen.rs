use bevy::prelude::*;
use mcrs_minecraft_client_widget::{
    BUTTON_HEIGHT, DONE_BUTTON_WIDTH, GuiExtent, GuiInput, GuiRect, Widget, WidgetId, WidgetKind,
};
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::WorldPause;

use crate::menu::Menu;
use crate::menu_draw::MenuLayer;
use crate::mouse_settings_screen::MouseSettingsScreen;
use crate::option_screen::{OptionLayout, OptionScreen};
use crate::option_sub_screen::{self, OptionList, option_sub_screen};
use crate::widgets_of::widgets_of;
use mcrs_minecraft_font::{ClientLanguage, Font};

pub(crate) const MOUSE_SETTINGS: WidgetId = WidgetId(3);

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[require(ScreenEntry, MenuLayer, WorldPause = WorldPause::Pause)]
pub(crate) struct ControlsScreen;

pub(crate) fn controls_screen(
    screen: GuiExtent,
    language: &ClientLanguage,
    font: &Font,
) -> Option<[Widget; 4]> {
    let [title, done] = option_sub_screen(
        screen,
        language,
        font,
        "controls.title",
        GuiExtent::new(DONE_BUTTON_WIDTH, BUTTON_HEIGHT),
    )?;
    let mut list = OptionList::new(screen);
    let [mouse_settings] = list.option_row([Widget::new(
        MOUSE_SETTINGS,
        GuiRect::default(),
        language.get("options.mouse_settings").to_owned(),
        WidgetKind::Button,
    )])?;
    Some([title, list.into_widget(), mouse_settings, done])
}

impl OptionScreen for ControlsScreen {
    const DONE: WidgetId = option_sub_screen::DONE;

    fn menu(layout: OptionLayout, extent: GuiExtent, input: GuiInput) -> Option<Menu> {
        let widgets = controls_screen(extent, layout.language, layout.font)?;
        Some(Menu::new(widgets_of(extent, input, widgets)?))
    }

    fn open(widget: WidgetId, mut commands: Commands) -> bool {
        if widget != MOUSE_SETTINGS {
            return false;
        }
        commands.spawn(MouseSettingsScreen);
        true
    }
}
