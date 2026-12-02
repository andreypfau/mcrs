use glam::IVec3;
use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_noise::sample_grid::SampleGrid;
use mcrs_minecraft_resource::rl;
use mcrs_minecraft_worldgen_density::aquifer::{FluidField, point_barrier};
use mcrs_minecraft_worldgen_density::aquifer_cells::AquiferCells;
use mcrs_minecraft_worldgen_density::aquifer_memory::AquiferMemory;
use mcrs_minecraft_worldgen_density::compile::build_router;
use mcrs_minecraft_worldgen_density::program::Workspace;
use mcrs_minecraft_worldgen_density::router::{
    FINAL_DENSITY, NoiseGeneratorSettings, NoiseRouter, RouterBlocks,
};
use mcrs_minecraft_worldgen_density::router_key::RouterBuild;
use mcrs_minecraft_worldgen_testing as corpus;

const BLOCKS: RouterBlocks = RouterBlocks {
    default_block: VoxelId(1),
    default_fluid: VoxelId(2),
    water: VoxelId(2),
    lava: VoxelId(3),
};

fn overworld(
    seed: u64,
    build: RouterBuild,
    edit: impl FnOnce(&mut serde_json::Value),
) -> NoiseRouter {
    let mut raw: serde_json::Value =
        corpus::read("noise_settings", &rl!("minecraft:overworld").to_buf());
    edit(&mut raw);
    let settings: NoiseGeneratorSettings = serde_json::from_value(raw).unwrap();
    build_router(
        &settings,
        &corpus::registry("density_function"),
        &corpus::registry("noise"),
        seed,
        build,
        BLOCKS,
    )
    .unwrap()
}

const COLUMNS: [(i32, i32); 3] = [(0, 0), (52, 36), (-118, -119)];

fn column_volume(router: &NoiseRouter, chunk_x: i32, chunk_z: i32) -> SampleGrid {
    SampleGrid::dense(
        IVec3::new(16, router.noise.height.get() as i32, 16),
        IVec3::new(chunk_x * 16, router.noise.min_y, chunk_z * 16),
    )
}

#[test]
fn lemmas_agree_with_the_search_block_for_block() {
    check_parity(&overworld(42, RouterBuild::default(), |_| {}));
}

mod exhaustive {
    use super::*;

    #[test]
    fn lemmas_agree_with_the_search_block_for_block() {
        for seed in [42u64, 2] {
            let router = overworld(seed, RouterBuild::default(), |_| {});
            check_parity(&router);
        }
    }
}

#[test]
fn a_surface_level_does_not_depend_on_the_volume_around_it() {
    let router = overworld(42, RouterBuild::default(), |_| {});
    let root = router.aquifer().unwrap().surface_level;
    let mut ws = Workspace::new();
    let mut compared = 0usize;
    for (chunk_x, chunk_z) in COLUMNS {
        let grid = SampleGrid::new(
            IVec3::new(27, 1, 19),
            IVec3::new(chunk_x * 16 - 48, 0, chunk_z * 16 - 16),
            IVec3::new(4, 1, 4),
        );
        let mut together = vec![0.0f32; grid.len()];
        router.program().fill(&mut ws, &grid, root, &mut together);
        for z in 0..grid.size().z {
            for x in 0..grid.size().x {
                let at = IVec3::new(grid.block_x(x), 0, grid.block_z(z));
                let mut alone = [0.0f32];
                router
                    .program()
                    .fill(&mut ws, &SampleGrid::point(at), root, &mut alone);
                assert_eq!(
                    alone[0].to_bits(),
                    together[grid.index_unchecked(x, 0, z)].to_bits(),
                    "quart column at {at}"
                );
                compared += 1;
            }
        }
    }
    assert_eq!(compared, COLUMNS.len() * 27 * 19);
}

#[test]
fn kept_aquifer_memory_does_not_change_a_field() {
    let first = overworld(42, RouterBuild::default(), |_| {});
    let second = overworld(2, RouterBuild::new(1), |_| {});
    let mut kept = AquiferMemory::default();
    let mut warm_cells = AquiferCells::default();
    warm_cells.cover(
        &first,
        column_volume(&first, -1, 0).min_block(),
        column_volume(&first, 1, 0).max_block(),
    );
    let mut checked = 0usize;
    for (router, (chunk_x, chunk_z)) in [
        (&first, (0, 0)),
        (&first, (-1, 0)),
        (&first, (1, 0)),
        (&first, (32, 0)),
        (&first, (1, 0)),
        (&second, (1, 0)),
        (&first, (0, 0)),
    ] {
        let volume = column_volume(router, chunk_x, chunk_z);
        let (min, max) = (volume.min_block(), volume.max_block());
        let mut cold_cells = AquiferCells::default();
        let mut warm = FluidField::new(router, &mut kept, &mut warm_cells, min, max);
        let mut cold = FluidField::new(
            router,
            &mut AquiferMemory::default(),
            &mut cold_cells,
            min,
            max,
        );
        let mut warm_ws = Workspace::new();
        let mut cold_ws = Workspace::new();
        for z in (min.z..=max.z).step_by(3) {
            for x in (min.x..=max.x).step_by(3) {
                for y in min.y..=max.y {
                    let got =
                        warm.substance(x, y, z, 0.0, &mut point_barrier(router, &mut warm_ws));
                    let want =
                        cold.substance(x, y, z, 0.0, &mut point_barrier(router, &mut cold_ws));
                    assert_eq!(got, want, "block {x},{y},{z} of column {chunk_x},{chunk_z}");
                    checked += 1;
                }
            }
        }
        warm.keep_memory(&mut kept);
    }
    assert_eq!(checked, 7 * 6 * 6 * first.noise.height.get() as usize);
}

