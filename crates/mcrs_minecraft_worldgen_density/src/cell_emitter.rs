use crate::cell_frame::CellFrame;
use crate::lane_emitter::{LANES, LaneEmitter};
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::{F32, F32X4, F64, I32, I64};
use cranelift_codegen::ir::{Block, BlockArg, FuncRef, InstBuilder, Value};
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_frontend::FunctionBuilder;

#[derive(Clone, Copy)]
pub(crate) struct Column {
    pub(crate) scratch: Value,
    pub(crate) index: Value,
    pub(crate) x: Value,
    pub(crate) z: Value,
}

pub(crate) struct CellEmitter<'f> {
    lanes: LaneEmitter<'f>,
    entry: Block,
    frame: Value,
    perms: Value,
    gradients: Value,
    y_octaves: Value,
    first_group: Value,
    end_group: Value,
    padded_rows: i64,
    column: Option<Column>,
    octave_call: Option<FuncRef>,
}

impl<'f> CellEmitter<'f> {
    pub(crate) fn begin(
        mut builder: FunctionBuilder<'f>,
        padded_rows: i64,
        octave_call: Option<FuncRef>,
    ) -> Option<Self> {
        let entry = builder.create_block();
        builder.append_block_params_for_function_params(entry);
        let mut lanes = LaneEmitter::new(builder);
        lanes.enter(entry);
        let frame = lanes.param(entry, 0)?;
        let read_flags = lanes.read_flags();
        let flags = lanes.flags();
        let y_octaves = lanes
            .ins()
            .load(I64, read_flags, frame, CellFrame::Y_OCTAVES);
        let perms = lanes.ins().load(I64, read_flags, frame, CellFrame::PERMS);
        let gradients = lanes
            .ins()
            .load(I64, read_flags, frame, CellFrame::GRADIENTS);
        let first_group = lanes.ins().load(I64, flags, frame, CellFrame::FIRST_GROUP);
        let end_group = lanes.ins().load(I64, flags, frame, CellFrame::END_GROUP);
        Some(Self {
            lanes,
            entry,
            frame,
            perms,
            gradients,
            y_octaves,
            first_group,
            end_group,
            padded_rows,
            column: None,
            octave_call,
        })
    }

    pub(crate) fn finish(self, target: TargetFrontendConfig) {
        self.lanes.finish(target);
    }

