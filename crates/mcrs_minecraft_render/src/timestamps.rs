use bevy::prelude::*;
use wgpu::{ComputePassTimestampWrites, QuerySet, RenderPassTimestampWrites};

#[derive(Clone, Copy)]
pub enum PassSlot {
    Cull,
    Hiz,
    CullSecond,
    CullSections,
    CullBlended,
    CullQuads,
    CullQuadsSecond,
    EntityScatter,
    EntityCull,
    EntityPose,
    EntityExpand,
    Sky,
    CloudImage,
    Gbuffer,
    GbufferSecond,
    Lighting,
    Forward,
    EntityGbuffer,
    NameTags,
    WorldText,
    Gui,
    Present,
    LightColour,
}

impl PassSlot {
    pub const ALL: [Self; 23] = [
        Self::Cull,
        Self::Hiz,
        Self::CullSecond,
        Self::CullSections,
        Self::CullBlended,
        Self::CullQuads,
        Self::CullQuadsSecond,
        Self::EntityScatter,
        Self::EntityCull,
        Self::EntityPose,
        Self::EntityExpand,
        Self::Sky,
        Self::CloudImage,
        Self::Gbuffer,
        Self::GbufferSecond,
        Self::Lighting,
        Self::Forward,
        Self::EntityGbuffer,
        Self::NameTags,
        Self::WorldText,
        Self::Gui,
        Self::Present,
        Self::LightColour,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Cull => "cull",
            Self::Hiz => "hiz",
            Self::CullSecond => "cull second",
            Self::CullSections => "cull sections",
            Self::CullBlended => "cull blended",
            Self::CullQuads => "cull quads",
            Self::CullQuadsSecond => "cull quads second",
            Self::EntityScatter => "entity scatter",
            Self::EntityCull => "entity cull",
            Self::EntityPose => "entity pose",
            Self::EntityExpand => "entity expand",
            Self::Sky => "sky",
            Self::CloudImage => "cloud image",
            Self::Gbuffer => "gbuffer",
            Self::GbufferSecond => "gbuffer second",
            Self::Lighting => "lighting",
            Self::Forward => "forward",
            Self::EntityGbuffer => "entity gbuffer",
            Self::NameTags => "name tags",
            Self::WorldText => "world text",
            Self::Gui => "gui",
            Self::Present => "present",
            Self::LightColour => "light colour",
        }
    }
}

#[derive(Resource, Default)]
pub struct PassTimestamps {
    pub queries: Option<(QuerySet, u32)>,
}

impl PassTimestamps {
    pub fn compute(&self, slot: PassSlot) -> Option<ComputePassTimestampWrites<'_>> {
        let (query_set, first) = self.queries.as_ref()?;
        let begin = first + 2 * slot as u32;
        Some(ComputePassTimestampWrites {
            query_set,
            beginning_of_pass_write_index: Some(begin),
            end_of_pass_write_index: Some(begin + 1),
        })
    }

    pub fn render(&self, slot: PassSlot) -> Option<RenderPassTimestampWrites<'_>> {
        let (query_set, first) = self.queries.as_ref()?;
        let begin = first + 2 * slot as u32;
        Some(RenderPassTimestampWrites {
            query_set,
            beginning_of_pass_write_index: Some(begin),
            end_of_pass_write_index: Some(begin + 1),
        })
    }
}
