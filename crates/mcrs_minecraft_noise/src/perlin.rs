use crate::Noise;
use crate::gradient::{GradientNoise, NoiseFloat, wrap};
use crate::interval::Interval;
use crate::jmath::{lerp, mul_add, mul_add64};
use crate::sample_grid::SampleGrid;
use mcrs_minecraft_random::Random;

#[derive(Debug, Clone, PartialEq)]
pub struct PerlinNoise(GradientNoise);

#[derive(Debug, Clone, PartialEq)]
pub struct SmearedPerlinNoise {
    base: GradientNoise,
    fudge_y_scale: f64,
}

impl PerlinNoise {
    pub fn from_random<T: Random>(random: &mut T) -> Self {
        Self(GradientNoise::from_random(random))
    }

    pub fn from_gradient(base: GradientNoise) -> Self {
        Self(base)
    }

    pub fn gradient(&self) -> &GradientNoise {
        &self.0
    }

    pub fn legacy_fill(
        &self,
        out: &mut [f32],
        offset: [f64; 3],
        size: [usize; 3],
        scale: [f64; 3],
        amplitude: f32,
    ) {
        self.0.legacy_fill(out, offset, size, scale, amplitude);
    }
}

impl Noise for PerlinNoise {
    fn range(&self) -> Interval {
        Interval::symmetric(2.0)
    }

    #[inline(always)]
    fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        let mut out = [0.0f32; 1];
        self.0.column::<false>(x, z, &[y], 0.0, &mut out);
        out[0]
    }

    #[inline]
    fn get_column(&self, x: f64, z: f64, ys: &[f64], out: &mut [f32]) {
        debug_assert_eq!(ys.len(), out.len());
        self.0.column::<false>(x, z, ys, 0.0, out);
    }

    fn add_to_volume(
        &self,
        out: &mut [f32],
        volume: &SampleGrid,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        self.0
            .volume::<false>(out, volume, xz_scale, y_scale, 0.0, amplitude);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LegacyPerlin2dNoise(GradientNoise);

impl LegacyPerlin2dNoise {
    pub fn from_gradient(base: GradientNoise) -> Self {
        Self(base)
    }

    #[inline]
    pub(crate) fn get_xz(&self, x: f64, z: f64) -> f32 {
        let shifted_x = wrap(x) + self.0.offset_x;
        let shifted_z = wrap(z) + self.0.offset_z;
        let floor_x = shifted_x.floor();
        let floor_z = shifted_z.floor();
        self.0.sample_and_lerp(
            floor_x as i32,
            0,
            floor_z as i32,
            (shifted_x - floor_x) as f32,
            0.0,
            (shifted_z - floor_z) as f32,
            0.0,
        )
    }
}

impl Noise for LegacyPerlin2dNoise {
    fn range(&self) -> Interval {
        Interval::symmetric(2.0)
    }

    #[inline(always)]
    fn get(&self, x: f64, _y: f64, z: f64) -> f32 {
        self.get_xz(x, z)
    }

    #[inline]
    fn get_column(&self, x: f64, z: f64, ys: &[f64], out: &mut [f32]) {
        debug_assert_eq!(ys.len(), out.len());
        out.fill(self.get_xz(x, z));
    }

    fn add_to_volume(
        &self,
        out: &mut [f32],
        volume: &SampleGrid,
        xz_scale: f64,
        _y_scale: f64,
        amplitude: f32,
    ) {
        let size = volume.size();
        let mut slots = out.iter_mut();
        for iz in 0..size.z {
            let z = volume.block_z(iz) as f64 * xz_scale;
            for ix in 0..size.x {
                let value = amplitude * self.get_xz(volume.block_x(ix) as f64 * xz_scale, z);
                for slot in slots.by_ref().take(size.y as usize) {
                    *slot += value;
                }
            }
        }
    }
}

impl SmearedPerlinNoise {
    pub fn from_random<T: Random>(random: &mut T, fudge_y_scale: f64) -> Self {
        Self {
            base: GradientNoise::from_random(random),
            fudge_y_scale,
        }
    }

    pub fn from_gradient(base: GradientNoise, fudge_y_scale: f64) -> Self {
        Self {
            base,
            fudge_y_scale,
        }
    }

    pub fn gradient(&self) -> &GradientNoise {
        &self.base
    }

    pub fn fudge_y_scale(&self) -> f64 {
        self.fudge_y_scale
    }
}

impl Noise for SmearedPerlinNoise {
    fn range(&self) -> Interval {
        Interval::symmetric((self.fudge_y_scale.abs() + 2.0) as f32)
    }

    #[inline(always)]
    fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        let mut out = [0.0f32; 1];
        self.get_column(x, z, &[y], &mut out);
        out[0]
    }

    #[inline]
    fn get_column(&self, x: f64, z: f64, ys: &[f64], out: &mut [f32]) {
        debug_assert_eq!(ys.len(), out.len());
        self.base.column::<true>(x, z, ys, self.fudge_y_scale, out);
    }

    fn add_to_volume(
        &self,
        out: &mut [f32],
        volume: &SampleGrid,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        self.base.volume::<true>(
            out,
            volume,
            xz_scale,
            y_scale,
            self.fudge_y_scale,
            amplitude,
        );
    }
}

