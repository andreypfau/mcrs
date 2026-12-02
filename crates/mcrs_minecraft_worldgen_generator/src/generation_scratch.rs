use crate::ColumnBlocks;
use crate::column_caches::ColumnCaches;
use crate::feature_program::RunScratch;
use crate::ring_cubes::RingCubes;
use mcrs_minecraft_worldgen_feature::placer::PlacerScratch;
use mcrs_minecraft_worldgen_surface::MaterialScratch;
use mcrs_voxel::ColumnPos;

pub struct GenerationScratch {
    pub(crate) column: ColumnBlocks,
    pub(crate) caches: ColumnCaches,
    pub(crate) material: MaterialScratch,
    pub(crate) decoration: DecorationScratch,
    pub(crate) cubes: RingCubes,
}

impl Default for GenerationScratch {
    fn default() -> Self {
        GenerationScratch {
            column: ColumnBlocks::new(&[]),
            caches: ColumnCaches::default(),
            material: MaterialScratch::default(),
            decoration: DecorationScratch::default(),
            cubes: RingCubes::default(),
        }
    }
}

impl GenerationScratch {
    #[must_use]
    pub fn warm_columns(&self, columns: impl IntoIterator<Item = ColumnPos>) -> usize {
        columns
            .into_iter()
            .filter(|col| self.caches.planes.holds_corner(*col))
            .count()
    }
}

#[derive(Default)]
pub struct DecorationScratch {
    pub(crate) placer: PlacerScratch,
    pub(crate) pool: RunScratch,
}
