use bevy::ecs::system::SystemParamItem;
use bevy::prelude::Component;
use mcrs_minecraft_client_widget::{
    GuiExtent, GuiRect, Overflow, Widget, WidgetId, WidgetKind, text_line_extent,
};

use mcrs_minecraft_font::ClientLanguage;
use mcrs_minecraft_font::Font;
use mcrs_minecraft_gui_screen::Backdrop;
use mcrs_minecraft_gui_screen::EscapeRule;
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::ScreenReplace;

use crate::menu_draw::MenuLayer;
use crate::widget_screen::WidgetScreen;

const TEXT: WidgetId = WidgetId(0);
const TEXT_ABOVE_CENTRE: i32 = 50;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[require(
    ScreenEntry = ScreenEntry { replace: ScreenReplace::All },
    MenuLayer,
    Backdrop = Backdrop::PanoramaOverWorld,
    EscapeRule = EscapeRule::Refuse
)]
pub(crate) struct LevelLoadingScreen;

pub(crate) fn level_loading_screen(
    screen: GuiExtent,
    language: &ClientLanguage,
    font: &Font,
) -> Widget {
    let text = language.get("multiplayer.downloadingTerrain");
    let size = text_line_extent(font.str_width(text), None);
    let at = GuiRect::new(
        screen.width / 2 - size.width / 2,
        screen.height / 2 - TEXT_ABOVE_CENTRE,
        size.width,
        size.height,
    );
    Widget::new(
        TEXT,
        at,
        text.to_owned(),
        WidgetKind::Text {
            max_width: None,
            overflow: Overflow::Cut,
        },
    )
}

impl WidgetScreen for LevelLoadingScreen {
    type Source = ();

    fn build_widgets(
        &self,
        extent: GuiExtent,
        language: &ClientLanguage,
        font: &Font,
        _source: &SystemParamItem<'_, '_, Self::Source>,
    ) -> Option<impl IntoIterator<Item = Widget>> {
        Some([level_loading_screen(extent, language, font)])
    }
}
