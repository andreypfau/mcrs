use crate::bounds::{Bounds, node_bounds};
use crate::cell_emitter::CellEmitter;
use crate::cell_frame::CellFrame;
use crate::cell_geometry::CellGeometry;
use crate::cell_group::FlagSlot;
use crate::cell_plan::{Step, plan_cell};
use crate::jit_code::{JitCode, OptLevel, jit_module};
use crate::lane_emitter::LANES;
use crate::node::noise::NoiseFunctionParams;
use crate::node_graph::{NodeGraph, Variation};
use crate::octave_kernel::{OctaveRecord, Y_ROW_WORDS};
use crate::program::{Node, NodeId};
use crate::skip_guard::SkipGuard;
use crate::y_octave_table::{YOctave, y_octave_table};
use cranelift_codegen::ir::types::I64;
use cranelift_codegen::ir::{AbiParam, Value};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{Linkage, Module};
use mcrs_minecraft_noise::gradient::GradientNoise;
use mcrs_minecraft_noise::interval::Interval;
use mcrs_minecraft_noise::perlin::SmearedPerlinNoise;
use mcrs_minecraft_noise::stack::{NoiseStack, Octave};
use std::collections::HashMap;
use std::ptr;

pub(crate) type ColumnFn = unsafe extern "C" fn(*const CellFrame);

const PERM_STRIDE: usize = 512;
const NOISE_OFFSET_BYTES: usize = 24;

pub(crate) struct InputLayout {
    pub(crate) constants: HashMap<NodeId, f32>,
    pub(crate) vertical: HashMap<NodeId, usize>,
    pub(crate) horizontal: HashMap<NodeId, usize>,
}

pub(crate) struct LoweredCell {
    pub(crate) code: JitCode<ColumnFn>,
    pub(crate) perms: Vec<u8>,
    pub(crate) offsets: Vec<f64>,
    pub(crate) records: Vec<u64>,
    pub(crate) y_octaves: Vec<u32>,
    pub(crate) scratch_len: usize,
    pub(crate) padded_rows: usize,
}

#[derive(Clone, Copy)]
enum Source {
    Constant(f32),
    Vertical(usize),
    Horizontal(usize),
    Volume(usize),
}

struct OctaveSpec {
    noise: usize,
    y_index: usize,
    frequency_xz: f64,
    frequency_y: f64,
    amplitude: f32,
    fudge: f64,
}

pub(crate) struct CellLowering<'g, 'a> {
    graph: &'g NodeGraph<'a>,
    geometry: CellGeometry,
    padded_rows: usize,
    perms: Vec<u8>,
    offsets: Vec<f64>,
    noise_index: HashMap<*const GradientNoise, usize>,
    constants: HashMap<NodeId, f32>,
    vertical: HashMap<NodeId, usize>,
    horizontal: HashMap<NodeId, usize>,
    slots: HashMap<NodeId, usize>,
    bounds: Vec<Interval>,
    y_octaves: Vec<YOctave>,
    blended_slots: usize,
    plan_masks: usize,
    blended_count: usize,
    records: Vec<u64>,
}

impl<'g, 'a> CellLowering<'g, 'a> {
    pub(crate) fn new(
        graph: &'g NodeGraph<'a>,
        geometry: CellGeometry,
        layout: &InputLayout,
    ) -> Option<Self> {
        let rows = usize::try_from(geometry.rows).ok()?;
        let padded_rows = rows.div_ceil(LANES) * LANES;
        let program = graph.program();
        let mut bounds = vec![Interval::INFINITE; program.len()];
        for id in graph.nodes() {
            let range = node_bounds(graph.node(id), Bounds::Declared, |input| {
                bounds
                    .get(input as usize)
                    .copied()
                    .unwrap_or(Interval::INFINITE)
            });
            *bounds.get_mut(id as usize)? = range.unwrap_or(Interval::INFINITE);
        }
        let mut vertical = HashMap::new();
        let mut horizontal = HashMap::new();
        let mut slots = HashMap::new();
        let mut blended_slots = 0;
        for id in graph.nodes() {
            let node = graph.node(id);
            if matches!(node, Node::Interpolated { .. }) {
                continue;
            }
            match graph.variation(id) {
                Variation::Constant => {}
                Variation::Vertical => {
                    vertical.insert(id, *layout.vertical.get(&id)?);
                }
                Variation::Horizontal => {
                    if let Some(&slot) = layout.horizontal.get(&id) {
                        horizontal.insert(id, slot);
                    }
                }
                Variation::Volume => {
                    slots.insert(id, slots.len());
                    if matches!(node, Node::OldBlendedNoise(_)) {
                        blended_slots += 2;
                    }
                }
            }
        }
        Some(Self {
            graph,
            geometry,
            padded_rows,
            perms: Vec::new(),
            offsets: Vec::new(),
            noise_index: HashMap::new(),
            constants: layout.constants.clone(),
            vertical,
            horizontal,
            slots,
            bounds,
            y_octaves: Vec::new(),
            blended_slots,
            plan_masks: 0,
            blended_count: 0,
            records: Vec::new(),
        })
    }

