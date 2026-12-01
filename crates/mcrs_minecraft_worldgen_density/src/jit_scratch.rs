use crate::cell_geometry::CellGeometry;
use mcrs_minecraft_noise::sample_grid::SampleGrid;

#[derive(Default)]
pub(crate) struct JitScratch {
    xz: Vec<f32>,
    scratch: Vec<f32>,
    out: Vec<f32>,
    column_xz: Vec<f64>,
    corners: Vec<f32>,
}

pub(crate) struct KernelBuffers<'s> {
    pub(crate) xz_inputs: &'s [f32],
    pub(crate) scratch: &'s mut [f32],
    pub(crate) out: &'s mut [f32],
    pub(crate) column_xz: &'s [f64],
}

impl JitScratch {
    pub(crate) fn xz_inputs(&mut self, len: usize) -> &mut [f32] {
        self.xz.clear();
        self.xz.resize(len, 0.0);
        &mut self.xz
    }

    pub(crate) fn corners_mut(&mut self, len: usize) -> &mut [f32] {
        self.corners.clear();
        self.corners.resize(len, 0.0);
        &mut self.corners
    }

    pub(crate) fn place_columns(&mut self, volume: &SampleGrid, geometry: CellGeometry) {
        let size = volume.size();
        let min = volume.min_block();
        self.column_xz.clear();
        for z in 0..size.z {
            for x in 0..size.x {
                self.column_xz.push(f64::from(min.x + geometry.cell_xz * x));
                self.column_xz.push(f64::from(min.z + geometry.cell_xz * z));
            }
        }
    }

    pub(crate) fn buffers(&mut self, scratch_len: usize, out_len: usize) -> KernelBuffers<'_> {
        if self.scratch.len() < scratch_len {
            self.scratch.resize(scratch_len, 0.0);
        }
        if self.out.len() < out_len {
            self.out.resize(out_len, 0.0);
        }
        KernelBuffers {
            xz_inputs: &self.xz,
            scratch: &mut self.scratch,
            out: &mut self.out,
            column_xz: &self.column_xz,
        }
    }
}