#[inline(always)]
fn fudged_local_y<const SMEARED: bool>(local_y: f64, original_y: f64, fudge_y_scale: f64) -> f64 {
    if !SMEARED || fudge_y_scale == 0.0 {
        return local_y;
    }
    let t = if original_y >= 0.0 && original_y < local_y {
        original_y
    } else {
        local_y
    };
    local_y - ((t / fudge_y_scale + 1.0E-7f32 as f64).floor() as i32) as f64 * fudge_y_scale
}

struct Lane {
    p0: usize,
    p1: usize,
    section_z: i32,
    local_x: f32,
    local_z: f32,
    fade_x: f32,
    fade_z: f32,
    cell: Option<(i32, CellBlend)>,
}

impl Lane {
    #[inline(always)]
    fn new(noise: &GradientNoise, shifted_x: f64, shifted_z: f64) -> Self {
        let floor_x = shifted_x.floor();
        let floor_z = shifted_z.floor();
        let local_x = (shifted_x - floor_x) as f32;
        let local_z = (shifted_z - floor_z) as f32;
        let (p0, p1) = noise.x_perms(floor_x as i32);
        Self {
            p0,
            p1,
            section_z: floor_z as i32,
            local_x,
            local_z,
            fade_x: smoothstep(local_x),
            fade_z: smoothstep(local_z),
            cell: None,
        }
    }

    #[cfg(feature = "fast")]
    #[inline(always)]
    fn plane(&self, noise: &GradientNoise, lattice_y: i32) -> Plane {
        Plane::new(
            noise.plane_grads(self.p0, self.p1, lattice_y, self.section_z),
            self.local_x,
            self.local_z,
            self.fade_x,
            self.fade_z,
        )
    }

    #[cfg(feature = "fast")]
    #[inline(always)]
    fn blend(&mut self, noise: &GradientNoise, section_y: i32) -> CellBlend {
        let blend = match self.cell {
            Some((cached_y, blend)) if cached_y == section_y => return blend,
            Some((cached_y, blend)) if cached_y.wrapping_add(1) == section_y => CellLine {
                lower: blend.upper,
                upper: self.plane(noise, section_y.wrapping_add(1)),
            },
            Some((cached_y, blend)) if cached_y.wrapping_sub(1) == section_y => CellLine {
                lower: self.plane(noise, section_y),
                upper: blend.lower,
            },
            _ => CellLine {
                lower: self.plane(noise, section_y),
                upper: self.plane(noise, section_y.wrapping_add(1)),
            },
        };
        self.cell = Some((section_y, blend));
        blend
    }

    #[cfg(not(feature = "fast"))]
    #[inline(always)]
    fn blend(&mut self, noise: &GradientNoise, section_y: i32) -> CellBlend {
        match self.cell {
            Some((cached_y, blend)) if cached_y == section_y => blend,
            _ => {
                let blend =
                    CellCorners(noise.corner_grads(self.p0, self.p1, section_y, self.section_z));
                self.cell = Some((section_y, blend));
                blend
            }
        }
    }

