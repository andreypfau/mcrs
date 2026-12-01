use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::types::{F32, F32X4, I8X16, I32, I32X4, I64};
use cranelift_codegen::ir::{
    Block, BlockCall, ConstantData, Endianness, InstBuilder, JumpTable, JumpTableData,
    MachMemFlags, MemFlagsData, Type, Value,
};
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_frontend::{FuncInstBuilder, FunctionBuilder};

pub(crate) const LANES: usize = 4;

const WRAP_HALF: f64 = 1.6777216E7;
const WRAP_PERIOD: f64 = 3.3554432E7;

#[rustfmt::skip]
pub(crate) const GRADIENTS: [f32; 64] = [
    1.0, 1.0, 0.0, 0.0, -1.0, 1.0, 0.0, 0.0, 1.0, -1.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0,
    1.0, 0.0, 1.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, -1.0, 0.0, -1.0, 0.0, -1.0, 0.0,
    0.0, 1.0, 1.0, 0.0, 0.0, -1.0, 1.0, 0.0, 0.0, 1.0, -1.0, 0.0, 0.0, -1.0, -1.0, 0.0,
    1.0, 1.0, 0.0, 0.0, 0.0, -1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 0.0, 0.0, -1.0, -1.0, 0.0,
];

#[derive(Clone, Copy)]
pub(crate) struct UniformAxis {
    pub(crate) section: Value,
    pub(crate) local: Value,
    pub(crate) fade: Value,
}

pub(crate) struct LaneEmitter<'f> {
    function_builder: FunctionBuilder<'f>,
    flags: MemFlagsData,
    lane_flags: MemFlagsData,
    read_flags: MemFlagsData,
}

impl<'f> LaneEmitter<'f> {
    pub(crate) fn new(builder: FunctionBuilder<'f>) -> Self {
        let trusted: MemFlagsData = MachMemFlags::trusted().into();
        let read_flags = if cfg!(target_arch = "x86_64") {
            trusted
        } else {
            MachMemFlags::trusted()
                .with_readonly(true)
                .with_can_move(true)
                .into()
        };
        Self {
            function_builder: builder,
            flags: trusted,
            lane_flags: MachMemFlags::new()
                .with_endianness(Endianness::Little)
                .into(),
            read_flags,
        }
    }

    pub(crate) fn ins(&mut self) -> FuncInstBuilder<'_, 'f> {
        self.function_builder.ins()
    }

    pub(crate) fn finish(mut self, target: TargetFrontendConfig) {
        self.ins().return_(&[]);
        self.function_builder.finalize(target);
    }

    pub(crate) fn create_block(&mut self, params: &[Type]) -> Block {
        let block = self.function_builder.create_block();
        for &param in params {
            self.function_builder.append_block_param(block, param);
        }
        block
    }

    pub(crate) fn append_param(&mut self, block: Block, param: Type) {
        self.function_builder.append_block_param(block, param);
    }

    pub(crate) fn switch_to(&mut self, block: Block) {
        self.function_builder.switch_to_block(block);
    }

    pub(crate) fn seal(&mut self, block: Block) {
        self.function_builder.seal_block(block);
    }

    pub(crate) fn params(&self, block: Block) -> Vec<Value> {
        self.function_builder.block_params(block).to_vec()
    }

    pub(crate) fn jump_table(&mut self, default: Block, targets: &[Block]) -> JumpTable {
        let dfg = &mut self.function_builder.func.dfg;
        let targets: Vec<BlockCall> = targets
            .iter()
            .map(|&target| dfg.block_call(target, &[]))
            .collect();
        let default = dfg.block_call(default, &[]);
        self.function_builder
            .create_jump_table(JumpTableData::new(default, &targets))
    }

    pub(crate) fn flags(&self) -> MemFlagsData {
        self.flags
    }

    pub(crate) fn read_flags(&self) -> MemFlagsData {
        self.read_flags
    }

    pub(crate) fn param(&self, block: Block, index: usize) -> Option<Value> {
        self.function_builder
            .block_params(block)
            .get(index)
            .copied()
    }

    pub(crate) fn enter(&mut self, block: Block) {
        self.function_builder.switch_to_block(block);
        self.function_builder.seal_block(block);
    }

    pub(crate) fn splat(&mut self, value: f32) -> Value {
        let scalar = self.ins().f32const(value);
        self.ins().splat(F32X4, scalar)
    }

    pub(crate) fn mask(&mut self, mask: Value) -> Value {
        let flags = self.lane_flags;
        self.ins().bitcast(F32X4, flags, mask)
    }

    pub(crate) fn select(
        &mut self,
        condition: Value,
        when_true: Value,
        when_false: Value,
    ) -> Value {
        let mask = self.mask(condition);
        self.ins().bitselect(mask, when_true, when_false)
    }

    pub(crate) fn less(&mut self, a: Value, b: Value) -> Value {
        self.ins().fcmp(FloatCC::LessThan, a, b)
    }

