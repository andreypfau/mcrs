use crate::cell_emitter::CellEmitter;
use crate::cell_frame::CellFrame;
use crate::lane_emitter::{LANES, UniformAxis};
use crate::noise_plane::{Carry, Plane, PlaneAxes, PlaneKey};
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::{F32, F32X4, F64, I32, I32X4, I64};
use cranelift_codegen::ir::{Block, BlockArg, InstBuilder, TrapCode, Value};

pub(crate) const RECORD_WORDS: usize = 8;
const FREQUENCY: i32 = 0;
const PERM_OFFSET: i32 = 8;
const Y_OFFSET: i32 = 16;
const AMPLITUDE: i32 = 24;
const FIRST: i32 = 32;
const SLOT_OFFSET: i32 = 40;
const GUARD: i32 = 48;
const NOISE_OFFSET: i32 = 56;

pub(crate) const Y_ROW_WORDS: usize = 5;

pub(crate) struct OctaveRecord {
    pub(crate) frequency: f64,
    pub(crate) perm_offset: usize,
    pub(crate) y_offset: usize,
    pub(crate) amplitude: f32,
    pub(crate) first: bool,
    pub(crate) slot_offset: usize,
    pub(crate) guard: Option<i64>,
    pub(crate) noise_offset: usize,
}

impl OctaveRecord {
    pub(crate) fn words(&self) -> Option<[u64; RECORD_WORDS]> {
        Some([
            self.frequency.to_bits(),
            u64::try_from(self.perm_offset).ok()?,
            u64::try_from(self.y_offset).ok()?,
            u64::from(self.amplitude.to_bits()),
            u64::from(self.first),
            u64::try_from(self.slot_offset).ok()?,
            self.guard.unwrap_or(-1).cast_unsigned(),
            u64::try_from(self.noise_offset).ok()?,
        ])
    }
}

struct OctaveParams {
    perms: Value,
    amplitude: Value,
    y_base: Value,
    guard: Value,
    first: Value,
    slot_offset: Value,
}

struct YRow {
    sections_vector: Value,
    sections: [Value; LANES],
    fudged: Value,
    fade: Value,
    kind: Value,
}

