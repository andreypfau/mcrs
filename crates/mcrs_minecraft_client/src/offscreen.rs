use std::time::Duration;

use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::ui::IsDefaultUiCamera;
use bevy::window::PrimaryWindow;
use mcrs_minecraft_gui_render::GuiCamera;

use crate::camera::PlayerCamera;
use crate::config::{self, Knobs};

pub const OFFSCREEN_FRAME: Duration = Duration::from_millis(50);

const EXPECTED: &str = "expected <width>x<height> in pixels, each above 0";

const CAPTURE_SIZE: UVec2 = UVec2::new(1280, 720);

pub struct OffscreenPlugin;

impl Knobs {
    pub fn offscreen(&self) -> Option<UVec2> {
        if self.knob("OFFSCREEN").is_none() {
            return self.knob("CAPTURE").map(|_| CAPTURE_SIZE);
        }
        let (width, height) = self.pair("OFFSCREEN", 'x', EXPECTED)?;
        if width == 0 || height == 0 {
            return config::reject("OFFSCREEN", self.knob("OFFSCREEN")?, EXPECTED);
        }
        Some(UVec2::new(width, height))
    }
}

impl Plugin for OffscreenPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, aim_at_offscreen_image);
    }
}

fn aim_at_offscreen_image(
    mut commands: Commands,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(Entity, &mut RenderTarget), With<PlayerCamera>>,
    mut images: ResMut<Assets<Image>>,
) {
    let size = window.physical_size().max(UVec2::ONE);
    let (entity, mut target) = camera.into_inner();
    aim_at_image(size, &mut target, &mut images);
    commands
        .entity(entity)
        .insert((GuiCamera, IsDefaultUiCamera));
    info!(?size, "drawing the game off screen");
}

pub(crate) fn aim_at_image(
    size: UVec2,
    target: &mut RenderTarget,
    images: &mut Assets<Image>,
) -> Handle<Image> {
    let handle = images.add(Image::new_target_texture(
        size.x,
        size.y,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    *target = RenderTarget::Image(ImageRenderTarget {
        handle: handle.clone(),
        scale_factor: 1.0,
    });
    handle
}