    #[inline(always)]
    fn sample<const SMEARED: bool>(
        &mut self,
        noise: &GradientNoise,
        shifted_y: f64,
        original_y: f64,
        fudge_y_scale: f64,
    ) -> f32 {
        let floor_y = shifted_y.floor();
        let local_y = shifted_y - floor_y;
        let fudged = fudged_local_y::<SMEARED>(local_y, original_y, fudge_y_scale);
        let section_y = floor_y as i32;
        let blend = self.blend(noise, section_y);
        blend.sample(
            self.local_x,
            fudged as f32,
            self.local_z,
            self.fade_x,
            smoothstep(local_y as f32),
            self.fade_z,
        )
    }
}

impl GradientNoise {
    #[inline(always)]
    #[cfg_attr(
        mcrs_lint,
        expect(
            mcrs::too_many_arguments,
            reason = "independent inputs of one lattice-cell sample"
        )
    )]
    pub(crate) fn sample_and_lerp(
        &self,
        section_x: i32,
        section_y: i32,
        section_z: i32,
        local_x: f32,
        local_y: f32,
        local_z: f32,
        fade_local_x: f32,
    ) -> f32 {
        let (p0, p1) = self.x_perms(section_x);
        let grads = self.corner_grads(p0, p1, section_y, section_z);
        lerp_corners(
            &grads,
            local_x,
            local_y,
            local_z,
            smoothstep(local_x),
            smoothstep(fade_local_x),
            smoothstep(local_z),
        )
    }

    #[inline]
    fn column<const SMEARED: bool>(
        &self,
        x: f64,
        z: f64,
        ys: &[f64],
        fudge_y_scale: f64,
        out: &mut [f32],
    ) {
        let mut lane = Lane::new(self, wrap(x) + self.offset_x, wrap(z) + self.offset_z);
        for (&y, slot) in ys.iter().zip(out.iter_mut()) {
            *slot = lane.sample::<SMEARED>(self, wrap(y) + self.offset_y, y, fudge_y_scale);
        }
    }

    fn volume<const SMEARED: bool>(
        &self,
        out: &mut [f32],
        volume: &SampleGrid,
        xz_scale: f64,
        y_scale: f64,
        fudge_y_scale: f64,
        amplitude: f32,
    ) {
        let size = volume.size();
        let mut slots = out.iter_mut();
        for iz in 0..size.z {
            let shifted_z = wrap(volume.block_z(iz) as f64 * xz_scale) + self.offset_z;

            for ix in 0..size.x {
                let shifted_x = wrap(volume.block_x(ix) as f64 * xz_scale) + self.offset_x;
                let mut lane = Lane::new(self, shifted_x, shifted_z);

                for (iy, slot) in (0..size.y).zip(slots.by_ref()) {
                    let original_y = volume.block_y(iy) as f64 * y_scale;
                    let value = lane.sample::<SMEARED>(
                        self,
                        wrap(original_y) + self.offset_y,
                        original_y,
                        fudge_y_scale,
                    );
                    *slot = mul_add(amplitude, value, *slot);
                }
            }
        }
    }
}

