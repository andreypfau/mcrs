use mcrs_minecraft_noise::interval::Interval;
use mcrs_minecraft_worldgen_density::aquifer_cells::AquiferCells;
use mcrs_minecraft_worldgen_density::aquifer_memory::AquiferMemory;
use mcrs_minecraft_worldgen_density::cell::corner_bounds;

use crate::{CellFill, CellLattice, FillBuffers, LatticePlanes, column_fluid_field};

use super::build_settings_router;

#[test]
fn a_lattice_node_does_not_depend_on_the_volume_around_it() {
    use glam::IVec3;
    use mcrs_minecraft_noise::sample_grid::SampleGrid;

    let router = build_settings_router("overworld", 777);
    let cell = router.cell_size().expect("the router has a cell lattice");
    let mut fill = FillBuffers::default();
    let mut planes = LatticePlanes::default();
    let inputs = router.cell_inputs();
    let min_y = router.noise.min_y;
    let rows = router.noise.height.get() as i32 / cell.y + 1;

    let mut whole =
        CellLattice::fill(&router, 0, 0, None, &mut fill, &mut planes).expect("the lattice fills");
    whole.extend(&router, &mut fill, &mut planes);
    let ws = &mut fill.ws;
    let part = SampleGrid::new(
        IVec3::new(4, rows, 4),
        IVec3::new(cell.x, min_y, cell.z),
        cell,
    );
    let mut values = vec![0.0f32; inputs.len() * part.len()];
    router
        .fill_nodes(ws, &part, inputs, &mut values)
        .expect("one row per node");

    let mut compared = 0;
    for k in 0..inputs.len() {
        for x in 0..4 {
            for z in 0..4 {
                for y in 0..rows {
                    let here = values[k * part.len() + part.index_unchecked(x, y, z)];
                    let there = whole.values
                        [k * whole.volume.len() + whole.volume.index_unchecked(x + 1, y, z + 1)];
                    assert_eq!(
                        here.to_bits(),
                        there.to_bits(),
                        "wrapper {k} at node {x},{y},{z}"
                    );
                    compared += 1;
                }
            }
        }
    }
    assert_eq!(compared, inputs.len() * 4 * 4 * rows as usize);
}

#[test]
fn a_lattice_borrowing_shorter_neighbour_planes_matches_a_lattice_filled_alone() {
    use glam::IVec3;
    use mcrs_minecraft_noise::sample_grid::SampleGrid;

    let router = build_settings_router("overworld", 845);
    let mut fill = FillBuffers::default();
    let mut planes = LatticePlanes::default();

    let mut west =
        CellLattice::fill(&router, 0, 0, None, &mut fill, &mut planes).expect("the lattice fills");
    let size = west.volume.size();
    west.volume = SampleGrid::new(
        IVec3::new(size.x, 3, size.z),
        west.volume.min_block(),
        west.cell,
    );
    west.compute(&router, &mut fill, &mut planes);
    let mut north = CellLattice::fill(&router, 16, -16, None, &mut fill, &mut planes)
        .expect("the lattice fills");
    north.extend(&router, &mut fill, &mut planes);

    let mut borrowing =
        CellLattice::fill(&router, 16, 0, None, &mut fill, &mut planes).expect("the lattice fills");
    borrowing.extend(&router, &mut fill, &mut planes);

    planes = LatticePlanes::default();
    let mut alone =
        CellLattice::fill(&router, 16, 0, None, &mut fill, &mut planes).expect("the lattice fills");
    alone.extend(&router, &mut fill, &mut planes);

    assert_eq!(borrowing.volume.size(), alone.volume.size());
    let differing = borrowing
        .values
        .iter()
        .zip(&alone.values)
        .filter(|(left, right)| left.to_bits() != right.to_bits())
        .count();
    assert_eq!(
        differing, 0,
        "lattice nodes differ from the lattice filled alone"
    );
}

mod exhaustive {
    use super::*;
    use glam::{IVec2, IVec3};

    fn check_cell(
        label: &str,
        min: IVec3,
        chunk: IVec2,
        bound: Interval,
        verdict: CellFill,
        dense: &[f32],
    ) -> u64 {
        for &density in dense {
            assert!(
                density >= bound.min() && density <= bound.max(),
                "[{label}] cell at {min} of chunk {chunk}: density {density:e} outside the bound [{:e}, {:e}]",
                bound.min(),
                bound.max()
            );
        }
        match verdict {
            CellFill::Mixed => 0,
            CellFill::Solid => {
                assert!(
                    dense.iter().all(|d| *d > 0.0),
                    "[{label}] cell at {min} settled solid but holds void"
                );
                1
            }
            _ => {
                assert!(
                    dense.iter().all(|d| *d <= 0.0),
                    "[{label}] cell at {min} settled empty but holds substance"
                );
                1
            }
        }
    }

    #[test]
    fn a_cell_bound_contains_every_density_inside_it() {
        use mcrs_minecraft_noise::sample_grid::SampleGrid;
        use mcrs_minecraft_worldgen_density::router::FINAL_DENSITY;

        const SIDE: i32 = 64;

        let router = build_settings_router("overworld", 845);
        let cell = router.cell_size().expect("the router has a cell lattice");
        let mut fill = FillBuffers::default();
        let mut planes = LatticePlanes::default();
        let mut memory = AquiferMemory::default();
        let mut dense = vec![0.0f32; (cell.x * cell.y * cell.z) as usize];
        let (mut cells, mut settled) = (0u64, 0u64);

        for (label, origin) in [("ocean", (0, 0)), ("inland", (40, 40))] {
            for i in 0..SIDE * SIDE {
                let (cx, cz) = (origin.0 + i % SIDE, origin.1 + i / SIDE);
                let mut lattice =
                    CellLattice::fill(&router, cx * 16, cz * 16, None, &mut fill, &mut planes)
                        .expect("the router has a cell lattice");
                lattice.extend(&router, &mut fill, &mut planes);
                let mut aquifer = AquiferCells::default();
                let mut fluid =
                    column_fluid_field(&router, &mut aquifer, cx * 16, cz * 16, &mut memory);
                fill.corners.resize(lattice.width, Interval::exact(0.0));
                let size = lattice.volume.size();
                let lattice_cells = (0..size.z - 1).flat_map(|z| {
                    (0..size.x - 1)
                        .flat_map(move |x| (0..size.y - 1).map(move |y| IVec3::new(x, y, z)))
                });
                for at in lattice_cells {
                    let verdict = lattice.classify(&router, at, &mut fluid, &mut fill);
                    corner_bounds(&lattice.values, &lattice.volume, at, &mut fill.corners);
                    let min = IVec3::new(
                        lattice.volume.block_x(at.x),
                        lattice.volume.block_y(at.y),
                        lattice.volume.block_z(at.z),
                    );
                    let Some(bound) = router.final_density_cell_bounds(
                        &fill.corners,
                        min,
                        min + cell - 1,
                        &mut fill.cell_terms,
                    ) else {
                        continue;
                    };

                    let volume = SampleGrid::dense(cell, min);
                    router
                        .program()
                        .fill(&mut fill.ws, &volume, FINAL_DENSITY, &mut dense);

                    cells += 1;
                    let chunk = IVec2::new(cx, cz);
                    settled += check_cell(label, min, chunk, bound, verdict, &dense);
                }
            }
        }
        println!("checked {cells} cells, {settled} of them settled");
        assert!(settled > 0, "no cell settled, so the bound went untested");
    }
}
