use bevy::prelude::Res;
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::ViewTarget;

use crate::gbuffer::DeferredFrame;
use crate::pipeline::DeferredPipelines;
use crate::shared_bindings::present;
use crate::{PassSlot, PassTimestamps};

pub(crate) fn present_bind_group(
    world: &TextureView,
    device: &RenderDevice,
    cache: &PipelineCache,
) -> BindGroup {
    device.create_bind_group(
        "present",
        &cache.get_bind_group_layout(&present::layout()),
        &present::entries(present::Entries { world }),
    )
}

pub(crate) fn present(
    view: ViewQuery<&ViewTarget>,
    frame: Option<Res<DeferredFrame>>,
    pipelines: Res<DeferredPipelines>,
    cache: Res<PipelineCache>,
    timestamps: Res<PassTimestamps>,
    mut ctx: RenderContext,
) {
    let Some(frame) = frame.as_deref() else {
        return;
    };
    let Some(pipeline) = pipelines
        .present
        .and_then(|id| cache.get_render_pipeline(id))
    else {
        return;
    };
    let target = view.into_inner();
    let color_attachments = [Some(target.get_color_attachment())];
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("present"),
        color_attachments: &color_attachments,
        depth_stencil_attachment: None,
        timestamp_writes: timestamps.render(PassSlot::Present),
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_render_pipeline(pipeline);
    pass.set_bind_group(0, &frame.present, &[]);
    pass.draw(0..3, 0..1);
}
