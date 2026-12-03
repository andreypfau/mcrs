use crate::LatticePlanes;
use mcrs_minecraft_biome::zoom::FiddleCache;
use mcrs_minecraft_worldgen_density::aquifer_memory::AquiferMemory;

#[derive(Default)]
pub struct ColumnCaches {
    pub(crate) planes: LatticePlanes,
    pub(crate) aquifer: AquiferMemory,
    pub(crate) fiddle: FiddleCache,
}