    pub(crate) fn compile(mut self, target: NodeId) -> Option<LoweredCell> {
        let mut module = jit_module(OptLevel::None)?;
        let target_config = module.target_config();
        let mut context = module.make_context();
        let mut builder_context = FunctionBuilderContext::new();
        let mut octave_signature = module.make_signature();
        octave_signature
            .params
            .extend([AbiParam::new(I64), AbiParam::new(I64)]);
        let octave_id = module
            .declare_function("octave", Linkage::Local, &octave_signature)
            .ok()?;
        let octave_call = module.declare_func_in_func(octave_id, &mut context.func);
        let padded_rows = i64::try_from(self.padded_rows).ok()?;
        context.func.signature.params.push(AbiParam::new(I64));
        let builder = FunctionBuilder::new(&mut context.func, &mut builder_context);
        let mut emitter = CellEmitter::begin(builder, padded_rows, Some(octave_call))?;
        self.emit_column(&mut emitter, target)?;
        emitter.finish(target_config);
        let column_id = module
            .declare_function("column", Linkage::Export, &context.func.signature)
            .ok()?;
        module.define_function(column_id, &mut context).ok()?;
        module.clear_context(&mut context);
        context.func.signature = octave_signature;
        let builder = FunctionBuilder::new(&mut context.func, &mut builder_context);
        let mut emitter = CellEmitter::begin(builder, padded_rows, None)?;
        emitter.shared_octave()?;
        emitter.finish(target_config);
        module.define_function(octave_id, &mut context).ok()?;
        module.clear_context(&mut context);
        // SAFETY: `column_id` was declared above with one pointer parameter and no result, which is
        // the signature of `ColumnFn`.
        let code = unsafe { JitCode::<ColumnFn>::finalize(module, column_id) }?;
        let groups = self.padded_rows / LANES;
        let lowered_slots = self.slots.len() + self.blended_slots;
        let masks = self.plan_masks + self.blended_slots;
        let y_octaves = y_octave_table(
            &self.y_octaves,
            &self.offsets,
            self.geometry,
            self.padded_rows,
        )?;
        Some(LoweredCell {
            code,
            perms: self.perms,
            offsets: self.offsets,
            records: self.records,
            y_octaves,
            scratch_len: lowered_slots * self.padded_rows + masks * groups,
            padded_rows: self.padded_rows,
        })
    }

    fn mask_offset(&self, mask: usize) -> Option<i64> {
        let groups = self.padded_rows / LANES;
        let base = (self.slots.len() + self.blended_slots) * self.padded_rows * 4;
        i64::try_from(base + mask * groups * 4).ok()
    }

    fn source(&self, id: NodeId) -> Option<Source> {
        let id = self.graph.resolve(id);
        if let Some(&value) = self.constants.get(&id) {
            return Some(Source::Constant(value));
        }
        if let Some(&slot) = self.vertical.get(&id) {
            return Some(Source::Vertical(slot));
        }
        if let Some(&slot) = self.horizontal.get(&id) {
            return Some(Source::Horizontal(slot));
        }
        self.slots.get(&id).map(|&slot| Source::Volume(slot))
    }

    fn read(
        emitter: &mut CellEmitter<'_>,
        source: Source,
        row: Value,
        y_inputs: Value,
    ) -> Option<Value> {
        match source {
            Source::Constant(value) => Some(emitter.constant(value)),
            Source::Horizontal(slot) => emitter.xz_value(slot),
            Source::Vertical(slot) => emitter.load_row(y_inputs, slot, row),
            Source::Volume(slot) => emitter.load_slot(slot, row),
        }
    }