impl GradientNoise {
    pub fn legacy_fill(
        &self,
        out: &mut [f32],
        offset: [f64; 3],
        size: [usize; 3],
        scale: [f64; 3],
        amplitude: f32,
    ) {
        let mut slots = out.iter_mut();
        let mut cached_cell = -1i32;
        let (mut lower_near, mut upper_near) = (0.0f32, 0.0f32);
        let (mut lower_far, mut upper_far) = (0.0f32, 0.0f32);

        for ix in 0..size[0] {
            let x = mul_add64(offset[0] + ix as f64, scale[0], self.offset_x);
            let floor_x = x.floor();
            let perm_x = (floor_x as i32 & 0xFF) as usize;
            let local_x = (x - floor_x) as f32;
            let fade_x = smoothstep(local_x);

            for iz in 0..size[2] {
                let z = mul_add64(offset[2] + iz as f64, scale[2], self.offset_z);
                let floor_z = z.floor();
                let perm_z = (floor_z as i32 & 0xFF) as usize;
                let local_z = (z - floor_z) as f32;
                let fade_z = smoothstep(local_z);

                for (iy, slot) in (0..size[1]).zip(slots.by_ref()) {
                    let y = mul_add64(offset[1] + iy as f64, scale[1], self.offset_y);
                    let floor_y = y.floor();
                    let cell = floor_y as i32 & 0xFF;
                    let local_y = (y - floor_y) as f32;
                    let fade_y = smoothstep(local_y);

                    if iy == 0 || cell != cached_cell {
                        cached_cell = cell;
                        let a = self.permute(perm_x).wrapping_add(cell as usize);
                        let a0 = self.permute(a).wrapping_add(perm_z);
                        let a1 = self.permute(a.wrapping_add(1)).wrapping_add(perm_z);
                        let b = self
                            .permute(perm_x.wrapping_add(1))
                            .wrapping_add(cell as usize);
                        let b0 = self.permute(b).wrapping_add(perm_z);
                        let b1 = self.permute(b.wrapping_add(1)).wrapping_add(perm_z);
                        let x1 = local_x - 1.0;
                        let y1 = local_y - 1.0;
                        let z1 = local_z - 1.0;

                        let d000 = f32::grad_dot(self.permute(a0), local_x, local_y, local_z);
                        let d100 = f32::grad_dot(self.permute(b0), x1, local_y, local_z);
                        let d010 = f32::grad_dot(self.permute(a1), local_x, y1, local_z);
                        let d110 = f32::grad_dot(self.permute(b1), x1, y1, local_z);
                        let d001 =
                            f32::grad_dot(self.permute(a0.wrapping_add(1)), local_x, local_y, z1);
                        let d101 = f32::grad_dot(self.permute(b0.wrapping_add(1)), x1, local_y, z1);
                        let d011 = f32::grad_dot(self.permute(a1.wrapping_add(1)), local_x, y1, z1);
                        let d111 = f32::grad_dot(self.permute(b1.wrapping_add(1)), x1, y1, z1);

                        lower_near = lerp(fade_x, d000, d100);
                        upper_near = lerp(fade_x, d010, d110);
                        lower_far = lerp(fade_x, d001, d101);
                        upper_far = lerp(fade_x, d011, d111);
                    }

                    let near = lerp(fade_y, lower_near, upper_near);
                    let far = lerp(fade_y, lower_far, upper_far);
                    *slot = mul_add(amplitude, lerp(fade_z, near, far), *slot);
                }
            }
        }
    }
}

#[inline(always)]
pub(crate) fn smoothstep(t: f32) -> f32 {
    t * t * t * mul_add(t, mul_add(t, 6.0, -15.0), 10.0)
}
#[inline(always)]
fn lerp_corners(
    grads: &[usize; 8],
    local_x: f32,
    local_y: f32,
    local_z: f32,
    fade_x: f32,
    fade_y: f32,
    fade_z: f32,
) -> f32 {
    let x1 = local_x - 1.0;
    let y1 = local_y - 1.0;
    let z1 = local_z - 1.0;

    let d000 = f32::grad_dot_at(grads[0], local_x, local_y, local_z);
    let d100 = f32::grad_dot_at(grads[1], x1, local_y, local_z);
    let d010 = f32::grad_dot_at(grads[2], local_x, y1, local_z);
    let d110 = f32::grad_dot_at(grads[3], x1, y1, local_z);
    let d001 = f32::grad_dot_at(grads[4], local_x, local_y, z1);
    let d101 = f32::grad_dot_at(grads[5], x1, local_y, z1);
    let d011 = f32::grad_dot_at(grads[6], local_x, y1, z1);
    let d111 = f32::grad_dot_at(grads[7], x1, y1, z1);

    let l00 = lerp(fade_x, d000, d100);
    let l10 = lerp(fade_x, d010, d110);
    let l01 = lerp(fade_x, d001, d101);
    let l11 = lerp(fade_x, d011, d111);
    let ll0 = lerp(fade_y, l00, l10);
    let ll1 = lerp(fade_y, l01, l11);
    lerp(fade_z, ll0, ll1)
}

#[cfg(feature = "fast")]
type CellBlend = CellLine;
#[cfg(not(feature = "fast"))]
type CellBlend = CellCorners;

#[derive(Clone, Copy)]
#[cfg(any(test, not(feature = "fast")))]
pub(crate) struct CellCorners(pub [usize; 8]);

