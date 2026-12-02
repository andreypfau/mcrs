use bevy::prelude::*;
use mcrs_minecraft_client_options::ClientOptions;
use mcrs_minecraft_client_widget::{GuiExtent, GuiInput, KeyModifiers, Widget, WidgetId};

use crate::menu::Menu;
use mcrs_minecraft_font::{ClientLanguage, Font};

#[derive(Clone, Copy)]
pub(crate) struct OptionLayout<'a> {
    pub(crate) language: &'a ClientLanguage,
    pub(crate) font: &'a Font,
    pub(crate) options: &'a ClientOptions,
    pub(crate) max_gui_scale: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct OptionInput {
    pub(crate) max_gui_scale: u32,
    pub(crate) modifiers: KeyModifiers,
}

pub(crate) trait OptionScreen: Component {
    const DONE: WidgetId;

    fn menu(layout: OptionLayout, extent: GuiExtent, input: GuiInput) -> Option<Menu>;

    fn write_option(_options: &mut ClientOptions, _widget: &Widget, _input: OptionInput) {}

    fn open(_widget: WidgetId, _commands: Commands) -> bool {
        false
    }
}
