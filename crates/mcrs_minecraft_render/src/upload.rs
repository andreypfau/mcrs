use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use bevy::ecs::system::SystemParam;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use wgpu::util::StagingBelt;

use mcrs_minecraft_mesh::pack::{FACE_WORDS, QUAD_WORDS};
use mcrs_minecraft_mesh::{Draw, Group};

use super::arenas::Arenas;
use super::stats::FrameCounts;
use super::terrain::Terrain;
use super::texture::stage_tint_square;
use super::words::{Staged, TexelStaging, Words};
use super::{SectionDesc, SpriteUpload, TerrainBudget};

pub enum Upload {
    Tints {
        origin: [u32; 2],
        size: u32,
        data: Vec<u8>,
    },
    Sprites(SpriteUpload),
    Geometry(Placement),
}

#[derive(Default)]
pub struct Placement {
    pub quads: (u64, Vec<[u32; QUAD_WORDS]>),
    pub vertices: (u64, Vec<u32>),
    pub faces: (u64, Vec<[u32; FACE_WORDS]>),
    pub sections: (u64, Vec<SectionDesc>),
    pub groups: Vec<(u64, Vec<Group>)>,
    pub draws: Option<Vec<Draw>>,
}

impl Upload {
    fn bytes(&self) -> usize {
        match self {
            Self::Tints { data, .. } => data.len(),
            Self::Sprites(upload) => {
                let texels: usize = upload
                    .atlases
                    .iter()
                    .flat_map(|atlas| &atlas.mips)
                    .map(Vec::len)
                    .sum();
                texels
                    + size_of_val(upload.table.as_slice())
                    + size_of_val(upload.animations.as_slice())
            }
            Self::Geometry(placement) => placement.bytes(),
        }
    }
}

#[derive(Default)]
struct Queue {
    entries: VecDeque<Upload>,
    bytes: usize,
}

#[derive(Resource, Clone, Default)]
pub struct Uploads(Arc<Mutex<Queue>>);

impl Uploads {
    pub fn push(&self, upload: Upload) {
        let mut queue = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        queue.bytes = queue.bytes.saturating_add(upload.bytes());
        queue.entries.push_back(upload);
    }

    pub fn pop(&self) -> Option<Upload> {
        let mut queue = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let upload = queue.entries.pop_front()?;
        queue.bytes = queue.bytes.saturating_sub(upload.bytes());
        Some(upload)
    }

    pub fn waiting(&self) -> usize {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .len()
    }

    #[must_use]
    pub fn waiting_bytes(&self) -> usize {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).bytes
    }
}

#[derive(Resource)]
pub(super) struct Staging {
    belt: StagingBelt,
    texels: TexelStaging,
}

impl Staging {
    pub fn new(device: &RenderDevice, upload: usize) -> Self {
        Self {
            belt: StagingBelt::new(device.wgpu_device().clone(), upload as u64),
            texels: TexelStaging::default(),
        }
    }
}

pub(super) fn recall_staging(If(mut staging): If<ResMut<Staging>>) {
    staging.belt.recall();
}

pub(super) struct Pending {
    placement: Placement,
    part: usize,
    done: usize,
}

impl Placement {
    fn bytes(&self) -> usize {
        let groups: usize = self
            .groups
            .iter()
            .map(|(_, records)| size_of_val(records.as_slice()))
            .sum();
        size_of_val(self.quads.1.as_slice())
            + size_of_val(self.vertices.1.as_slice())
            + size_of_val(self.faces.1.as_slice())
            + size_of_val(self.sections.1.as_slice())
            + groups
    }

    fn parts<'a>(&'a self, arenas: &'a Arenas) -> Vec<(&'a Words, u64, &'a [u8])> {
        let mut parts = vec![
            (
                &arenas.quads.words,
                self.quads.0,
                bytemuck::cast_slice(&self.quads.1),
            ),
            (
                &arenas.vertices.words,
                self.vertices.0,
                bytemuck::cast_slice(&self.vertices.1),
            ),
            (
                &arenas.faces.words,
                self.faces.0,
                bytemuck::cast_slice(&self.faces.1),
            ),
            (
                &arenas.sections,
                self.sections.0,
                bytemuck::cast_slice(&self.sections.1),
            ),
        ];
        parts.extend(self.groups.iter().map(|(offset, records)| {
            (
                &arenas.groups.words,
                *offset,
                bytemuck::cast_slice::<_, u8>(records),
            )
        }));
        parts
    }
}