#[cfg(any(test, not(feature = "fast")))]
impl CellCorners {
    #[inline(always)]
    pub(crate) fn sample(
        self,
        local_x: f32,
        local_y: f32,
        local_z: f32,
        fade_x: f32,
        fade_y: f32,
        fade_z: f32,
    ) -> f32 {
        lerp_corners(&self.0, local_x, local_y, local_z, fade_x, fade_y, fade_z)
    }
}

#[derive(Clone, Copy)]
#[cfg(any(test, feature = "fast"))]
pub(crate) struct Plane {
    at_0: f32,
    slope: f32,
}

#[cfg(any(test, feature = "fast"))]
impl Plane {
    #[inline(always)]
    fn new(grads: [usize; 4], local_x: f32, local_z: f32, fade_x: f32, fade_z: f32) -> Self {
        let [g00, g10, g01, g11] = grads;
        let x1 = local_x - 1.0;
        let z1 = local_z - 1.0;
        let c00 = f32::grad_dot_xz_at(g00, local_x, local_z);
        let c10 = f32::grad_dot_xz_at(g10, x1, local_z);
        let c01 = f32::grad_dot_xz_at(g01, local_x, z1);
        let c11 = f32::grad_dot_xz_at(g11, x1, z1);

        let y00 = f32::grad_y_at(g00);
        let y10 = f32::grad_y_at(g10);
        let y01 = f32::grad_y_at(g01);
        let y11 = f32::grad_y_at(g11);

        Self {
            at_0: lerp(fade_z, lerp(fade_x, c00, c10), lerp(fade_x, c01, c11)),
            slope: lerp(fade_z, lerp(fade_x, y00, y10), lerp(fade_x, y01, y11)),
        }
    }
}

#[derive(Clone, Copy)]
#[cfg(any(test, feature = "fast"))]
pub(crate) struct CellLine {
    lower: Plane,
    upper: Plane,
}

#[cfg(any(test, feature = "fast"))]
impl CellLine {
    #[cfg(test)]
    pub(crate) fn new(
        grads: &[usize; 8],
        local_x: f32,
        local_z: f32,
        fade_x: f32,
        fade_z: f32,
    ) -> Self {
        let [g000, g100, g010, g110, g001, g101, g011, g111] = *grads;
        Self {
            lower: Plane::new([g000, g100, g001, g101], local_x, local_z, fade_x, fade_z),
            upper: Plane::new([g010, g110, g011, g111], local_x, local_z, fade_x, fade_z),
        }
    }

    #[inline(always)]
    pub(crate) fn sample(
        self,
        _local_x: f32,
        local_y: f32,
        _local_z: f32,
        _fade_x: f32,
        fade_y: f32,
        _fade_z: f32,
    ) -> f32 {
        let lower = self.lower.slope.mul_add(local_y, self.lower.at_0);
        let upper = self.upper.slope.mul_add(local_y - 1.0, self.upper.at_0);
        lerp(fade_y, lower, upper)
    }
}
#[cfg(feature = "fast")]
const LANES: usize = 8;

#[cfg(feature = "fast")]
type Row = [f32; LANES];

#[cfg(feature = "fast")]
#[derive(Default)]
struct Corners {
    x: [Row; 4],
    y: [Row; 4],
    z: [Row; 4],
}

#[cfg(feature = "fast")]
#[derive(Default)]
struct PointBatch {
    local_x: Row,
    local_y: Row,
    local_z: Row,
    lower: Corners,
    upper: Corners,
}

#[cfg(feature = "fast")]
pub(crate) struct ScaledPoints<'p> {
    pub(crate) xs: &'p [f64],
    pub(crate) ys: &'p [f64],
    pub(crate) zs: &'p [f64],
    pub(crate) scale: [f64; 3],
}

#[cfg(feature = "fast")]
impl PerlinNoise {
    pub(crate) fn add_points(&self, out: &mut [f32], points: &ScaledPoints<'_>, amplitude: f32) {
        let whole = out.len() - out.len() % LANES;
        let (batched, rest) = out.split_at_mut(whole);
        self.gradient().add_lanes(batched, points, amplitude);
        let [scale_x, scale_y, scale_z] = points.scale;
        let coords = points.xs.iter().zip(points.ys).zip(points.zs).skip(whole);
        for (slot, ((&x, &y), &z)) in rest.iter_mut().zip(coords) {
            let sampled = self.get(x * scale_x, y * scale_y, z * scale_z);
            *slot = mul_add(amplitude, sampled, *slot);
        }
    }
}

