use crate::lane_emitter::{LANES, LaneEmitter, UniformAxis};
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::{F32, I64};
use cranelift_codegen::ir::{BlockArg, InstBuilder, Value};

#[derive(Clone, Copy)]
pub(crate) struct PlaneKey {
    pub(crate) perms: Value,
    pub(crate) gradients: Value,
    pub(crate) x_low: Value,
    pub(crate) x_high: Value,
    pub(crate) z_section: Value,
}

#[derive(Clone, Copy)]
pub(crate) struct PlaneAxes {
    x: Value,
    x_minus_one: Value,
    z: Value,
    z_minus_one: Value,
    fade_x: Value,
    fade_z: Value,
    lanes: [Value; 6],
}

#[derive(Clone, Copy)]
pub(crate) struct Plane {
    pub(crate) at: Value,
    pub(crate) slope: Value,
}

#[derive(Clone, Copy)]
pub(crate) struct Carry {
    pub(crate) section: Value,
    pub(crate) lower: Plane,
    pub(crate) upper: Plane,
}

impl LaneEmitter<'_> {
    pub(crate) fn plane_axes(&mut self, x: UniformAxis, z: UniformAxis) -> PlaneAxes {
        let one = self.splat(1.0);
        let x_minus_one = self.sub(x.local, one);
        let z_minus_one = self.sub(z.local, one);
        let lanes = [x.local, x_minus_one, z.local, z_minus_one, x.fade, z.fade];
        let [x, x_minus_one, z, z_minus_one, fade_x, fade_z] =
            lanes.map(|lane| self.ins().extractlane(lane, 0));
        PlaneAxes {
            x,
            x_minus_one,
            z,
            z_minus_one,
            fade_x,
            fade_z,
            lanes,
        }
    }

    fn plane_hashes(&mut self, key: PlaneKey, section: Value) -> [Value; 4] {
        let low = self.ins().iadd(key.x_low, section);
        let high = self.ins().iadd(key.x_high, section);
        let low = self.perm(key.perms, low);
        let high = self.perm(key.perms, high);
        let low_near = self.ins().iadd(low, key.z_section);
        let high_near = self.ins().iadd(high, key.z_section);
        let low_far = self.ins().iadd_imm_s(low_near, 1);
        let high_far = self.ins().iadd_imm_s(high_near, 1);
        [low_near, high_near, low_far, high_far].map(|index| self.perm(key.perms, index))
    }

    pub(crate) fn plane(&mut self, key: PlaneKey, axes: PlaneAxes, section: Value) -> Plane {
        let hashes = self.plane_hashes(key, section);
        let corners = [
            (axes.x, axes.z),
            (axes.x_minus_one, axes.z),
            (axes.x, axes.z_minus_one),
            (axes.x_minus_one, axes.z_minus_one),
        ];
        let flags = self.read_flags();
        let mut at = [section; 4];
        let mut slope = [section; 4];
        for ((at, slope), (hash, (x, z))) in at
            .iter_mut()
            .zip(slope.iter_mut())
            .zip(hashes.into_iter().zip(corners))
        {
            let row = self.ins().band_imm_s(hash, 15);
            let row = self.ins().ishl_imm_s(row, 4);
            let row = self.ins().uextend(I64, row);
            let address = self.ins().iadd(key.gradients, row);
            let gradient_x = self.ins().load(F32, flags, address, 0);
            *slope = self.ins().load(F32, flags, address, 4);
            let gradient_z = self.ins().load(F32, flags, address, 8);
            let along_x = self.ins().fmul(gradient_x, x);
            *at = self.ins().fma(gradient_z, z, along_x);
        }
        Plane {
            at: self.plane_lerp(axes.fade_x, axes.fade_z, at),
            slope: self.plane_lerp(axes.fade_x, axes.fade_z, slope),
        }
    }

    pub(crate) fn lane_planes(
        &mut self,
        key: PlaneKey,
        axes: PlaneAxes,
        sections: [Value; LANES],
    ) -> Plane {
        let [first, second, third, fourth] =
            sections.map(|section| self.plane_hashes(key, section));
        let [x, x_minus_one, z, z_minus_one, fade_x, fade_z] = axes.lanes;
        let corners = [
            (x, z),
            (x_minus_one, z),
            (x, z_minus_one),
            (x_minus_one, z_minus_one),
        ];
        let hashes = [
            [first[0], second[0], third[0], fourth[0]],
            [first[1], second[1], third[1], fourth[1]],
            [first[2], second[2], third[2], fourth[2]],
            [first[3], second[3], third[3], fourth[3]],
        ];
        let mut at = [x; 4];
        let mut slope = [x; 4];
        for ((at, slope), (hashes, (x, z))) in at
            .iter_mut()
            .zip(slope.iter_mut())
            .zip(hashes.into_iter().zip(corners))
        {
            let [gradient_x, gradient_y, gradient_z] = self.gradients(key.gradients, hashes);
            let along_x = self.mul(gradient_x, x);
            *at = self.ins().fma(gradient_z, z, along_x);
            *slope = gradient_y;
        }
        Plane {
            at: self.plane_lerp(fade_x, fade_z, at),
            slope: self.plane_lerp(fade_x, fade_z, slope),
        }
    }

    fn plane_lerp(&mut self, fade_x: Value, fade_z: Value, corners: [Value; 4]) -> Value {
        let [near_low, near_high, far_low, far_high] = corners;
        let near = self.lerp(fade_x, near_low, near_high);
        let far = self.lerp(fade_x, far_low, far_high);
        self.lerp(fade_z, near, far)
    }

    fn plane_or_carried(
        &mut self,
        key: PlaneKey,
        axes: PlaneAxes,
        section: Value,
        carried: &[(Value, Plane)],
    ) -> Option<Plane> {
        let done = self.create_block(&[]);
        self.append_param(done, F32);
        self.append_param(done, F32);
        for &(matches, plane) in carried {
            let next = self.create_block(&[]);
            let args = [BlockArg::Value(plane.at), BlockArg::Value(plane.slope)];
            self.ins().brif(matches, done, &args, next, &[]);
            self.enter(next);
        }
        let computed = self.plane(key, axes, section);
        let args = [
            BlockArg::Value(computed.at),
            BlockArg::Value(computed.slope),
        ];
        self.ins().jump(done, &args);
        self.enter(done);
        Some(Plane {
            at: self.param(done, 0)?,
            slope: self.param(done, 1)?,
        })
    }

    pub(crate) fn carried_plane(
        &mut self,
        key: PlaneKey,
        axes: PlaneAxes,
        carry: Carry,
        section: Value,
    ) -> Option<Plane> {
        let is_lower = self.ins().icmp(IntCC::Equal, section, carry.section);
        let above = self.ins().iadd_imm_s(carry.section, 1);
        let is_upper = self.ins().icmp(IntCC::Equal, section, above);
        let carried = [(is_lower, carry.lower), (is_upper, carry.upper)];
        self.plane_or_carried(key, axes, section, &carried)
    }

    pub(crate) fn carried_upper(
        &mut self,
        key: PlaneKey,
        axes: PlaneAxes,
        carry: Carry,
        lower: Value,
        upper: Value,
    ) -> Option<Plane> {
        let is_upper = self.ins().icmp(IntCC::Equal, lower, carry.section);
        self.plane_or_carried(key, axes, upper, &[(is_upper, carry.upper)])
    }

    pub(crate) fn line_sample(&mut self, line: [Value; 4], fudged: Value, fade: Value) -> Value {
        let [lower_at, lower_slope, upper_at, upper_slope] = line;
        let lower = self.ins().fma(lower_slope, fudged, lower_at);
        let one = self.splat(1.0);
        let fudged_above = self.sub(fudged, one);
        let upper = self.ins().fma(upper_slope, fudged_above, upper_at);
        self.lerp(fade, lower, upper)
    }
}
