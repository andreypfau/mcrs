use crate::Noise;
use crate::gradient::GradientNoise;
use crate::interval::Interval;
use crate::jmath::mul_add;
#[cfg(feature = "fast")]
use crate::perlin::ScaledPoints;
use crate::perlin::{LegacyPerlin2dNoise, PerlinNoise};
use crate::sample_grid::SampleGrid;
use crate::simplex::SimplexNoise;

#[derive(Clone, Debug, PartialEq)]
pub struct Layer<N> {
    noise: N,
    frequency: f64,
    amplitude: f32,
}

impl<N> Layer<N> {
    pub fn noise(&self) -> &N {
        &self.noise
    }

    pub fn frequency(&self) -> f64 {
        self.frequency
    }

    pub fn amplitude(&self) -> f32 {
        self.amplitude
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NoiseStack<N> {
    layers: Box<[Layer<N>]>,
    range: Interval,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Octave {
    Perlin(PerlinNoise),
    Perlin2d(LegacyPerlin2dNoise),
    Simplex(SimplexNoise),
}

impl Noise for Octave {
    fn range(&self) -> Interval {
        match self {
            Self::Perlin(n) => n.range(),
            Self::Perlin2d(n) => n.range(),
            Self::Simplex(n) => n.range(),
        }
    }

    #[inline]
    fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        match self {
            Self::Perlin(n) => n.get(x, y, z),
            Self::Perlin2d(n) => n.get(x, y, z),
            Self::Simplex(n) => n.get(x, y, z),
        }
    }

    #[inline]
    fn get_column(&self, x: f64, z: f64, ys: &[f64], out: &mut [f32]) {
        match self {
            Self::Perlin(n) => n.get_column(x, z, ys, out),
            Self::Perlin2d(n) => n.get_column(x, z, ys, out),
            Self::Simplex(n) => n.get_column(x, z, ys, out),
        }
    }

    fn add_to_volume(
        &self,
        out: &mut [f32],
        volume: &SampleGrid,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        match self {
            Self::Perlin(n) => n.add_to_volume(out, volume, xz_scale, y_scale, amplitude),
            Self::Perlin2d(n) => n.add_to_volume(out, volume, xz_scale, y_scale, amplitude),
            Self::Simplex(n) => n.add_to_volume(out, volume, xz_scale, y_scale, amplitude),
        }
    }
}

impl NoiseStack<PerlinNoise> {
    pub fn fill_legacy_grid(
        &self,
        out: &mut [f32],
        offset: [f64; 3],
        size: [usize; 3],
        scale: [f64; 3],
    ) {
        out.fill(0.0);
        for layer in &self.layers {
            let f = layer.frequency;
            layer.noise.legacy_fill(
                out,
                offset,
                size,
                [scale[0] * f, scale[1] * f, scale[2] * f],
                layer.amplitude,
            );
        }
    }
}

pub fn beta_fbm<N: Noise>(
    lattices: Vec<Option<GradientNoise>>,
    layer: impl Fn(GradientNoise) -> N,
) -> NoiseStack<N> {
    let mut stack = NoiseStack::builder();
    let mut frequency = 1.0f64;
    for lattice in lattices.into_iter().rev() {
        if let Some(lattice) = lattice {
            stack.add(layer(lattice), frequency, (1.0 / frequency) as f32);
        }
        frequency *= 0.5;
    }
    stack.build()
}

#[derive(Default)]
pub struct ColumnScratch {
    scaled: Vec<f64>,
    layer: Vec<f32>,
}

impl<N: Noise> NoiseStack<N> {
    pub fn builder() -> Builder<N> {
        Builder(Vec::new())
    }

    pub fn range(&self) -> Interval {
        self.range
    }

    pub fn layers(&self) -> &[Layer<N>] {
        &self.layers
    }

    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }

    pub fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        let mut value = 0.0f32;
        for layer in &self.layers {
            let f = layer.frequency;
            value = mul_add(layer.amplitude, layer.noise.get(x * f, y * f, z * f), value);
        }
        value
    }

    pub fn fill_column(
        &self,
        out: &mut [f32],
        x: f64,
        z: f64,
        ys: &[f64],
        scratch: &mut ColumnScratch,
    ) {
        out.fill(0.0);
        scratch.resize(ys.len());
        for layer in &self.layers {
            let f = layer.frequency;
            for (slot, &y) in scratch.scaled.iter_mut().zip(ys) {
                *slot = y * f;
            }
            layer
                .noise
                .get_column(x * f, z * f, &scratch.scaled, &mut scratch.layer);
            for (slot, &sampled) in out.iter_mut().zip(scratch.layer.iter()) {
                *slot = mul_add(layer.amplitude, sampled, *slot);
            }
        }
    }