#[cfg(feature = "fast")]
impl GradientNoise {
    fn add_lanes(&self, out: &mut [f32], points: &ScaledPoints<'_>, amplitude: f32) {
        let mut batch = PointBatch::default();
        let [scale_x, scale_y, scale_z] = points.scale;
        let coords = points.xs.chunks(LANES).zip(points.ys.chunks(LANES));
        let coords = coords.zip(points.zs.chunks(LANES));
        for (slots, ((xs, ys), zs)) in out.chunks_mut(LANES).zip(coords) {
            let lanes = xs.iter().zip(ys).zip(zs).enumerate();
            for (lane, ((&x, &y), &z)) in lanes {
                self.load_lane(&mut batch, lane, [x * scale_x, y * scale_y, z * scale_z]);
            }
            let values = batch.blend();
            for (slot, &value) in slots.iter_mut().zip(&values) {
                *slot = mul_add(amplitude, value, *slot);
            }
        }
    }

    #[inline(always)]
    fn load_lane(&self, batch: &mut PointBatch, lane: usize, [x, y, z]: [f64; 3]) {
        let shifted_x = wrap(x) + self.offset_x;
        let shifted_y = wrap(y) + self.offset_y;
        let shifted_z = wrap(z) + self.offset_z;
        let floor_x = shifted_x.floor();
        let floor_y = shifted_y.floor();
        let floor_z = shifted_z.floor();
        let (p0, p1) = self.x_perms(floor_x as i32);
        let section_y = floor_y as i32;
        let section_z = floor_z as i32;
        set(&mut batch.local_x, lane, (shifted_x - floor_x) as f32);
        set(&mut batch.local_y, lane, (shifted_y - floor_y) as f32);
        set(&mut batch.local_z, lane, (shifted_z - floor_z) as f32);
        let lower = self.plane_grads(p0, p1, section_y, section_z);
        let upper = self.plane_grads(p0, p1, section_y.wrapping_add(1), section_z);
        batch.lower.load(lane, lower);
        batch.upper.load(lane, upper);
    }
}

#[cfg(feature = "fast")]
impl Corners {
    #[inline(always)]
    fn load(&mut self, lane: usize, grads: [usize; 4]) {
        let rows = self.x.iter_mut().zip(&mut self.y).zip(&mut self.z);
        for (((x, y), z), grad) in rows.zip(grads) {
            let [grad_x, grad_y, grad_z] = f32::gradient_at(grad);
            set(x, lane, grad_x);
            set(y, lane, grad_y);
            set(z, lane, grad_z);
        }
    }
}

#[cfg(feature = "fast")]
impl PointBatch {
    #[inline(always)]
    fn blend(&self) -> Row {
        let mut out = [0.0f32; LANES];
        for (lane, slot) in out.iter_mut().enumerate() {
            *slot = self.blend_lane(lane);
        }
        out
    }

    #[inline(always)]
    fn blend_lane(&self, lane: usize) -> f32 {
        let at = |row: &Row| row.get(lane).copied().unwrap_or_default();
        let local_x = at(&self.local_x);
        let local_y = at(&self.local_y);
        let local_z = at(&self.local_z);
        let fade_x = smoothstep(local_x);
        let fade_z = smoothstep(local_z);
        let plane = |corners: &Corners| {
            let x1 = local_x - 1.0;
            let z1 = local_z - 1.0;
            let [x00, x10, x01, x11] = corners.x.each_ref().map(at);
            let [y00, y10, y01, y11] = corners.y.each_ref().map(at);
            let [z00, z10, z01, z11] = corners.z.each_ref().map(at);
            let c00 = z00.mul_add(local_z, x00 * local_x);
            let c10 = z10.mul_add(local_z, x10 * x1);
            let c01 = z01.mul_add(z1, x01 * local_x);
            let c11 = z11.mul_add(z1, x11 * x1);
            let at_0 = lerp(fade_z, lerp(fade_x, c00, c10), lerp(fade_x, c01, c11));
            let slope = lerp(fade_z, lerp(fade_x, y00, y10), lerp(fade_x, y01, y11));
            (at_0, slope)
        };
        let (lower_at_0, lower_slope) = plane(&self.lower);
        let (upper_at_0, upper_slope) = plane(&self.upper);
        let lower = lower_slope.mul_add(local_y, lower_at_0);
        let upper = upper_slope.mul_add(local_y - 1.0, upper_at_0);
        lerp(smoothstep(local_y), lower, upper)
    }
}

