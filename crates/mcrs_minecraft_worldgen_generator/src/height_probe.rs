use crate::probe_lattice::ProbeLattice;
use mcrs_minecraft_worldgen_density::aquifer_memory::AquiferMemory;
use mcrs_minecraft_worldgen_density::program::Workspace;

#[derive(Default)]
pub struct HeightProbe {
    pub(crate) ws: Workspace,
    pub(crate) lattice: ProbeLattice,
    pub(crate) aquifer: AquiferMemory,
}