    pub(crate) fn lanes(&mut self) -> &mut LaneEmitter<'f> {
        &mut self.lanes
    }

    pub(crate) fn padded_rows(&self) -> i64 {
        self.padded_rows
    }

    pub(crate) fn perms(&self) -> Value {
        self.perms
    }

    pub(crate) fn gradients(&self) -> Value {
        self.gradients
    }

    pub(crate) fn y_octaves(&self) -> Value {
        self.y_octaves
    }

    pub(crate) fn octave_call(&self) -> Option<FuncRef> {
        self.octave_call
    }

    pub(crate) fn entry_param(&self, index: usize) -> Option<Value> {
        self.lanes.param(self.entry, index)
    }

    pub(crate) fn frame(&self) -> Value {
        self.frame
    }

    pub(crate) fn first_group(&self) -> Value {
        self.first_group
    }

    pub(crate) fn end_group(&self) -> Value {
        self.end_group
    }

    pub(crate) fn column(&self) -> Option<Column> {
        self.column
    }

    pub(crate) fn load_pointer(&mut self, offset: i32) -> Value {
        let flags = self.lanes.read_flags();
        let frame = self.frame;
        self.lanes.ins().load(I64, flags, frame, offset)
    }

    pub(crate) fn for_columns(
        &mut self,
        body: &mut impl FnMut(&mut Self) -> Option<()>,
    ) -> Option<()> {
        let scratch = self.load_pointer(CellFrame::SCRATCH);
        let pitch = self.load_pointer(CellFrame::PITCH);
        let columns = self.load_pointer(CellFrame::COLUMNS);
        let column_xz = self.load_pointer(CellFrame::COLUMN_XZ);
        let header = self.lanes.create_block(&[]);
        let exit = self.lanes.create_block(&[]);
        self.lanes.append_param(header, I64);
        let zero = self.lanes.ins().iconst(I64, 0);
        self.lanes.ins().jump(header, &[BlockArg::Value(zero)]);
        self.lanes.switch_to(header);
        let index = self.lanes.param(header, 0)?;
        let offset = self.lanes.ins().imul(index, pitch);
        let column_scratch = self.lanes.ins().iadd(scratch, offset);
        let offset = self.lanes.ins().ishl_imm_s(index, 4);
        let address = self.lanes.ins().iadd(column_xz, offset);
        let read_flags = self.lanes.read_flags();
        let x = self.lanes.ins().load(F64, read_flags, address, 0);
        let z = self.lanes.ins().load(F64, read_flags, address, 8);
        let saved = self.column.replace(Column {
            scratch: column_scratch,
            index,
            x,
            z,
        });
        let done = body(self);
        self.column = saved;
        done?;
        let next = self.lanes.ins().iadd_imm_s(index, 1);
        let more = self.lanes.ins().icmp(IntCC::SignedLessThan, next, columns);
        self.lanes
            .ins()
            .brif(more, header, &[BlockArg::Value(next)], exit, &[]);
        self.lanes.seal(header);
        self.lanes.enter(exit);
        Some(())
    }

    pub(crate) fn guarded_loop(
        &mut self,
        guard: Option<i64>,
        body: &mut impl FnMut(&mut Self, Value) -> Option<()>,
    ) -> Option<()> {
        let scratch = self.column?.scratch;
        let header = self.lanes.create_block(&[]);
        let latch = self.lanes.create_block(&[]);
        let exit = self.lanes.create_block(&[]);
        self.lanes.append_param(header, I64);
        self.lanes.append_param(latch, I64);
        let first = self.first_group;
        self.lanes.ins().jump(header, &[BlockArg::Value(first)]);
        self.lanes.switch_to(header);
        let group = self.lanes.param(header, 0)?;
        if let Some(offset) = guard {
            let body_block = self.lanes.create_block(&[]);
            let mask = self.group_mask(scratch, group, offset)?;
            self.lanes
                .ins()
                .brif(mask, body_block, &[], latch, &[BlockArg::Value(group)]);
            self.lanes.enter(body_block);
        }
        body(self, group)?;
        self.lanes.ins().jump(latch, &[BlockArg::Value(group)]);
        self.lanes.enter(latch);
        let group = self.lanes.param(latch, 0)?;
        let next = self.lanes.ins().iadd_imm_s(group, 1);
        let end = self.end_group;
        let more = self.lanes.ins().icmp(IntCC::SignedLessThan, next, end);
        self.lanes
            .ins()
            .brif(more, header, &[BlockArg::Value(next)], exit, &[]);
        self.lanes.seal(header);
        self.lanes.enter(exit);
        Some(())
    }

    fn group_mask(&mut self, scratch: Value, group: Value, offset: i64) -> Option<Value> {
        let offset = i32::try_from(offset).ok()?;
        let flags = self.lanes.flags();
        let bytes = self.lanes.ins().ishl_imm_s(group, 2);
        let address = self.lanes.ins().iadd(scratch, bytes);
        Some(self.lanes.ins().load(I32, flags, address, offset))
    }

    pub(crate) fn group_address(&mut self, group: Value) -> Option<Value> {
        let scratch = self.column?.scratch;
        let bytes = self.lanes.ins().ishl_imm_s(group, 2);
        Some(self.lanes.ins().iadd(scratch, bytes))
    }

    pub(crate) fn store_group_flag(
        &mut self,
        group: Value,
        flag: Value,
        offset: i64,
        outer: Option<i64>,
    ) -> Option<()> {
        let address = self.group_address(group)?;
        let flags = self.lanes.flags();
        let flag = match outer {
            Some(outer) => {
                let held = self
                    .lanes
                    .ins()
                    .load(I32, flags, address, i32::try_from(outer).ok()?);
                self.lanes.ins().band(flag, held)
            }
            None => flag,
        };
        self.lanes
            .ins()
            .store(flags, flag, address, i32::try_from(offset).ok()?);
        Some(())
    }

    pub(crate) fn group_row(&mut self, group: Value) -> Value {
        self.lanes.ins().imul_imm_s(group, LANES as i64)
    }

    fn row_address(&mut self, base: Value, slot: usize, row: Value) -> Option<Value> {
        let start = i64::try_from(slot).ok()?.checked_mul(self.padded_rows)?;
        let index = self.lanes.ins().iadd_imm_s(row, start);
        let bytes = self.lanes.ins().ishl_imm_s(index, 2);
        Some(self.lanes.ins().iadd(base, bytes))
    }

    pub(crate) fn load_slot(&mut self, slot: usize, row: Value) -> Option<Value> {
        let scratch = self.column?.scratch;
        self.load_row(scratch, slot, row)
    }

    pub(crate) fn load_row(&mut self, base: Value, slot: usize, row: Value) -> Option<Value> {
        let address = self.row_address(base, slot, row)?;
        let flags = self.lanes.flags();
        Some(self.lanes.ins().load(F32X4, flags, address, 0))
    }

    pub(crate) fn store_slot(&mut self, value: Value, slot: usize, row: Value) -> Option<()> {
        let scratch = self.column?.scratch;
        let address = self.row_address(scratch, slot, row)?;
        let flags = self.lanes.flags();
        self.lanes.ins().store(flags, value, address, 0);
        Some(())
    }

    pub(crate) fn xz_value(&mut self, slot: usize) -> Option<Value> {
        let column = self.column?.index;
        let inputs = self.load_pointer(CellFrame::XZ_INPUTS);
        let columns = self.load_pointer(CellFrame::COLUMNS);
        let start = self
            .lanes
            .ins()
            .imul_imm_s(columns, i64::try_from(slot).ok()?);
        let index = self.lanes.ins().iadd(start, column);
        let bytes = self.lanes.ins().ishl_imm_s(index, 2);
        let address = self.lanes.ins().iadd(inputs, bytes);
        let flags = self.lanes.flags();
        let value = self.lanes.ins().load(F32, flags, address, 0);
        Some(self.lanes.ins().splat(F32X4, value))
    }
}