#[cfg(feature = "fast")]
#[inline(always)]
fn set(row: &mut Row, lane: usize, value: f32) {
    if let Some(slot) = row.get_mut(lane) {
        *slot = value;
    }
}

#[cfg(test)]
mod collapsed_cell {
    use super::{CellCorners, CellLine, smoothstep};

    fn ordered(v: f32) -> i64 {
        let bits = v.to_bits() as i64;
        if bits < 0 {
            0x8000_0000i64 - bits
        } else {
            bits
        }
    }

    #[test]
    fn matches_the_exact_blend() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / 16777216.0
        };

        let (mut differing, mut total) = (0u64, 0u64);
        let (mut max_abs, mut max_ulps, mut sum_abs) = (0.0f32, 0i64, 0.0f64);
        for _ in 0..4096 {
            let local_x = next();
            let local_z = next();
            let mut grads = [0usize; 8];
            for g in &mut grads {
                *g = ((next() * 16.0) as usize & 15) << 2;
            }
            let fade_x = smoothstep(local_x);
            let fade_z = smoothstep(local_z);
            let corners = CellCorners(grads);
            let line = CellLine::new(&grads, local_x, local_z, fade_x, fade_z);
            for _ in 0..8 {
                let local_y = next();
                let y = local_y - next() * local_y;
                let fade_y = smoothstep(local_y);
                let exact = corners.sample(local_x, y, local_z, fade_x, fade_y, fade_z);
                let fast = line.sample(local_x, y, local_z, fade_x, fade_y, fade_z);
                total += 1;
                if exact != fast {
                    differing += 1;
                    let abs = (exact - fast).abs();
                    max_abs = max_abs.max(abs);
                    max_ulps = max_ulps.max((ordered(exact) - ordered(fast)).abs());
                    sum_abs += abs as f64;
                }
            }
        }

        println!(
            "samples={total} differing={differing} ({:.2}%) max_abs={max_abs:e} max_ulps={max_ulps} mean_abs={:e}",
            100.0 * differing as f64 / total as f64,
            sum_abs / total as f64
        );
        assert!(max_abs < 1.0e-5, "collapsed blend drifted by {max_abs}");
    }
}
#[cfg(test)]
mod modern {
    use crate::Noise;
    use crate::gradient::GradientNoise;
    use crate::perlin::{PerlinNoise, SmearedPerlinNoise};
    use mcrs_minecraft_random::legacy::LegacyRandom;

    #[test]
    fn modern_offset_is_vanilla() {
        use mcrs_minecraft_random::Random;
        let noise = GradientNoise::from_random(&mut LegacyRandom::new(845));
        let mut rng = LegacyRandom::new(845);
        let expected_x = rng.next_f64() * 256.0;
        let expected_y = rng.next_f64() * 256.0;
        let expected_z = rng.next_f64() * 256.0;
        assert_eq!(
            noise.offset_x, expected_x,
            "offset_x must equal vanilla next_f64()*256"
        );
        assert_eq!(
            noise.offset_y, expected_y,
            "offset_y must equal vanilla next_f64()*256"
        );
        assert_eq!(
            noise.offset_z, expected_z,
            "offset_z must equal vanilla next_f64()*256"
        );
    }

    fn assert_column_matches(
        plain: &PerlinNoise,
        smeared: &SmearedPerlinNoise,
        fudge: f64,
        x: f64,
        z: f64,
        ys: &[f64],
    ) {
        let mut column = vec![0.0f32; ys.len()];
        if fudge == 0.0 {
            plain.get_column(x, z, ys, &mut column);
        } else {
            smeared.get_column(x, z, ys, &mut column);
        }
        for (j, &y) in ys.iter().enumerate() {
            let mut one = [0.0f32; 1];
            if fudge == 0.0 {
                one[0] = plain.get(x, y, z);
            } else {
                smeared.get_column(x, z, &[y], &mut one);
            }
            assert_eq!(
                column[j].to_bits(),
                one[0].to_bits(),
                "column hoist diverged at x={x} z={z} y={y} fudge={fudge}"
            );
        }
    }