    fn emit_column(&mut self, emitter: &mut CellEmitter<'_>, target: NodeId) -> Option<()> {
        let y_inputs = emitter.load_pointer(CellFrame::Y_INPUTS);
        let plan = plan_cell(self.graph, &self.slots, &self.bounds);
        self.plan_masks = plan.masks;
        for &step in &plan.steps {
            match step {
                Step::Need { mask, node, guard } => {
                    let skip = *plan.guards.get(&node)?;
                    let outer = match guard {
                        Some(guard) => Some(self.mask_offset(guard)?),
                        None => None,
                    };
                    let offset = self.mask_offset(mask)?;
                    self.emit_need(emitter, skip, offset, outer, y_inputs)?;
                }
                Step::Mask {
                    mask,
                    choice,
                    arm,
                    guard,
                } => {
                    let outer = match guard {
                        Some(guard) => Some(self.mask_offset(guard)?),
                        None => None,
                    };
                    let offset = self.mask_offset(mask)?;
                    self.emit_mask(emitter, choice, arm, offset, outer, y_inputs)?;
                }
                Step::Node { node, guard } => {
                    let guard = match guard {
                        Some(guard) => Some(self.mask_offset(guard)?),
                        None => None,
                    };
                    let skip = plan.guards.get(&node).copied();
                    self.emit_node(emitter, node, guard, skip, y_inputs)?;
                }
            }
        }
        self.emit_output(emitter, target)
    }

    fn emit_need(
        &self,
        emitter: &mut CellEmitter<'_>,
        skip: SkipGuard,
        offset: i64,
        outer: Option<i64>,
        y_inputs: Value,
    ) -> Option<()> {
        let source = self.source(skip.cheap)?;
        emitter.for_columns(&mut |emitter| {
            emitter.guarded_loop(None, &mut |emitter, group| {
                let row = emitter.group_row(group);
                let cheap = Self::read(emitter, source, row, y_inputs)?;
                emitter.need_flag(skip, cheap, group, FlagSlot { offset, outer })
            })
        })
    }

    fn emit_mask(
        &self,
        emitter: &mut CellEmitter<'_>,
        choice: NodeId,
        arm: usize,
        offset: i64,
        outer: Option<i64>,
        y_inputs: Value,
    ) -> Option<()> {
        let node = self.graph.node(choice);
        let (Node::RangeChoice { input, .. } | Node::IntervalSelect { input, .. }) = node else {
            return None;
        };
        let source = self.source(*input)?;
        emitter.for_columns(&mut |emitter| {
            emitter.guarded_loop(None, &mut |emitter, group| {
                let row = emitter.group_row(group);
                let selector = Self::read(emitter, source, row, y_inputs)?;
                emitter.arm_flag(node, arm, selector, group, FlagSlot { offset, outer })
            })
        })
    }

    fn emit_node(
        &mut self,
        emitter: &mut CellEmitter<'_>,
        id: NodeId,
        guard: Option<i64>,
        skip: Option<SkipGuard>,
        y_inputs: Value,
    ) -> Option<()> {
        let slot = *self.slots.get(&id)?;
        let node = self.graph.node(id);
        match node {
            Node::Noise { params } => {
                let mut octaves = self.plain_octaves(params)?;
                self.register_y(&mut octaves);
                self.call_octaves(emitter, &octaves, slot, guard)
            }
            Node::OldBlendedNoise(blended) => {
                let mut main = self.smeared_octaves(
                    blended.main(),
                    blended.main_xz_multiplier(),
                    blended.main_y_multiplier(),
                );
                let mut low = self.smeared_octaves(
                    blended.min_limit(),
                    blended.xz_multiplier(),
                    blended.y_multiplier(),
                );
                let mut high = self.smeared_octaves(
                    blended.max_limit(),
                    blended.xz_multiplier(),
                    blended.y_multiplier(),
                );
                self.register_y(&mut main);
                self.register_y(&mut low);
                self.register_y(&mut high);
                let index = self.blended_count;
                self.blended_count += 1;
                let low_slot = self.slots.len() + 2 * index;
                let high_slot = low_slot + 1;
                let low_mask = self.mask_offset(self.plan_masks + 2 * index)?;
                let high_mask = self.mask_offset(self.plan_masks + 2 * index + 1)?;
                self.call_octaves(emitter, &main, slot, guard)?;
                emitter.for_columns(&mut |emitter| {
                    emitter.guarded_loop(None, &mut |emitter, group| {
                        emitter.blend_alpha(group, slot, [low_mask, high_mask], guard)
                    })
                })?;
                self.call_octaves(emitter, &low, low_slot, Some(low_mask))?;
                self.call_octaves(emitter, &high, high_slot, Some(high_mask))?;
                emitter.for_columns(&mut |emitter| {
                    emitter.guarded_loop(guard, &mut |emitter, group| {
                        emitter.blend_mix(group, [slot, low_slot, high_slot])
                    })
                })
            }
            _ => {
                let mut inputs = Vec::new();
                node.visit_inputs(&mut |input| inputs.push(input));
                let sources = inputs
                    .into_iter()
                    .map(|input| self.source(input))
                    .collect::<Option<Vec<Source>>>()?;
                emitter.for_columns(&mut |emitter| {
                    emitter.guarded_loop(guard, &mut |emitter, group| {
                        let row = emitter.group_row(group);
                        let values = sources
                            .iter()
                            .map(|&source| Self::read(emitter, source, row, y_inputs))
                            .collect::<Option<Vec<Value>>>()?;
                        let value = emitter.pointwise_row(node, &values, skip)?;
                        emitter.store_slot(value, slot, row)
                    })
                })
            }
        }
    }

