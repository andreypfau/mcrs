use crate::cell_frame::CellFrame;
use crate::cell_geometry::CellGeometry;
use crate::cell_lowering::{CellLowering, InputLayout, LoweredCell};
use crate::jit_scratch::JitScratch;
use crate::lane_emitter::{GRADIENTS, LANES};
use crate::node_graph::{NodeGraph, Variation, resolve};
use crate::program::{Node, NodeId, Program, Workspace};
use core::num::NonZeroUsize;
use glam::IVec3;
use mcrs_minecraft_noise::sample_grid::SampleGrid;
use std::collections::HashMap;

struct CellKernel {
    lowered: LoweredCell,
    y_inputs: Vec<f32>,
}

pub(crate) struct CellJit {
    kernels: Vec<CellKernel>,
    xz_count: usize,
    geometry: CellGeometry,
}

impl CellJit {
    pub(crate) fn xz_nodes(program: &Program, targets: &[NodeId]) -> Vec<NodeId> {
        let mut nodes = Vec::new();
        for &target in targets {
            let graph = NodeGraph::new(program, target);
            for id in graph.nodes() {
                if graph.variation(id) != Variation::Volume {
                    continue;
                }
                graph.node(id).visit_inputs(&mut |input| {
                    let input = resolve(program, input);
                    if graph.variation(input) == Variation::Horizontal
                        && !matches!(program.node(input), Node::Interpolated { .. })
                        && !nodes.contains(&input)
                    {
                        nodes.push(input);
                    }
                });
            }
        }
        nodes
    }

    pub(crate) fn compile(
        program: &Program,
        targets: &[NodeId],
        xz_nodes: &[NodeId],
        geometry: CellGeometry,
    ) -> Option<Self> {
        if !crate::FAST_PROFILE {
            return None;
        }
        let horizontal: HashMap<NodeId, usize> = xz_nodes
            .iter()
            .enumerate()
            .map(|(slot, &id)| (id, slot))
            .collect();
        let mut kernels = Vec::with_capacity(targets.len());
        for &target in targets {
            let graph = NodeGraph::new(program, target);
            if graph.variation(resolve(program, target)) != Variation::Volume {
                return None;
            }
            let layout = input_layout(&graph, horizontal.clone(), geometry);
            let lowered = CellLowering::new(&graph, geometry, &layout)?.compile(target)?;
            let y_inputs = vertical_inputs(&graph, &layout, geometry, lowered.padded_rows)?;
            kernels.push(CellKernel { lowered, y_inputs });
        }
        Some(Self {
            kernels,
            xz_count: xz_nodes.len(),
            geometry,
        })
    }

    pub(crate) fn serves(&self, volume: &SampleGrid) -> bool {
        self.first_row(volume).is_some()
    }

    fn first_row(&self, volume: &SampleGrid) -> Option<usize> {
        let size = volume.size();
        let min = volume.min_block();
        let geometry = self.geometry;
        let above = min.y - geometry.min_y;
        let aligned = volume.step_block() == geometry.step()
            && size.cmpgt(IVec3::ZERO).all()
            && above >= 0
            && above % geometry.cell_y == 0;
        if !aligned {
            return None;
        }
        let first_row = usize::try_from(above / geometry.cell_y).ok()?;
        let end_row = first_row.checked_add(usize::try_from(size.y).ok()?)?;
        self.kernels
            .iter()
            .all(|kernel| end_row <= kernel.lowered.padded_rows)
            .then_some(first_row)
    }

    pub(crate) fn fill(
        &self,
        scratch: &mut JitScratch,
        volume: &SampleGrid,
        out: &mut [f32],
    ) -> bool {
        self.try_fill(scratch, volume, out).is_some()
    }

