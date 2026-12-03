use crate::cell_geometry::CellGeometry;
use crate::jit_code::{JitCode, OptLevel, jit_module};
use crate::jit_scratch::JitScratch;
use crate::lane_emitter::{LANES, LaneEmitter};
use crate::program::{BinaryOp, CELL_CORNERS, Node, NodeId, Program, UnaryOp, Workspace};
use cranelift_codegen::ir::types::{F32, I64};
use cranelift_codegen::ir::{AbiParam, InstBuilder, MachMemFlags, MemFlagsData, Value};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use mcrs_minecraft_noise::sample_grid::SampleGrid;
use std::collections::{HashMap, HashSet};

type BlockFn = unsafe extern "C" fn(*const f32, *mut f32);

pub(crate) struct BlockJit {
    code: JitCode<BlockFn>,
    root: NodeId,
    cells: Vec<usize>,
    geometry: CellGeometry,
}

impl BlockJit {
    pub(crate) fn compile(program: &Program, root: NodeId, geometry: CellGeometry) -> Option<Self> {
        let lanes = i32::try_from(LANES).ok()?;
        if !crate::FAST_PROFILE || geometry.cell_xz != lanes {
            return None;
        }
        let order = block_order(program, root, geometry)?;
        let mut cell_of = HashMap::new();
        let mut cells = Vec::new();
        for &id in &order {
            if let Node::Interpolated { cell, .. } = program.node(id) {
                cell_of.insert(id, cells.len());
                cells.push(*cell);
            }
        }
        let mut module = jit_module(OptLevel::Speed)?;
        let target_config = module.target_config();
        let mut context = module.make_context();
        let mut builder_context = FunctionBuilderContext::new();
        context
            .func
            .signature
            .params
            .extend([AbiParam::new(I64), AbiParam::new(I64)]);
        let mut builder = FunctionBuilder::new(&mut context.func, &mut builder_context);
        let entry = builder.create_block();
        builder.append_block_params_for_function_params(entry);
        let mut emitter = LaneEmitter::new(builder);
        emitter.enter(entry);
        let corners = emitter.param(entry, 0)?;
        let out = emitter.param(entry, 1)?;
        let kernel = BlockKernel {
            program,
            root,
            order: &order,
            cell_of: &cell_of,
            cells: cells.len(),
            geometry,
        };
        kernel.emit(&mut emitter, corners, out)?;
        emitter.finish(target_config);
        let id = module
            .declare_function("block", Linkage::Export, &context.func.signature)
            .ok()?;
        module.define_function(id, &mut context).ok()?;
        module.clear_context(&mut context);
        // SAFETY: `id` was declared above with two pointer parameters and no result, which is the
        // signature of `BlockFn`.
        let code = unsafe { JitCode::<BlockFn>::finalize(module, id) }?;
        Some(Self {
            code,
            root,
            cells,
            geometry,
        })
    }

    pub(crate) fn fill(
        &self,
        program: &Program,
        ws: &mut Workspace,
        jit: &mut JitScratch,
        volume: &SampleGrid,
        out: &mut [f32],
    ) -> bool {
        let min = volume.min_block();
        let geometry = self.geometry;
        let one_cell = volume.size() == geometry.step()
            && volume.step_block() == glam::IVec3::ONE
            && min.x.rem_euclid(geometry.cell_xz) == 0
            && min.y.rem_euclid(geometry.cell_y) == 0
            && min.z.rem_euclid(geometry.cell_xz) == 0;
        if !one_cell || out.len() != volume.len() {
            return false;
        }
        let corners = jit.corners_mut(self.cells.len() * CELL_CORNERS.len());
        if !program.cell_corners(ws, volume, self.root, &self.cells, corners) {
            return false;
        }
        // SAFETY: the kernel reads the eight corners of each lattice in `cells`, which is the
        // length of `corners`, and writes the `cell_xz * cell_y * cell_xz` floats of one cell,
        // which is the length of `out` as checked above.
        unsafe { (self.code.entry())(corners.as_ptr(), out.as_mut_ptr()) };
        true
    }
}

fn supported(node: &Node, geometry: CellGeometry) -> bool {
    match node {
        Node::Constant(_)
        | Node::Affine { .. }
        | Node::PiecewiseAffine { .. }
        | Node::Clamp { .. }
        | Node::Lerp { .. }
        | Node::RangeChoice { .. }
        | Node::IntervalSelect { .. }
        | Node::Spline { .. } => true,
        Node::Unary { op, .. } => matches!(
            op,
            UnaryOp::Abs | UnaryOp::Square | UnaryOp::Cube | UnaryOp::Negate | UnaryOp::Squeeze
        ),
        Node::Binary { op, .. } => *op != BinaryOp::Pow,
        Node::Interpolated {
            cell_xz, cell_y, ..
        } => *cell_xz == geometry.cell_xz && *cell_y == geometry.cell_y,
        _ => false,
    }
}

