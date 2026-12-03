use crate::block_jit::BlockJit;
use crate::cell_geometry::CellGeometry;
use crate::cell_jit::CellJit;
use crate::program::{NodeId, Program};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct JitKernels {
    pub cell_inputs: bool,
    pub final_density: bool,
}

pub(crate) struct XzGather {
    gather: NodeId,
    nodes: Box<[NodeId]>,
}

impl XzGather {
    pub(crate) fn gather(&self) -> NodeId {
        self.gather
    }

    pub(crate) fn nodes(&self) -> &[NodeId] {
        &self.nodes
    }
}

#[derive(Default)]
pub(crate) struct DensityJit {
    cell: Option<CellJit>,
    xz: Option<XzGather>,
    block: Option<BlockJit>,
}

impl DensityJit {
    pub(crate) fn compile(
        program: &mut Program,
        cell_inputs: &[NodeId],
        final_density: NodeId,
        geometry: CellGeometry,
    ) -> Self {
        let nodes = CellJit::xz_nodes(program, cell_inputs);
        let cell = CellJit::compile(program, cell_inputs, &nodes, geometry);
        let block = BlockJit::compile(program, final_density, geometry);
        let xz = match (&cell, nodes.is_empty()) {
            (Some(_), false) => program.gather(&nodes).map(|gather| XzGather {
                gather,
                nodes: nodes.into_boxed_slice(),
            }),
            _ => None,
        };
        Self { cell, xz, block }
    }

    pub(crate) fn kernels(&self) -> JitKernels {
        JitKernels {
            cell_inputs: self.cell.is_some(),
            final_density: self.block.is_some(),
        }
    }

    pub(crate) fn cell(&self) -> Option<&CellJit> {
        self.cell.as_ref()
    }

    pub(crate) fn xz(&self) -> Option<&XzGather> {
        self.xz.as_ref()
    }

    pub(crate) fn block(&self) -> Option<&BlockJit> {
        self.block.as_ref()
    }
}