    fn emit_output(&self, emitter: &mut CellEmitter<'_>, target: NodeId) -> Option<()> {
        let slot = *self.slots.get(&self.graph.resolve(target))?;
        let out = emitter.load_pointer(CellFrame::OUT);
        emitter.for_columns(&mut |emitter| {
            emitter.guarded_loop(None, &mut |emitter, group| {
                emitter.store_output(out, slot, group)
            })
        })
    }

    fn noise_of(&mut self, noise: &GradientNoise) -> usize {
        let key = ptr::from_ref(noise);
        if let Some(&index) = self.noise_index.get(&key) {
            return index;
        }
        let index = self.offsets.len() / 3;
        self.perms.extend_from_slice(noise.perms());
        self.perms.extend_from_slice(noise.perms());
        self.offsets
            .extend_from_slice(&[noise.offset_x, noise.offset_y, noise.offset_z]);
        self.noise_index.insert(key, index);
        index
    }

    fn plain_octaves(&mut self, params: &NoiseFunctionParams) -> Option<Vec<OctaveSpec>> {
        let (xz_scale, y_scale) = (params.xz_scale(), params.y_scale());
        let graph = self.graph;
        graph
            .program()
            .sampler(params.sampler())?
            .layers()
            .iter()
            .map(|layer| {
                let Octave::Perlin(perlin) = layer.noise() else {
                    return None;
                };
                Some(OctaveSpec {
                    noise: self.noise_of(perlin.gradient()),
                    y_index: 0,
                    frequency_xz: xz_scale * layer.frequency(),
                    frequency_y: y_scale * layer.frequency(),
                    amplitude: layer.amplitude(),
                    fudge: 0.0,
                })
            })
            .collect()
    }

    fn smeared_octaves(
        &mut self,
        stack: &NoiseStack<SmearedPerlinNoise>,
        xz_multiplier: f64,
        y_multiplier: f64,
    ) -> Vec<OctaveSpec> {
        stack
            .layers()
            .iter()
            .map(|layer| OctaveSpec {
                noise: self.noise_of(layer.noise().gradient()),
                y_index: 0,
                frequency_xz: xz_multiplier * layer.frequency(),
                frequency_y: y_multiplier * layer.frequency(),
                amplitude: layer.amplitude(),
                fudge: layer.noise().fudge_y_scale(),
            })
            .collect()
    }

    fn register_y(&mut self, octaves: &mut [OctaveSpec]) {
        for octave in octaves {
            octave.y_index = self.y_octaves.len();
            self.y_octaves.push(YOctave {
                noise: octave.noise,
                frequency: octave.frequency_y,
                fudge: octave.fudge,
            });
        }
    }

    fn call_octaves(
        &mut self,
        emitter: &mut CellEmitter<'_>,
        octaves: &[OctaveSpec],
        slot: usize,
        guard: Option<i64>,
    ) -> Option<()> {
        for (index, octave) in octaves.iter().enumerate() {
            let record = OctaveRecord {
                frequency: octave.frequency_xz,
                perm_offset: octave.noise * PERM_STRIDE,
                y_offset: octave.y_index * Y_ROW_WORDS * 4 * self.padded_rows,
                amplitude: octave.amplitude,
                first: index == 0,
                slot_offset: slot * self.padded_rows * 4,
                guard,
                noise_offset: octave.noise * NOISE_OFFSET_BYTES,
            };
            let offset = self.records.len() * 8;
            self.records.extend(record.words()?);
            emitter.call_octave(offset)?;
        }
        Some(())
    }
}