impl CellEmitter<'_> {
    pub(crate) fn call_octave(&mut self, record: usize) -> Option<()> {
        let call = self.octave_call()?;
        let record = self.lanes().ins().iconst(I64, i64::try_from(record).ok()?);
        let frame = self.frame();
        self.lanes().ins().call(call, &[frame, record]);
        Some(())
    }

    pub(crate) fn shared_octave(&mut self) -> Option<()> {
        let record_offset = self.entry_param(1)?;
        let records = self.load_pointer(CellFrame::OCTAVES);
        let flags = self.lanes().read_flags();
        let record = self.lanes().ins().iadd(records, record_offset);
        let frequency = self.lanes().ins().load(F64, flags, record, FREQUENCY);
        let perm_offset = self.lanes().ins().load(I64, flags, record, PERM_OFFSET);
        let y_offset = self.lanes().ins().load(I64, flags, record, Y_OFFSET);
        let amplitude = self.lanes().ins().load(F32, flags, record, AMPLITUDE);
        let first = self.lanes().ins().load(I64, flags, record, FIRST);
        let slot_offset = self.lanes().ins().load(I64, flags, record, SLOT_OFFSET);
        let guard = self.lanes().ins().load(I64, flags, record, GUARD);
        let noise_offset = self.lanes().ins().load(I64, flags, record, NOISE_OFFSET);
        let perms = self.perms();
        let perms = self.lanes().ins().iadd(perms, perm_offset);
        let y_octaves = self.y_octaves();
        let y_base = self.lanes().ins().iadd(y_octaves, y_offset);
        let amplitude = self.lanes().ins().splat(F32X4, amplitude);
        let first = self.lanes().ins().icmp_imm_s(IntCC::NotEqual, first, 0);
        let offsets = self.load_pointer(CellFrame::OFFSETS);
        let offsets = self.lanes().ins().iadd(offsets, noise_offset);
        let offset_x = self.lanes().ins().load(F64, flags, offsets, 0);
        let offset_z = self.lanes().ins().load(F64, flags, offsets, 16);
        let params = OctaveParams {
            perms,
            amplitude,
            y_base,
            guard,
            first,
            slot_offset,
        };
        self.for_columns(&mut |emitter| {
            let column = emitter.column()?;
            let x = emitter.lanes().ins().fmul(column.x, frequency);
            let z = emitter.lanes().ins().fmul(column.z, frequency);
            let x = emitter.lanes().uniform_axis(offset_x, x);
            let z = emitter.lanes().uniform_axis(offset_z, z);
            emitter.octave_body(&params, x, z)
        })
    }

    fn y_row(&mut self, base: Value, row: Value) -> Option<YRow> {
        let rows = i32::try_from(self.padded_rows()).ok()?;
        let [fudged_offset, fade_offset, kind_offset] =
            [8, 12, 16].map(|bytes| rows.checked_mul(bytes));
        let flags = self.lanes().read_flags();
        let bytes = self.lanes().ins().ishl_imm_s(row, 2);
        let address = self.lanes().ins().iadd(base, bytes);
        let sections_vector = self.lanes().ins().load(I32X4, flags, address, 0);
        let sections =
            [0, 1, 2, 3].map(|lane| self.lanes().ins().extractlane(sections_vector, lane));
        let fudged = self
            .lanes()
            .ins()
            .load(F32X4, flags, address, fudged_offset?);
        let fade = self.lanes().ins().load(F32X4, flags, address, fade_offset?);
        let kind = self.lanes().ins().load(I32, flags, address, kind_offset?);
        Some(YRow {
            sections_vector,
            sections,
            fudged,
            fade,
            kind,
        })
    }

    fn octave_body(&mut self, params: &OctaveParams, x: UniformAxis, z: UniformAxis) -> Option<()> {
        let scratch = self.column()?.scratch;
        let gradients = self.gradients();
        let x_low = self.lanes().perm(params.perms, x.section);
        let x_next = self.lanes().ins().iadd_imm_s(x.section, 1);
        let x_high = self.lanes().perm(params.perms, x_next);
        let key = PlaneKey {
            perms: params.perms,
            gradients,
            x_low,
            x_high,
            z_section: z.section,
        };
        let axes = self.lanes().plane_axes(x, z);
        let header = self.lanes().create_block(&[]);
        let latch = self.lanes().create_block(&[]);
        let exit = self.lanes().create_block(&[]);
        for block in [header, latch] {
            self.lanes().append_param(block, I64);
            self.lanes().append_param(block, I32);
            for _ in 0..4 {
                self.lanes().append_param(block, F32);
            }
        }
        let first_group = self.first_group();
        let no_section = self.lanes().ins().iconst(I32, -2);
        let zero = self.lanes().ins().f32const(0.0);
        let start = [first_group, no_section, zero, zero, zero, zero].map(BlockArg::Value);
        self.lanes().ins().jump(header, &start);
        self.lanes().switch_to(header);
        let carried: Vec<Value> = self.lanes().params(header);
        let (&group, carry) = carried.split_first()?;
        let carry = carry_of(carry)?;
        let pass: Vec<BlockArg> = carried.iter().copied().map(BlockArg::Value).collect();
        self.skip_unneeded_group(params.guard, scratch, group, latch, &pass);
        let flags = self.lanes().flags();
        let row = self.lanes().ins().ishl_imm_s(group, 2);
        let y = self.y_row(params.y_base, row)?;
        let line = self.octave_line(key, axes, carry, &y)?;
        let joined: Vec<Value> = self.lanes().params(line);
        let &[
            joined_section,
            joined_lower_at,
            joined_lower_slope,
            joined_upper_at,
            joined_upper_slope,
            line_lower_at,
            line_lower_slope,
            line_upper_at,
            line_upper_slope,
        ] = joined.as_slice()
        else {
            return None;
        };
        let sample = self.lanes().line_sample(
            [
                line_lower_at,
                line_lower_slope,
                line_upper_at,
                line_upper_slope,
            ],
            y.fudged,
            y.fade,
        );
        let bytes = self.lanes().ins().ishl_imm_s(row, 2);
        let bytes = self.lanes().ins().iadd(bytes, params.slot_offset);
        let address = self.lanes().ins().iadd(scratch, bytes);
        let held = self.lanes().ins().load(F32X4, flags, address, 0);
        let zero = self.lanes().splat(0.0);
        let sum = self.lanes().ins().select(params.first, zero, held);
        let value = self.lanes().mul_add(params.amplitude, sample, sum);
        self.lanes().ins().store(flags, value, address, 0);
        let next_carry = [
            group,
            joined_section,
            joined_lower_at,
            joined_lower_slope,
            joined_upper_at,
            joined_upper_slope,
        ]
        .map(BlockArg::Value);
        self.lanes().ins().jump(latch, &next_carry);
        self.lanes().enter(latch);
        let latched: Vec<Value> = self.lanes().params(latch);
        let (&latched_group, rest) = latched.split_first()?;
        let next = self.lanes().ins().iadd_imm_s(latched_group, 1);
        let end = self.end_group();
        let more = self.lanes().ins().icmp(IntCC::SignedLessThan, next, end);
        let mut again = vec![BlockArg::Value(next)];
        again.extend(rest.iter().copied().map(BlockArg::Value));
        self.lanes().ins().brif(more, header, &again, exit, &[]);
        self.lanes().seal(header);
        self.lanes().enter(exit);
        Some(())
    }

    fn skip_unneeded_group(
        &mut self,
        guard: Value,
        scratch: Value,
        group: Value,
        latch: Block,
        pass: &[BlockArg],
    ) {
        let check = self.lanes().create_block(&[]);
        let body = self.lanes().create_block(&[]);
        let guarded = self
            .lanes()
            .ins()
            .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, guard, 0);
        self.lanes().ins().brif(guarded, check, &[], body, &[]);
        self.lanes().enter(check);
        let bytes = self.lanes().ins().ishl_imm_s(group, 2);
        let address = self.lanes().ins().iadd(scratch, bytes);
        let address = self.lanes().ins().iadd(address, guard);
        let flags = self.lanes().flags();
        let mask = self.lanes().ins().load(I32, flags, address, 0);
        self.lanes().ins().brif(mask, body, &[], latch, pass);
        self.lanes().enter(body);
    }

    fn octave_line(
        &mut self,
        key: PlaneKey,
        axes: PlaneAxes,
        carry: Carry,
        y: &YRow,
    ) -> Option<Block> {
        let join = self.lanes().create_block(&[]);
        self.lanes().append_param(join, I32);
        for _ in 0..4 {
            self.lanes().append_param(join, F32);
        }
        for _ in 0..4 {
            self.lanes().append_param(join, F32X4);
        }
        let [first_section, .., last_section] = y.sections;
        let same = self
            .lanes()
            .ins()
            .icmp(IntCC::Equal, first_section, carry.section);
        let uniform = self.lanes().ins().icmp_imm_s(IntCC::Equal, y.kind, 1);
        let hit = self.lanes().ins().band(same, uniform);
        let reuse = self.lanes().create_block(&[]);
        let miss = self.lanes().create_block(&[]);
        self.lanes().ins().brif(hit, reuse, &[], miss, &[]);
        self.lanes().enter(reuse);
        let line = self.splat_line(carry.lower, carry.upper);
        self.jump_join(join, carry.section, carry.lower, carry.upper, line);
        self.lanes().enter(miss);
        let varied = self.lanes().create_block(&[]);
        let uniform_block = self.lanes().create_block(&[]);
        let two = self.lanes().create_block(&[]);
        let run = self.lanes().create_block(&[]);
        let trap = self.lanes().create_block(&[]);
        let last_kind = self.lanes().ins().iconst(I32, 3);
        let kind = self.lanes().ins().umin(y.kind, last_kind);
        let table = self
            .lanes()
            .jump_table(trap, &[varied, uniform_block, two, run]);
        self.lanes().ins().br_table(kind, table);
        self.lanes().enter(trap);
        self.lanes().ins().trap(TrapCode::user(1)?);

        self.lanes().enter(uniform_block);
        let lower = self
            .lanes()
            .carried_plane(key, axes, carry, first_section)?;
        let above = self.lanes().ins().iadd_imm_s(first_section, 1);
        let upper = self
            .lanes()
            .carried_upper(key, axes, carry, first_section, above)?;
        let line = self.splat_line(lower, upper);
        self.jump_join(join, first_section, lower, upper, line);

        self.lanes().enter(two);
        self.two_section_line(key, axes, carry, y, join)?;

        self.lanes().enter(run);
        let lower = self
            .lanes()
            .carried_plane(key, axes, carry, first_section)?;
        let above = y
            .sections
            .map(|section| self.lanes().ins().iadd_imm_s(section, 1));
        let upper = self.lanes().lane_planes(key, axes, above);
        let lower_at = self.lanes().shuffle(upper.at, upper.at, [0, 0, 1, 2]);
        let lower_at = self.lanes().ins().insertlane(lower_at, lower.at, 0);
        let lower_slope = self.lanes().shuffle(upper.slope, upper.slope, [0, 0, 1, 2]);
        let lower_slope = self.lanes().ins().insertlane(lower_slope, lower.slope, 0);
        let carried_lower = self.lane_plane(upper, 2);
        let carried_upper = self.lane_plane(upper, 3);
        let line = [lower_at, lower_slope, upper.at, upper.slope];
        self.jump_join(join, last_section, carried_lower, carried_upper, line);

        self.lanes().enter(varied);
        let lower = self.lanes().lane_planes(key, axes, y.sections);
        let above = y
            .sections
            .map(|section| self.lanes().ins().iadd_imm_s(section, 1));
        let upper = self.lanes().lane_planes(key, axes, above);
        let carried_lower = self.lane_plane(lower, 3);
        let carried_upper = self.lane_plane(upper, 3);
        let line = [lower.at, lower.slope, upper.at, upper.slope];
        self.jump_join(join, last_section, carried_lower, carried_upper, line);

        self.lanes().enter(join);
        Some(join)
    }

    fn two_section_line(
        &mut self,
        key: PlaneKey,
        axes: PlaneAxes,
        carry: Carry,
        y: &YRow,
        join: Block,
    ) -> Option<()> {
        let [first_section, ..] = y.sections;
        let lower = self
            .lanes()
            .carried_plane(key, axes, carry, first_section)?;
        let above = self.lanes().ins().iadd_imm_s(first_section, 1);
        let middle = self
            .lanes()
            .carried_upper(key, axes, carry, first_section, above)?;
        let top_section = self.lanes().ins().iadd_imm_s(first_section, 2);
        let top = self.lanes().plane(key, axes, top_section);
        let [lower_at, lower_slope, middle_at, middle_slope] = self.splat_line(lower, middle);
        let top_at = self.lanes().ins().splat(F32X4, top.at);
        let top_slope = self.lanes().ins().splat(F32X4, top.slope);
        let first = self.lanes().ins().splat(I32X4, first_section);
        let in_first = self
            .lanes()
            .ins()
            .icmp(IntCC::Equal, y.sections_vector, first);
        let in_first = self.lanes().mask(in_first);
        let line = [
            self.lanes().ins().bitselect(in_first, lower_at, middle_at),
            self.lanes()
                .ins()
                .bitselect(in_first, lower_slope, middle_slope),
            self.lanes().ins().bitselect(in_first, middle_at, top_at),
            self.lanes()
                .ins()
                .bitselect(in_first, middle_slope, top_slope),
        ];
        self.jump_join(join, above, middle, top, line);
        Some(())
    }

    fn lane_plane(&mut self, plane: Plane, lane: u8) -> Plane {
        Plane {
            at: self.lanes().ins().extractlane(plane.at, lane),
            slope: self.lanes().ins().extractlane(plane.slope, lane),
        }
    }

    fn splat_line(&mut self, lower: Plane, upper: Plane) -> [Value; 4] {
        [lower.at, lower.slope, upper.at, upper.slope]
            .map(|scalar| self.lanes().ins().splat(F32X4, scalar))
    }

    fn jump_join(
        &mut self,
        join: Block,
        section: Value,
        lower: Plane,
        upper: Plane,
        line: [Value; 4],
    ) {
        let [
            line_lower_at,
            line_lower_slope,
            line_upper_at,
            line_upper_slope,
        ] = line;
        let args = [
            section,
            lower.at,
            lower.slope,
            upper.at,
            upper.slope,
            line_lower_at,
            line_lower_slope,
            line_upper_at,
            line_upper_slope,
        ]
        .map(BlockArg::Value);
        self.lanes().ins().jump(join, &args);
    }
}

fn carry_of(values: &[Value]) -> Option<Carry> {
    let &[section, lower_at, lower_slope, upper_at, upper_slope] = values else {
        return None;
    };
    Some(Carry {
        section,
        lower: Plane {
            at: lower_at,
            slope: lower_slope,
        },
        upper: Plane {
            at: upper_at,
            slope: upper_slope,
        },
    })
}