    #[cfg_attr(
        mcrs_lint,
        expect(
            mcrs::too_many_arguments,
            reason = "independent inputs of one stack evaluation"
        )
    )]
    pub fn fill_column_at(
        &self,
        out: &mut [f32],
        block_x: i32,
        block_z: i32,
        volume: &SampleGrid,
        xz_scale: f64,
        y_scale: f64,
        scratch: &mut ColumnScratch,
    ) {
        let heights = (0..out.len() as i32).map(|i| volume.block_y(i));
        self.fill_at(out, block_x, block_z, heights, xz_scale, y_scale, scratch);
    }

    #[cfg_attr(
        mcrs_lint,
        expect(
            mcrs::too_many_arguments,
            reason = "independent inputs of one stack evaluation"
        )
    )]
    pub(crate) fn fill_heights_at(
        &self,
        out: &mut [f32],
        block_x: i32,
        block_z: i32,
        heights: &[i32],
        xz_scale: f64,
        y_scale: f64,
        scratch: &mut ColumnScratch,
    ) {
        let heights = heights.iter().copied();
        self.fill_at(out, block_x, block_z, heights, xz_scale, y_scale, scratch);
    }

    #[cfg_attr(
        mcrs_lint,
        expect(
            mcrs::too_many_arguments,
            reason = "independent inputs of one stack evaluation"
        )
    )]
    #[inline]
    fn fill_at(
        &self,
        out: &mut [f32],
        block_x: i32,
        block_z: i32,
        heights: impl Iterator<Item = i32> + Clone,
        xz_scale: f64,
        y_scale: f64,
        scratch: &mut ColumnScratch,
    ) {
        out.fill(0.0);
        scratch.resize(out.len());
        for layer in &self.layers {
            let f = layer.frequency;
            let layer_xz = xz_scale * f;
            let layer_y = y_scale * f;
            for (slot, height) in scratch.scaled.iter_mut().zip(heights.clone()) {
                *slot = height as f64 * layer_y;
            }
            layer.noise.get_column(
                block_x as f64 * layer_xz,
                block_z as f64 * layer_xz,
                &scratch.scaled,
                &mut scratch.layer,
            );
            for (slot, &sampled) in out.iter_mut().zip(scratch.layer.iter()) {
                *slot = mul_add(layer.amplitude, sampled, *slot);
            }
        }
    }

    pub fn add_to_volume(
        &self,
        out: &mut [f32],
        volume: &SampleGrid,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        for layer in &self.layers {
            layer.noise.add_to_volume(
                out,
                volume,
                xz_scale * layer.frequency,
                y_scale * layer.frequency,
                amplitude * layer.amplitude,
            );
        }
    }
}

impl NoiseStack<Octave> {
    pub fn fill_points(&self, out: &mut [f32], xs: &[f64], ys: &[f64], zs: &[f64]) {
        out.fill(0.0);
        for layer in &self.layers {
            let frequency = layer.frequency;
            #[cfg(feature = "fast")]
            if let Octave::Perlin(perlin) = &layer.noise {
                let points = ScaledPoints {
                    xs,
                    ys,
                    zs,
                    scale: [frequency; 3],
                };
                perlin.add_points(out, &points, layer.amplitude);
                continue;
            }
            let points = xs.iter().zip(ys).zip(zs);
            for (slot, ((&x, &y), &z)) in out.iter_mut().zip(points) {
                let sampled = layer.noise.get(x * frequency, y * frequency, z * frequency);
                *slot = mul_add(layer.amplitude, sampled, *slot);
            }
        }
    }

    #[cfg(feature = "fast")]
    pub fn add_to_plane(
        &self,
        out: &mut [f32],
        plane: &SampleGrid,
        scale: PlaneScale,
        coords: &mut Vec<f64>,
    ) {
        let PlaneScale {
            xz_scale,
            y_scale,
            amplitude,
        } = scale;
        let size = plane.size();
        let count = out.len();
        coords.clear();
        for _ in 0..size.z {
            coords.extend((0..size.x).map(|ix| f64::from(plane.block_x(ix))));
        }
        coords.extend((0..count).map(|_| f64::from(plane.block_y(0))));
        for iz in 0..size.z {
            coords.extend((0..size.x).map(|_| f64::from(plane.block_z(iz))));
        }
        let (xs, rest) = coords.split_at(count.min(coords.len()));
        let (ys, zs) = rest.split_at(count.min(rest.len()));
        for layer in &self.layers {
            let layer_xz = xz_scale * layer.frequency;
            let layer_y = y_scale * layer.frequency;
            let layer_amplitude = amplitude * layer.amplitude;
            if let Octave::Perlin(perlin) = &layer.noise {
                let points = ScaledPoints {
                    xs,
                    ys,
                    zs,
                    scale: [layer_xz, layer_y, layer_xz],
                };
                perlin.add_points(out, &points, layer_amplitude);
                continue;
            }
            layer
                .noise
                .add_to_volume(out, plane, layer_xz, layer_y, layer_amplitude);
        }
    }
}

#[cfg(feature = "fast")]
#[derive(Debug, Clone, Copy)]
pub struct PlaneScale {
    pub xz_scale: f64,
    pub y_scale: f64,
    pub amplitude: f32,
}

impl ColumnScratch {
    fn resize(&mut self, len: usize) {
        self.scaled.clear();
        self.scaled.resize(len, 0.0);
        self.layer.clear();
        self.layer.resize(len, 0.0);
    }
}

pub struct Builder<N>(Vec<Layer<N>>);

impl<N: Noise> Builder<N> {
    pub fn add(&mut self, noise: N, frequency: f64, amplitude: f32) -> &mut Self {
        self.0.push(Layer {
            noise,
            frequency,
            amplitude,
        });
        self
    }

    pub fn build(self) -> NoiseStack<N> {
        let mut range = Interval::exact(0.0);
        for layer in &self.0 {
            range = range + layer.noise.range() * Interval::exact(layer.amplitude);
        }
        NoiseStack {
            layers: self.0.into_boxed_slice(),
            range,
        }
    }

    pub fn build_with_range(self, range: Interval) -> NoiseStack<N> {
        NoiseStack {
            layers: self.0.into_boxed_slice(),
            range,
        }
    }
}

impl<N> NoiseStack<N> {
    #[cfg(test)]
    pub(crate) fn amplitudes(&self) -> Vec<f32> {
        self.layers.iter().map(|l| l.amplitude).collect()
    }

    #[cfg(test)]
    pub(crate) fn layer(&self, index: usize) -> (&N, f64, f32) {
        let layer = &self.layers[index];
        (&layer.noise, layer.frequency, layer.amplitude)
    }
}
