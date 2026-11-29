use bevy::camera::NormalizedRenderTarget;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::view::ExtractedView;

use crate::gui_camera::GuiCamera;

#[derive(SystemParam)]
pub(crate) struct GuiViews<'w, 's> {
    views: Query<
        'w,
        's,
        (
            &'static ExtractedView,
            &'static ExtractedCamera,
            Has<GuiCamera>,
        ),
    >,
}

impl GuiViews<'_, '_> {
    pub(crate) fn view(&self) -> Option<&ExtractedView> {
        self.views
            .iter()
            .find_map(|(view, camera, marked)| carries_gui(camera, marked).then_some(view))
    }
}

pub(crate) fn carries_gui(camera: &ExtractedCamera, marked: bool) -> bool {
    match &camera.target {
        Some(NormalizedRenderTarget::Window(_)) => true,
        Some(NormalizedRenderTarget::Image(_)) => marked,
        _ => false,
    }
}
