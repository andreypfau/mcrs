use crate::program::{NodeId, Program, Workspace};
use mcrs_minecraft_noise::sample_grid::SampleGrid;

#[derive(Debug, Clone, Copy)]
pub(crate) struct ClimatePlan {
    gather: NodeId,
    nodes: [NodeId; 6],
}

impl ClimatePlan {
    pub(crate) fn new(program: &mut Program, roots: [usize; 6]) -> Option<Self> {
        let nodes = roots.map(|root| program.root_node(root));
        let gather = program.gather(&nodes)?;
        Some(ClimatePlan { gather, nodes })
    }

    pub(crate) fn fill(
        self,
        program: &Program,
        ws: &mut Workspace,
        volume: &SampleGrid,
        out: &mut [f32],
    ) {
        program.fill_gathered(ws, volume, self.gather, &self.nodes, out);
    }
}