    pub(crate) fn add(&mut self, a: Value, b: Value) -> Value {
        self.ins().fadd(a, b)
    }

    pub(crate) fn sub(&mut self, a: Value, b: Value) -> Value {
        self.ins().fsub(a, b)
    }

    pub(crate) fn mul(&mut self, a: Value, b: Value) -> Value {
        self.ins().fmul(a, b)
    }

    pub(crate) fn mul_add(&mut self, a: Value, b: Value, c: Value) -> Value {
        self.ins().fma(a, b, c)
    }

    pub(crate) fn lerp(&mut self, t: Value, a: Value, b: Value) -> Value {
        let delta = self.sub(b, a);
        self.mul_add(t, delta, a)
    }

    pub(crate) fn min(&mut self, a: Value, b: Value) -> Value {
        let less = self.less(b, a);
        self.select(less, b, a)
    }

    pub(crate) fn max(&mut self, a: Value, b: Value) -> Value {
        let greater = self.ins().fcmp(FloatCC::GreaterThan, b, a);
        self.select(greater, b, a)
    }

    fn sign_bit(&mut self, value: Value) -> Value {
        let flags = self.lane_flags;
        let bits = self.ins().bitcast(I32X4, flags, value);
        let zero = self.ins().iconst(I32, 0);
        let zero = self.ins().splat(I32X4, zero);
        self.ins().icmp(IntCC::SignedLessThan, bits, zero)
    }

    fn nan_or(&mut self, a: Value, b: Value, result: Value) -> Value {
        let unordered = self.ins().fcmp(FloatCC::Unordered, a, b);
        let nan = self.splat(f32::NAN);
        self.select(unordered, nan, result)
    }

    fn ordered_max(&mut self, a: Value, b: Value) -> Value {
        let greater = self.ins().fcmp(FloatCC::GreaterThan, a, b);
        let equal = self.ins().fcmp(FloatCC::Equal, a, b);
        let negative = self.sign_bit(a);
        let positive = self.ins().bnot(negative);
        let equal_positive = self.ins().band(equal, positive);
        let pick = self.ins().bor(greater, equal_positive);
        let result = self.select(pick, a, b);
        self.nan_or(a, b, result)
    }

    fn ordered_min(&mut self, a: Value, b: Value) -> Value {
        let less = self.less(a, b);
        let equal = self.ins().fcmp(FloatCC::Equal, a, b);
        let negative = self.sign_bit(a);
        let equal_negative = self.ins().band(equal, negative);
        let pick = self.ins().bor(less, equal_negative);
        let result = self.select(pick, a, b);
        self.nan_or(a, b, result)
    }

    pub(crate) fn clamp(&mut self, value: Value, low: f32, high: f32) -> Value {
        let low = self.splat(low);
        let high = self.splat(high);
        let raised = self.ordered_max(value, low);
        self.ordered_min(high, raised)
    }

    pub(crate) fn vector(&mut self, lanes: [Value; LANES]) -> Value {
        let [first, second, third, fourth] = lanes;
        let vector = self.ins().scalar_to_vector(F32X4, first);
        let vector = self.ins().insertlane(vector, second, 1);
        let vector = self.ins().insertlane(vector, third, 2);
        self.ins().insertlane(vector, fourth, 3)
    }

    pub(crate) fn shuffle(&mut self, a: Value, b: Value, lanes: [u8; LANES]) -> Value {
        let flags = self.lane_flags;
        let a = self.ins().bitcast(I8X16, flags, a);
        let b = self.ins().bitcast(I8X16, flags, b);
        let bytes = lanes.map(|lane| [0, 1, 2, 3].map(|byte| lane * 4 + byte));
        let immediate = self
            .function_builder
            .func
            .dfg
            .immediates
            .push(ConstantData::from(bytes.as_flattened()));
        let shuffled = self.ins().shuffle(a, b, immediate);
        self.ins().bitcast(F32X4, flags, shuffled)
    }

    fn wrap(&mut self, value: Value) -> Value {
        let low = self.ins().f64const(-WRAP_HALF);
        let high = self.ins().f64const(WRAP_HALF);
        let above = self.ins().fcmp(FloatCC::GreaterThanOrEqual, value, low);
        let below = self.ins().fcmp(FloatCC::LessThan, value, high);
        let inside = self.ins().band(above, below);
        let period = self.ins().f64const(WRAP_PERIOD);
        let half = self.ins().f64const(0.5);
        let turns = self.ins().fdiv(value, period);
        let turns = self.ins().fadd(turns, half);
        let turns = self.ins().floor(turns);
        let turns = self.ins().fmul(turns, period);
        let wrapped = self.ins().fsub(value, turns);
        self.ins().select(inside, value, wrapped)
    }

    fn smoothstep(&mut self, t: Value) -> Value {
        let six = self.ins().f32const(6.0);
        let minus_fifteen = self.ins().f32const(-15.0);
        let ten = self.ins().f32const(10.0);
        let inner = self.mul_add(t, six, minus_fifteen);
        let inner = self.mul_add(t, inner, ten);
        let square = self.mul(t, t);
        let cube = self.mul(square, t);
        self.mul(cube, inner)
    }

