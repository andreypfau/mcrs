use bevy::math::IVec2;
use bevy::prelude::Component;
use mcrs_minecraft_client_widget::{WidgetId, Widgets};

use mcrs_minecraft_font::Span;
use mcrs_minecraft_gui_atlas::GuiSpriteId;
use mcrs_minecraft_gui_atlas::GuiTextureId;

#[derive(Component, Debug)]
pub struct Menu {
    pub widgets: Widgets,
    pub separators: Option<MenuSeparators>,
    pub tooltips: Vec<WidgetTooltip>,
    pub hints: Vec<WidgetHint>,
    pub rows: Vec<RowContent>,
    pub icons: Vec<WidgetIcon>,
    pub images: Vec<WidgetImage>,
}

impl Menu {
    #[must_use]
    pub fn new(widgets: Widgets) -> Self {
        Self {
            widgets,
            separators: None,
            tooltips: Vec::new(),
            hints: Vec::new(),
            rows: Vec::new(),
            icons: Vec::new(),
            images: Vec::new(),
        }
    }

    pub fn rearrange(&mut self, built: Self) {
        self.widgets.set_screen(built.widgets.screen());
        for placed in built.widgets.iter() {
            self.widgets.set_rect(placed.id(), placed.rect());
            if let Some(widget) = self.widgets.get_mut(placed.id()) {
                widget.caption.clone_from(&placed.caption);
            }
        }
        self.widgets.adopt_values(&built.widgets);
        self.tooltips = built.tooltips;
        self.hints = built.hints;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuSeparators {
    pub header_height: Option<i32>,
    pub footer_height: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetTooltip {
    pub widget: WidgetId,
    pub text: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetHint {
    pub widget: WidgetId,
    pub text: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowContent {
    pub list: WidgetId,
    pub row: usize,
    pub icon: Option<GuiTextureId>,
    pub lines: Vec<RowLine>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowLine {
    pub offset: IVec2,
    pub spans: Vec<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetIcon {
    pub widget: WidgetId,
    pub sprite: GuiSpriteId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetImage {
    pub widget: WidgetId,
    pub active: GuiSpriteId,
    pub active_highlighted: GuiSpriteId,
    pub inactive: GuiSpriteId,
    pub inactive_highlighted: GuiSpriteId,
}
