use bevy::ecs::system::SystemParamItem;
use bevy::prelude::*;
use mcrs_minecraft_client_widget::{
    GuiExtent, GuiRect, Overflow, Widget, WidgetId, WidgetKind, text_line_extent,
};
use mcrs_minecraft_font::ClientLanguage;
use mcrs_minecraft_font::Font;
use mcrs_minecraft_gui_screen::Backdrop;
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::WorldPause;

use crate::menu_draw::MenuLayer;
use crate::widget_screen::WidgetScreen;

pub(crate) const TITLE: WidgetId = WidgetId(0);

const TITLE_TOP: i32 = 10;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[require(
    ScreenEntry,
    MenuLayer,
    Backdrop = Backdrop::None,
    WorldPause = WorldPause::Pause
)]
pub(crate) struct PauseOverlay;

pub(crate) fn pause_overlay(screen: GuiExtent, language: &ClientLanguage, font: &Font) -> Widget {
    let title = language.get("menu.paused");
    let size = text_line_extent(font.str_width(title), None);
    Widget::new(
        TITLE,
        GuiRect::new(
            screen.width / 2 - size.width / 2,
            TITLE_TOP,
            size.width,
            size.height,
        ),
        title.to_owned(),
        WidgetKind::Text {
            max_width: None,
            overflow: Overflow::Cut,
        },
    )
}

impl WidgetScreen for PauseOverlay {
    type Source = ();

    fn build_widgets(
        &self,
        extent: GuiExtent,
        language: &ClientLanguage,
        font: &Font,
        _source: &SystemParamItem<'_, '_, Self::Source>,
    ) -> Option<impl IntoIterator<Item = Widget>> {
        Some([pause_overlay(extent, language, font)])
    }
}
