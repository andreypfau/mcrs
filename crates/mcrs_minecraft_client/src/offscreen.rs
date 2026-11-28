use std::time::Duration;

use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use mcrs_minecraft_gui_render::GuiCamera;
use mcrs_minecraft_gui_scene::GuiFramebuffer;

use crate::camera::PlayerCamera;
use crate::config::{self, Knobs};

pub const OFFSCREEN_FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);

const EXPECTED: &str = "expected <width>x<height> in pixels, each above 0";

pub struct OffscreenPlugin {
    pub size: UVec2,
}

impl Knobs {
    pub fn offscreen(&self) -> Option<UVec2> {
        let (width, height) = self.pair("OFFSCREEN", 'x', EXPECTED)?;
        if width == 0 || height == 0 {
            return config::reject("OFFSCREEN", self.knob("OFFSCREEN")?, EXPECTED);
        }
        Some(UVec2::new(width, height))
    }
}

impl Plugin for OffscreenPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GuiFramebuffer(self.size))
            .add_systems(PostStartup, aim_at_offscreen_image);
    }
}

fn aim_at_offscreen_image(
    mut commands: Commands,
    framebuffer: Res<GuiFramebuffer>,
    camera: Single<(Entity, &mut RenderTarget), With<PlayerCamera>>,
    mut images: ResMut<Assets<Image>>,
) {
    let size = framebuffer.0;
    let (entity, mut target) = camera.into_inner();
    aim_at_image(size, &mut target, &mut images);
    commands.entity(entity).insert(GuiCamera);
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