    #[test]
    fn column_matches_per_position_bit_for_bit() {
        let lattice = GradientNoise::from_random(&mut LegacyRandom::new(845));
        let plain = PerlinNoise::from_gradient(lattice.clone());
        for (y_step, fudge) in [(0.03_f64, 0.0_f64), (0.03, 0.25), (0.37, 2.0), (1.5, 0.0)] {
            let smeared = SmearedPerlinNoise::from_gradient(lattice.clone(), fudge);
            let ys: Vec<f64> = (0..49).map(|k| -64.0 + k as f64 * y_step).collect();
            for xi in 0..7 {
                for zi in 0..7 {
                    let x = -12.5 + xi as f64 * 3.7;
                    let z = 7.25 + zi as f64 * 5.3;
                    assert_column_matches(&plain, &smeared, fudge, x, z, &ys);
                }
            }
        }
    }
}

#[cfg(all(test, feature = "fast"))]
mod point_batch {
    use crate::normal::create_parity;
    use crate::sample_grid::SampleGrid;
    use crate::stack::PlaneScale;
    use glam::IVec3;
    use mcrs_minecraft_random::RandomSource;

    #[test]
    fn a_batch_of_points_samples_each_point_as_get_does() {
        let stack = create_parity(
            -7,
            &[1.0, 1.0, 2.0, 0.0, 1.0],
            &mut RandomSource::new(845, false),
        );
        let far = f64::from(1 << 25);
        let mut xs = vec![
            0.0,
            -1.0,
            3.25,
            -17.5,
            far + 0.75,
            -far - 0.25,
            1.0e9,
            -3.0e8,
        ];
        let mut zs = vec![2.0, -0.5, -far, far * 3.0, 12.0, -12.125, 4.0e7, 0.0];
        for k in 0..13 {
            let step = f64::from(k);
            xs.push(step * 37.7 - 200.0);
            zs.push(step * -11.3 + 64.0);
        }
        let ys: Vec<f64> = (0..xs.len()).map(|k| [0.0, -4.5, 7.0][k % 3]).collect();
        for count in [1, 8, xs.len()] {
            let mut out = vec![f32::NAN; count];
            stack.fill_points(&mut out, &xs[..count], &ys[..count], &zs[..count]);
            for (k, value) in out.iter().enumerate() {
                let expected = stack.get(xs[k], ys[k], zs[k]);
                assert_eq!(value.to_bits(), expected.to_bits(), "point {k} of {count}");
            }
        }
    }

    #[test]
    fn a_plane_adds_each_layer_as_the_volume_path_does() {
        let stack = create_parity(-9, &[1.0, 0.5, 1.0, 1.0], &mut RandomSource::new(42, false));
        let planes = [
            SampleGrid::new(
                IVec3::new(5, 1, 3),
                IVec3::new(-37, 9, 1_204),
                IVec3::new(4, 1, 4),
            ),
            SampleGrid::new(IVec3::ONE, IVec3::new(1 << 26, -64, -(1 << 25)), IVec3::ONE),
            SampleGrid::new(
                IVec3::new(9, 1, 2),
                IVec3::new(30_000_000, 0, -7),
                IVec3::new(16, 1, 16),
            ),
        ];
        let scale = PlaneScale {
            xz_scale: 0.37,
            y_scale: 0.11,
            amplitude: 1.5,
        };
        let mut coords = Vec::new();
        for plane in &planes {
            let mut batched = vec![0.25f32; plane.len()];
            stack.add_to_plane(&mut batched, plane, scale, &mut coords);
            let mut volume = vec![0.25f32; plane.len()];
            stack.add_to_volume(
                &mut volume,
                plane,
                scale.xz_scale,
                scale.y_scale,
                scale.amplitude,
            );
            let bits = |values: &[f32]| values.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&batched), bits(&volume), "{:?}", plane.min_block());
        }
    }
}