#[test]
fn caches_filled_by_a_replaced_router_are_not_reused() {
    let mut router = overworld(42, RouterBuild::default(), |_| {});
    let volume = column_volume(&router, 0, 0);
    let (min, max) = (volume.min_block(), volume.max_block());
    let mut kept = AquiferMemory::default();
    let mut warm_cells = AquiferCells::default();
    let mut ws = Workspace::new();
    let mut warm = FluidField::new(&router, &mut kept, &mut warm_cells, min, max);
    for y in min.y..=max.y {
        warm.substance(0, y, 0, 0.0, &mut point_barrier(&router, &mut ws));
    }
    warm.keep_memory(&mut kept);
    router = overworld(42, RouterBuild::new(1), |raw| {
        let surface = raw["aquifers"]["surface_level"].take();
        raw["aquifers"]["surface_level"] = serde_json::json!({
            "type": "minecraft:mul",
            "left": 0.5,
            "right": surface,
        });
        raw["aquifers"]["fluid_level_floodedness"] = serde_json::json!(1.0);
    });
    let mut cold_cells = AquiferCells::default();
    let mut warm = FluidField::new(&router, &mut kept, &mut warm_cells, min, max);
    let mut cold = FluidField::new(
        &router,
        &mut AquiferMemory::default(),
        &mut cold_cells,
        min,
        max,
    );
    let mut cold_ws = Workspace::new();
    for y in min.y..=max.y {
        let got = warm.substance(0, y, 0, 0.0, &mut point_barrier(&router, &mut ws));
        let want = cold.substance(0, y, 0, 0.0, &mut point_barrier(&router, &mut cold_ws));
        assert_eq!(got, want, "block 0,{y},0");
    }
}

#[test]
fn a_louder_barrier_widens_the_shell_and_stays_exact() {
    let quiet = overworld(42, RouterBuild::default(), |_| {});
    let loud = overworld(42, RouterBuild::new(1), |raw| {
        let barrier = raw["aquifers"]["barrier"].take();
        raw["aquifers"]["barrier"] = serde_json::json!({
            "type": "minecraft:mul",
            "left": 2.0,
            "right": barrier,
        });
    });
    let margins = |router: &NoiseRouter| {
        let aquifer = router.aquifer().unwrap();
        (aquifer.margin_above, aquifer.margin_below)
    };
    assert_eq!(margins(&quiet), (5, 23));
    assert_eq!(margins(&loud), (5, 24));
    check_parity(&loud);
}

fn zxy(min: IVec3, max: IVec3) -> impl Iterator<Item = IVec3> {
    (min.z..=max.z).flat_map(move |z| {
        (min.x..=max.x).flat_map(move |x| (min.y..=max.y).map(move |y| IVec3::new(x, y, z)))
    })
}

fn check_parity(router: &NoiseRouter) {
    let mut ws = Workspace::new();
    let cell = router.cell_size().unwrap();
    let mut checked = 0usize;
    let mut settled_cells = 0usize;
    for (chunk_x, chunk_z) in COLUMNS {
        let volume = column_volume(router, chunk_x, chunk_z);
        let mut density = vec![0.0f32; volume.len()];
        router
            .program()
            .fill(&mut ws, &volume, FINAL_DENSITY, &mut density);
        let (mut oracle_cells, mut fast_cells) = (AquiferCells::default(), AquiferCells::default());
        let mut oracle = FluidField::new(
            router,
            &mut AquiferMemory::default(),
            &mut oracle_cells,
            volume.min_block(),
            volume.max_block(),
        );
        let mut fast = FluidField::new(
            router,
            &mut AquiferMemory::default(),
            &mut fast_cells,
            volume.min_block(),
            volume.max_block(),
        );
        let mut oracle_ws = Workspace::new();
        let mut fast_ws = Workspace::new();

        for IVec3 { x, y, z } in zxy(IVec3::ZERO, volume.size() - IVec3::ONE) {
            let at = IVec3::new(volume.block_x(x), volume.block_y(y), volume.block_z(z));
            let d = f64::from(density[volume.index_unchecked(x, y, z)]);
            for d in [d.min(0.0), 0.0] {
                let want = oracle.substance(
                    at.x,
                    at.y,
                    at.z,
                    d,
                    &mut point_barrier(router, &mut oracle_ws),
                );
                let got = fast.substance_settled(
                    at.x,
                    at.y,
                    at.z,
                    d,
                    &mut point_barrier(router, &mut fast_ws),
                );
                assert_eq!(got, want, "block {at} with d={d}");
                checked += 1;
            }
        }

        for cell_pos in zxy(IVec3::ZERO, volume.size() / cell - IVec3::ONE) {
            let min = volume.min_block() + cell_pos * cell;
            let max = min + cell - IVec3::ONE;
            let Some(settled) = fast.settle(min, max) else {
                continue;
            };
            settled_cells += 1;
            for IVec3 { x, y, z } in zxy(min, max) {
                let want =
                    oracle.substance(x, y, z, 0.0, &mut point_barrier(router, &mut oracle_ws));
                assert_eq!(
                    Some(settled.at(y)),
                    want,
                    "cell {min}..{max} settled {settled:?}, block ({x}, {y}, {z})"
                );
            }
        }
    }
    assert_eq!(checked, 2 * 3 * 16 * 16 * 384);
    assert!(settled_cells > 1500, "only {settled_cells} cells settled");
}
