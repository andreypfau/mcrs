use bevy::math::UVec2;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuiFramebuffer(pub UVec2);

impl Default for GuiFramebuffer {
    fn default() -> Self {
        Self(UVec2::ONE)
    }
}

pub(crate) fn write_window_framebuffer(
    window: Single<&Window, With<PrimaryWindow>>,
    mut framebuffer: ResMut<GuiFramebuffer>,
) {
    framebuffer.set_if_neq(GuiFramebuffer(UVec2::new(
        window.physical_width().max(1),
        window.physical_height().max(1),
    )));
}
