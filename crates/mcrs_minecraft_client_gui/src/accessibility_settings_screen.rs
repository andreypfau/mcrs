use bevy::prelude::*;
use mcrs_minecraft_client_options::ClientOptions;
use mcrs_minecraft_client_widget::{
    BUTTON_HEIGHT, BUTTON_WIDTH, GuiExtent, GuiInput, GuiRect, Slider, TooltipDelay, Widget,
    WidgetId, WidgetKind, WidgetValue,
};
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::WorldPause;

use crate::controls_screen::ControlsScreen;
use crate::menu::Menu;
use crate::menu::WidgetTooltip;
use crate::menu_draw::MenuLayer;
use crate::option_caption::option_caption;
use crate::option_screen::{OptionInput, OptionLayout, OptionScreen};
use crate::option_sub_screen::{self, OptionList, option_sub_screen};
use crate::widgets_of::widgets_of;
use mcrs_minecraft_font::{ClientLanguage, Font, Span};
use mcrs_minecraft_gui_scene::WHITE;

pub(crate) const FOV_EFFECTS: WidgetId = WidgetId(3);
pub(crate) const CONTROLS: WidgetId = WidgetId(4);

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[require(ScreenEntry, MenuLayer, WorldPause = WorldPause::Pause)]
pub(crate) struct AccessibilitySettingsScreen;

pub(crate) fn accessibility_settings_screen(
    screen: GuiExtent,
    language: &ClientLanguage,
    font: &Font,
    options: &ClientOptions,
) -> Option<[Widget; 5]> {
    let [title, done] = option_sub_screen(
        screen,
        language,
        font,
        "options.accessibility.title",
        GuiExtent::new(BUTTON_WIDTH, BUTTON_HEIGHT),
    )?;
    let scale = options.fov_effect_scale;
    let mut fov_effects = Widget::new(
        FOV_EFFECTS,
        GuiRect::default(),
        fov_effects_caption(language, scale),
        WidgetKind::Slider(Slider::continuous(f64::from(scale).max(0.0).sqrt())),
    );
    fov_effects.tooltip = Some(TooltipDelay::default());
    let mut list = OptionList::new(screen);
    let [controls] = list.option_row([Widget::new(
        CONTROLS,
        GuiRect::default(),
        language.get("options.controls").to_owned(),
        WidgetKind::Button,
    )])?;
    let [fov_effects] = list.option_row([fov_effects])?;
    Some([title, list.into_widget(), controls, fov_effects, done])
}

pub(crate) fn fov_effects_tooltip(language: &ClientLanguage) -> WidgetTooltip {
    WidgetTooltip {
        widget: FOV_EFFECTS,
        text: vec![Span::new(
            language.get("options.fovEffectScale.tooltip"),
            WHITE,
        )],
    }
}

pub(crate) fn write_option(options: &mut ClientOptions, widget: &Widget) {
    if widget.id() == FOV_EFFECTS
        && let Some(WidgetValue::Number(position)) = widget.value()
    {
        options.fov_effect_scale = (position * position) as f32;
    }
}

fn fov_effects_caption(language: &ClientLanguage, scale: f32) -> String {
    if scale == 0.0 {
        return option_caption(
            language,
            "options.generic_value",
            "options.fovEffectScale",
            language.get("options.off"),
        );
    }
    let percent = (f64::from(scale) * 100.0).trunc();
    option_caption(
        language,
        "options.percent_value",
        "options.fovEffectScale",
        &percent.to_string(),
    )
}

impl OptionScreen for AccessibilitySettingsScreen {
    const DONE: WidgetId = option_sub_screen::DONE;

    fn menu(layout: OptionLayout, extent: GuiExtent, input: GuiInput) -> Option<Menu> {
        let widgets =
            accessibility_settings_screen(extent, layout.language, layout.font, layout.options)?;
        let mut menu = Menu::new(widgets_of(extent, input, widgets)?);
        menu.tooltips = vec![fov_effects_tooltip(layout.language)];
        Some(menu)
    }

    fn write_option(options: &mut ClientOptions, widget: &Widget, _input: OptionInput) {
        write_option(options, widget);
    }

    fn open(widget: WidgetId, mut commands: Commands) -> bool {
        if widget != CONTROLS {
            return false;
        }
        commands.spawn(ControlsScreen);
        true
    }
}