    fn try_fill(
        &self,
        scratch: &mut JitScratch,
        volume: &SampleGrid,
        out: &mut [f32],
    ) -> Option<()> {
        let first_row = self.first_row(volume)?;
        let size = volume.size();
        let rows = usize::try_from(size.y).ok()?;
        let width = usize::try_from(size.x).ok()?;
        let columns = width.checked_mul(usize::try_from(size.z).ok()?)?;
        let count = NonZeroUsize::new(volume.len())?;
        if out.len() != self.kernels.len().checked_mul(count.get())? {
            return None;
        }
        scratch.place_columns(volume, self.geometry);
        let first_group = first_row / LANES;
        let end_group = (first_row + rows).div_ceil(LANES);
        for (kernel, out) in self.kernels.iter().zip(out.chunks_exact_mut(count.get())) {
            let lowered = &kernel.lowered;
            let padded_rows = lowered.padded_rows;
            let buffers = scratch.buffers(lowered.scratch_len * columns, padded_rows * columns);
            if buffers.xz_inputs.len() < self.xz_count * columns {
                return None;
            }
            let frame = CellFrame {
                perms: lowered.perms.as_ptr(),
                offsets: lowered.offsets.as_ptr(),
                gradients: GRADIENTS.as_ptr(),
                y_inputs: kernel.y_inputs.as_ptr(),
                xz_inputs: buffers.xz_inputs.as_ptr(),
                scratch: buffers.scratch.as_mut_ptr(),
                out: buffers.out.as_mut_ptr(),
                y_octaves: lowered.y_octaves.as_ptr(),
                columns: i64::try_from(columns).ok()?,
                first_group: i64::try_from(first_group).ok()?,
                end_group: i64::try_from(end_group).ok()?,
                column_xz: buffers.column_xz.as_ptr(),
                pitch: i64::try_from(lowered.scratch_len * 4).ok()?,
                octaves: lowered.records.as_ptr(),
            };
            // SAFETY: the kernel visits columns `0..columns` and row groups
            // `first_group..end_group`, which `first_row` keeps inside `padded_rows`. Column `c`
            // reads its slot of each of the `xz_count` planes of `xz` and two values of
            // `column_xz`, works in `scratch_len` floats of `scratch` at `c * scratch_len`, and
            // writes `padded_rows` floats of `out` at `c * padded_rows`; `buffers` holds at least
            // that much of each. The tables the frame names are owned by `kernel` and outlive
            // the call, and `scratch` and `out` are exclusive borrows no other pointer aliases.
            unsafe { (lowered.code.entry())(&frame) };
            for z in 0..size.z {
                for x in 0..size.x {
                    let column = usize::try_from(x + z * size.x).ok()?;
                    let from = column * padded_rows + first_row;
                    let to = volume.index_unchecked(x, 0, z);
                    let source = buffers.out.get(from..from + rows)?;
                    out.get_mut(to..to + rows)?.copy_from_slice(source);
                }
            }
        }
        Some(())
    }
}

fn input_layout(
    graph: &NodeGraph<'_>,
    horizontal: HashMap<NodeId, usize>,
    geometry: CellGeometry,
) -> InputLayout {
    let mut constants = HashMap::new();
    let mut vertical = HashMap::new();
    let mut constant_ids = Vec::new();
    for id in graph.nodes() {
        match graph.variation(id) {
            Variation::Constant => constant_ids.push(id),
            Variation::Vertical => {
                vertical.insert(id, vertical.len());
            }
            Variation::Horizontal | Variation::Volume => {}
        }
    }
    if !constant_ids.is_empty() {
        let point = SampleGrid::point(IVec3::new(0, geometry.min_y, 0));
        let program = graph.program().with_roots(constant_ids.clone());
        let mut ws = Workspace::new();
        for id in constant_ids {
            let mut value = [0.0f32];
            program.fill_node(&mut ws, &point, id, &mut value);
            let [value] = value;
            constants.insert(id, value);
        }
    }
    InputLayout {
        constants,
        vertical,
        horizontal,
    }
}

fn vertical_inputs(
    graph: &NodeGraph<'_>,
    layout: &InputLayout,
    geometry: CellGeometry,
    padded_rows: usize,
) -> Option<Vec<f32>> {
    let mut table = vec![0.0f32; layout.vertical.len() * padded_rows];
    let grid = SampleGrid::new(
        IVec3::new(1, i32::try_from(padded_rows).ok()?, 1),
        IVec3::new(0, geometry.min_y, 0),
        geometry.step(),
    );
    let program = graph
        .program()
        .with_roots(layout.vertical.keys().copied().collect());
    let mut ws = Workspace::new();
    for (&id, &slot) in &layout.vertical {
        let row = table.get_mut(slot * padded_rows..(slot + 1) * padded_rows)?;
        program.fill_node(&mut ws, &grid, id, row);
    }
    Some(table)
}
