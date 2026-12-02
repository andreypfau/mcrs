use bevy::prelude::*;
use mcrs_minecraft_client_options::ClientOptions;
use mcrs_minecraft_client_widget::{
    BUTTON_HEIGHT, DONE_BUTTON_WIDTH, GuiExtent, GuiInput, GuiRect, Slider, Widget, WidgetId,
    WidgetKind, WidgetValue,
};
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::WorldPause;

use crate::menu::Menu;
use crate::menu_draw::MenuLayer;
use crate::option_caption::option_caption;
use crate::option_screen::{OptionInput, OptionLayout, OptionScreen};
use crate::option_sub_screen::{self, OptionList, option_sub_screen};
use crate::widgets_of::widgets_of;
use mcrs_minecraft_font::{ClientLanguage, Font};

pub(crate) const SENSITIVITY: WidgetId = WidgetId(3);

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[require(ScreenEntry, MenuLayer, WorldPause = WorldPause::Pause)]
pub(crate) struct MouseSettingsScreen;

pub(crate) fn mouse_settings_screen(
    screen: GuiExtent,
    language: &ClientLanguage,
    font: &Font,
    options: &ClientOptions,
) -> Option<[Widget; 4]> {
    let [title, done] = option_sub_screen(
        screen,
        language,
        font,
        "options.mouse_settings.title",
        GuiExtent::new(DONE_BUTTON_WIDTH, BUTTON_HEIGHT),
    )?;
    let mut list = OptionList::new(screen);
    let [sensitivity] = list.option_row([Widget::new(
        SENSITIVITY,
        GuiRect::default(),
        sensitivity_caption(language, options.sensitivity),
        WidgetKind::Slider(Slider::continuous(f64::from(options.sensitivity))),
    )])?;
    Some([title, list.into_widget(), sensitivity, done])
}

pub(crate) fn write_option(options: &mut ClientOptions, widget: &Widget) {
    if widget.id() == SENSITIVITY
        && let Some(WidgetValue::Number(position)) = widget.value()
    {
        options.sensitivity = position as f32;
    }
}

fn sensitivity_caption(language: &ClientLanguage, sensitivity: f32) -> String {
    let named = |key| {
        option_caption(
            language,
            "options.generic_value",
            "options.sensitivity",
            language.get(key),
        )
    };
    if sensitivity == 0.0 {
        return named("options.sensitivity.min");
    }
    if sensitivity == 1.0 {
        return named("options.sensitivity.max");
    }
    let percent = (f64::from(sensitivity) * 200.0).trunc();
    option_caption(
        language,
        "options.percent_value",
        "options.sensitivity",
        &percent.to_string(),
    )
}

impl OptionScreen for MouseSettingsScreen {
    const DONE: WidgetId = option_sub_screen::DONE;

    fn menu(layout: OptionLayout, extent: GuiExtent, input: GuiInput) -> Option<Menu> {
        let widgets = mouse_settings_screen(extent, layout.language, layout.font, layout.options)?;
        Some(Menu::new(widgets_of(extent, input, widgets)?))
    }

    fn write_option(options: &mut ClientOptions, widget: &Widget, _input: OptionInput) {
        write_option(options, widget);
    }
}