fn block_order(program: &Program, root: NodeId, geometry: CellGeometry) -> Option<Vec<NodeId>> {
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    let mut stack = vec![(root, false)];
    while let Some((id, inputs_done)) = stack.pop() {
        if inputs_done {
            order.push(id);
            continue;
        }
        if !seen.insert(id) {
            continue;
        }
        let node = program.node(id);
        if !supported(node, geometry) {
            return None;
        }
        stack.push((id, true));
        if !matches!(node, Node::Interpolated { .. }) {
            node.visit_inputs(&mut |input| stack.push((input, false)));
        }
    }
    Some(order)
}

struct BlockKernel<'k> {
    program: &'k Program,
    root: NodeId,
    order: &'k [NodeId],
    cell_of: &'k HashMap<NodeId, usize>,
    cells: usize,
    geometry: CellGeometry,
}

#[derive(Clone, Copy)]
struct Ramp {
    value: Value,
    step: Value,
}

impl BlockKernel<'_> {
    fn emit(&self, emitter: &mut LaneEmitter<'_>, corners: Value, out: Value) -> Option<()> {
        let flags: MemFlagsData = MachMemFlags::trusted().into();
        let cell_xz = self.geometry.cell_xz;
        let cell_y = self.geometry.cell_y;
        let inverse_xz = 1.0 / cell_xz as f32;
        let inverse_y = 1.0 / cell_y as f32;
        let along_z = [0.0, 1.0, 2.0, 3.0].map(|z: f32| emitter.ins().f32const(z * inverse_xz));
        let along_z = emitter.vector(along_z);
        let mut planes = Vec::with_capacity(self.cells);
        for cell in 0..self.cells {
            let mut corner = [corners; 8];
            for (index, slot) in corner.iter_mut().enumerate() {
                let offset = i32::try_from((cell * 8 + index) * 4).ok()?;
                let scalar = emitter.ins().load(F32, flags, corners, offset);
                *slot = emitter
                    .ins()
                    .splat(cranelift_codegen::ir::types::F32X4, scalar);
            }
            let [c0, c1, c2, c3, c4, c5, c6, c7] = corner;
            planes.push([
                emitter.lerp(along_z, c0, c1),
                emitter.lerp(along_z, c2, c3),
                emitter.lerp(along_z, c4, c5),
                emitter.lerp(along_z, c6, c7),
            ]);
        }
        let mut constants = HashMap::new();
        for &id in self.order {
            if let Node::Constant(value) = self.program.node(id) {
                constants.insert(id, emitter.splat(*value));
            }
        }
        let inverse_y = emitter.splat(inverse_y);
        let zero = emitter.splat(0.0);
        for x in 0..cell_xz {
            let along_x = emitter.splat(x as f32 * inverse_xz);
            let mut ramps: Vec<Ramp> = planes
                .iter()
                .map(|&[near_low, far_low, near_high, far_high]| {
                    let bottom = emitter.lerp(along_x, near_low, far_low);
                    let top = emitter.lerp(along_x, near_high, far_high);
                    let rise = emitter.sub(top, bottom);
                    let step = emitter.mul(rise, inverse_y);
                    Ramp {
                        value: emitter.mul_add(step, zero, bottom),
                        step,
                    }
                })
                .collect();
            for y in 0..cell_y {
                if y > 0 {
                    for ramp in &mut ramps {
                        ramp.value = emitter.add(ramp.value, ramp.step);
                    }
                }
                let result = self.emit_point(emitter, &constants, &ramps)?;
                for z in 0..cell_xz {
                    let lane = u8::try_from(z).ok()?;
                    let scalar = emitter.ins().extractlane(result, lane);
                    let offset = (y + (x + z * cell_xz) * cell_y) * 4;
                    emitter.ins().store(flags, scalar, out, offset);
                }
            }
        }
        Some(())
    }

    fn emit_point(
        &self,
        emitter: &mut LaneEmitter<'_>,
        constants: &HashMap<NodeId, Value>,
        ramps: &[Ramp],
    ) -> Option<Value> {
        let mut values = constants.clone();
        for &id in self.order {
            if values.contains_key(&id) {
                continue;
            }
            let value = if let Some(&cell) = self.cell_of.get(&id) {
                ramps.get(cell)?.value
            } else {
                let node = self.program.node(id);
                let mut inputs = Vec::new();
                node.visit_inputs(&mut |input| inputs.push(input));
                let inputs = inputs
                    .iter()
                    .map(|input| values.get(input).copied())
                    .collect::<Option<Vec<Value>>>()?;
                emitter.pointwise(node, &inputs)?
            };
            values.insert(id, value);
        }
        values.get(&self.root).copied()
    }
}