    pub(crate) fn uniform_axis(&mut self, offset: Value, coordinate: Value) -> UniformAxis {
        let wrapped = self.wrap(coordinate);
        let shifted = self.ins().fadd(wrapped, offset);
        let floor = self.ins().floor(shifted);
        let section = self.ins().fcvt_to_sint_sat(I32, floor);
        let section = self.ins().band_imm_s(section, 0xFF);
        let local = self.ins().fsub(shifted, floor);
        let local = self.ins().fdemote(F32, local);
        let fade = self.smoothstep(local);
        let local = self.ins().splat(F32X4, local);
        let fade = self.ins().splat(F32X4, fade);
        UniformAxis {
            section,
            local,
            fade,
        }
    }

    pub(crate) fn perm(&mut self, base: Value, index: Value) -> Value {
        let flags = self.read_flags;
        let index = self.ins().uextend(I64, index);
        let address = self.ins().iadd(base, index);
        self.ins().uload8(I32, flags, address, 0)
    }

    pub(crate) fn gradients(&mut self, table: Value, hashes: [Value; LANES]) -> [Value; 3] {
        if cfg!(target_arch = "x86_64") {
            self.loaded_gradients(table, hashes)
        } else {
            self.swizzled_gradients(hashes)
        }
    }

    fn swizzled_gradients(&mut self, hashes: [Value; LANES]) -> [Value; 3] {
        let [first, second, third, fourth] = hashes;
        let packed = self.ins().scalar_to_vector(I32X4, first);
        let packed = self.ins().insertlane(packed, second, 1);
        let packed = self.ins().insertlane(packed, third, 2);
        let packed = self.ins().insertlane(packed, fourth, 3);
        let low_bits = self.ins().iconst(I32, 15);
        let low_bits = self.ins().splat(I32X4, low_bits);
        let packed = self.ins().band(packed, low_bits);
        let zeroing = self.ins().iconst(I32, 0x8080_8000);
        let zeroing = self.ins().splat(I32X4, zeroing);
        let indices = self.ins().bor(packed, zeroing);
        let flags = self.lane_flags;
        let indices = self.ins().bitcast(I8X16, flags, indices);
        let one = self.splat(1.0);
        [0, 1, 2].map(|component| {
            let (rows, _) = GRADIENTS.as_chunks::<4>();
            let bytes: Vec<u8> = rows
                .iter()
                .map(|gradient| {
                    gradient
                        .get(component)
                        .map_or(0, |&value| (value + 1.0) as u8)
                })
                .collect();
            let constant = self
                .function_builder
                .func
                .dfg
                .constants
                .insert(ConstantData::from(bytes.as_slice()));
            let table = self.ins().vconst(I8X16, constant);
            let picked = self.ins().swizzle(table, indices);
            let picked = self.ins().bitcast(I32X4, flags, picked);
            let picked = self.ins().fcvt_from_sint(F32X4, picked);
            self.sub(picked, one)
        })
    }

    fn loaded_gradients(&mut self, table: Value, hashes: [Value; LANES]) -> [Value; 3] {
        let flags = self.flags;
        let [first, second, third, fourth] = hashes.map(|hash| {
            let row = self.ins().band_imm_s(hash, 15);
            let row = self.ins().ishl_imm_s(row, 4);
            let row = self.ins().uextend(I64, row);
            let address = self.ins().iadd(table, row);
            self.ins().load(F32X4, flags, address, 0)
        });
        let low_front = self.shuffle(first, second, [0, 4, 1, 5]);
        let low_back = self.shuffle(third, fourth, [0, 4, 1, 5]);
        let high_front = self.shuffle(first, second, [2, 6, 3, 7]);
        let high_back = self.shuffle(third, fourth, [2, 6, 3, 7]);
        [
            self.shuffle(low_front, low_back, [0, 1, 4, 5]),
            self.shuffle(low_front, low_back, [2, 3, 6, 7]),
            self.shuffle(high_front, high_back, [0, 1, 4, 5]),
        ]
    }

    pub(crate) fn not_zero(&mut self, value: Value) -> Value {
        let zero = self.splat(0.0);
        self.ins().fcmp(FloatCC::NotEqual, value, zero)
    }

    pub(crate) fn any_lane(&mut self, mask: Value) -> Value {
        let any = self.ins().vany_true(mask);
        self.ins().uextend(I32, any)
    }

    pub(crate) fn alpha_lerp(&mut self, alpha: Value, low: Value, high: Value) -> Value {
        let blended = self.lerp(alpha, low, high);
        let one = self.splat(1.0);
        let zero = self.splat(0.0);
        let at_one = self.ins().fcmp(FloatCC::Equal, alpha, one);
        let result = self.select(at_one, high, blended);
        let at_zero = self.ins().fcmp(FloatCC::Equal, alpha, zero);
        self.select(at_zero, low, result)
    }
}