#[derive(SystemParam)]
pub(super) struct UploadParams<'w> {
    pub terrain: Option<ResMut<'w, Terrain>>,
    staging: Option<ResMut<'w, Staging>>,
    uploads: Res<'w, Uploads>,
    device: Res<'w, RenderDevice>,
    queue: Res<'w, RenderQueue>,
    pipeline_cache: Res<'w, PipelineCache>,
    counts: Res<'w, FrameCounts>,
    budget: Res<'w, TerrainBudget>,
}

#[expect(
    clippy::too_many_lines,
    reason = "one loop resumes a half-copied geometry upload"
)]
pub(super) fn apply_uploads(params: &mut UploadParams, encoder: &mut CommandEncoder) {
    let UploadParams {
        terrain,
        staging,
        uploads,
        device,
        queue,
        pipeline_cache,
        counts,
        budget,
    } = params;
    let (Some(terrain), Some(staging)) = (terrain.as_mut(), staging) else {
        return;
    };
    let terrain = terrain.as_mut();
    let Staging { belt, texels } = staging.as_mut();
    texels.reset();
    let mut staged = Staged {
        encoder,
        belt,
        texels,
        device,
    };
    let limit = budget.upload;
    let deadline = Instant::now().checked_add(budget.upload_time);
    let late = || deadline.is_some_and(|deadline| Instant::now() >= deadline);
    let mut budget = limit;

    while budget > 0 && !late() {
        let mut pending = match terrain.arenas.pending.take() {
            Some(pending) => pending,
            None => match uploads.pop() {
                None => break,
                Some(Upload::Tints { origin, size, data }) => {
                    let _writing = info_span!("upload tints").entered();
                    stage_tint_square(&terrain.sprites.tints, origin, size, &data, &mut staged);
                    budget = budget.saturating_sub(data.len());
                    continue;
                }
                Some(Upload::Sprites(upload)) => {
                    let _adding = info_span!("upload sprites").entered();
                    let (spent, rebound) = terrain.sprites.update(&upload, device, &mut staged);
                    if rebound {
                        terrain.rebuild_draw(device, pipeline_cache);
                    }
                    budget = budget.saturating_sub(spent);
                    continue;
                }
                Some(Upload::Geometry(placement)) => {
                    let grown = terrain.arenas.fit(&placement, device, staged.encoder);
                    if grown.geometry {
                        terrain.rebuild_draw(device, pipeline_cache);
                    }
                    if let Some(cull) = &mut terrain.cull {
                        if grown.groups {
                            let groups = terrain.arenas.group_slots();
                            cull.fit_groups(groups, device, staged.encoder);
                        }
                        if grown.groups || grown.geometry {
                            cull.rebind(&terrain.arenas, device, pipeline_cache);
                        }
                    }
                    Pending {
                        placement,
                        part: 0,
                        done: 0,
                    }
                }
            },
        };
        let parts = pending.placement.parts(&terrain.arenas);
        let copying = info_span!("upload copy").entered();
        while budget > 0
            && let Some(&(words, offset, data)) = parts.get(pending.part)
        {
            if data.is_empty() {
                pending.part += 1;
                pending.done = 0;
                continue;
            }
            let left = data.len() - pending.done;
            let mut take = left.min(budget);
            if take < left {
                take -= take % COPY_BUFFER_ALIGNMENT as usize;
                if take == 0 {
                    break;
                }
            }
            let Some(chunk) = data.get(pending.done..pending.done + take) else {
                break;
            };
            words.stage(offset + pending.done as u64, chunk, &mut staged);
            budget = budget.saturating_sub(take);
            pending.done += take;
            if pending.done == data.len() {
                pending.part += 1;
                pending.done = 0;
            }
            if late() {
                break;
            }
        }
        drop(copying);
        if pending.part < parts.len() {
            terrain.arenas.pending = Some(pending);
            break;
        }
        if let Some(draws) = pending.placement.draws
            && let Err(kind) = terrain.list.set_draws(draws)
        {
            error!(
                ?kind,
                "ignored draw list with duplicate DrawKind; each kind owns one args row"
            );
        }
        let _rebuilding = info_span!("upload rebuild params").entered();
        terrain.rebuild_params(device, pipeline_cache);
    }

    {
        let _finishing = info_span!("upload finish").entered();
        staged.belt.finish();
    }
    counts.upload_bytes.store(
        (limit - budget).try_into().unwrap_or(u32::MAX),
        Ordering::Relaxed,
    );
    let _flushing = info_span!("upload flush params").entered();
    terrain.list.flush(&terrain.frame.params, queue);
}
