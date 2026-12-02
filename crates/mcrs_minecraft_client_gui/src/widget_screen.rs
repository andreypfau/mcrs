use bevy::ecs::system::{SystemParam, SystemParamItem};
use bevy::prelude::*;
use mcrs_minecraft_client_widget::{GuiExtent, Widget};
use mcrs_minecraft_font::{ClientLanguage, Font};

pub(crate) trait WidgetScreen: Component {
    type Source: SystemParam;

    fn build_widgets(
        &self,
        extent: GuiExtent,
        language: &ClientLanguage,
        font: &Font,
        source: &SystemParamItem<'_, '_, Self::Source>,
    ) -> Option<impl IntoIterator<Item = Widget>>;
}
