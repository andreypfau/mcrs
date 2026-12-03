use crate::cell_emitter::CellEmitter;
use crate::program::Node;
use crate::skip_guard::SkipGuard;
use cranelift_codegen::ir::condcodes::FloatCC;
use cranelift_codegen::ir::{InstBuilder, Value};

#[derive(Clone, Copy)]
pub(crate) struct FlagSlot {
    pub(crate) offset: i64,
    pub(crate) outer: Option<i64>,
}

impl CellEmitter<'_> {
    pub(crate) fn constant(&mut self, value: f32) -> Value {
        self.lanes().splat(value)
    }

    pub(crate) fn need_flag(
        &mut self,
        skip: SkipGuard,
        cheap: Value,
        group: Value,
        slot: FlagSlot,
    ) -> Option<()> {
        let needed = self.lanes().needs_expensive(skip, cheap)?;
        let flag = self.lanes().any_lane(needed);
        self.store_group_flag(group, flag, slot.offset, slot.outer)
    }

    pub(crate) fn arm_flag(
        &mut self,
        choice: &Node,
        arm: usize,
        selector: Value,
        group: Value,
        slot: FlagSlot,
    ) -> Option<()> {
        let taken = self.lanes().arm_taken(choice, arm, selector)?;
        let flag = self.lanes().any_lane(taken);
        self.store_group_flag(group, flag, slot.offset, slot.outer)
    }

    pub(crate) fn pointwise_row(
        &mut self,
        node: &Node,
        inputs: &[Value],
        skip: Option<SkipGuard>,
    ) -> Option<Value> {
        let value = self.lanes().pointwise(node, inputs)?;
        match skip {
            Some(skip) => self.lanes().skipped_value(skip, inputs, value),
            None => Some(value),
        }
    }

    pub(crate) fn blend_alpha(
        &mut self,
        group: Value,
        slot: usize,
        masks: [i64; 2],
        outer: Option<i64>,
    ) -> Option<()> {
        let row = self.group_row(group);
        let mixed = self.load_slot(slot, row)?;
        let half = self.lanes().splat(0.5);
        let shifted = self.lanes().add(mixed, half);
        let alpha = self.lanes().clamp(shifted, 0.0, 1.0);
        self.store_slot(alpha, slot, row)?;
        for (offset, edge) in masks.into_iter().zip([1.0, 0.0]) {
            let alpha = self.load_slot(slot, row)?;
            let edge = self.lanes().splat(edge);
            let away = self.lanes().ins().fcmp(FloatCC::NotEqual, alpha, edge);
            let flag = self.lanes().any_lane(away);
            self.store_group_flag(group, flag, offset, outer)?;
        }
        Some(())
    }

    pub(crate) fn blend_mix(&mut self, group: Value, slots: [usize; 3]) -> Option<()> {
        let [slot, low_slot, high_slot] = slots;
        let row = self.group_row(group);
        let alpha = self.load_slot(slot, row)?;
        let low = self.load_slot(low_slot, row)?;
        let high = self.load_slot(high_slot, row)?;
        let value = self.lanes().alpha_lerp(alpha, low, high);
        self.store_slot(value, slot, row)
    }

    pub(crate) fn store_output(&mut self, out: Value, slot: usize, group: Value) -> Option<()> {
        let column = self.column()?.index;
        let padded_rows = self.padded_rows();
        let row = self.lanes().ins().ishl_imm_s(group, 2);
        let value = self.load_slot(slot, row)?;
        let start = self.lanes().ins().imul_imm_s(column, padded_rows);
        let index = self.lanes().ins().iadd(start, row);
        let bytes = self.lanes().ins().ishl_imm_s(index, 2);
        let address = self.lanes().ins().iadd(out, bytes);
        let flags = self.lanes().flags();
        self.lanes().ins().store(flags, value, address, 0);
        Some(())
    }
}
