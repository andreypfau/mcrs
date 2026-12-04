use criterion::{Criterion, criterion_group, criterion_main};
use glam::DVec3;
use mcrs_minecraft_pathfind::{
    GroundEvaluator, MalusTable, MobInputs, Path, PathSearch, PathStatus, SearchLimits,
    SearchRegion, SearchScratch,
};
use mcrs_minecraft_physics::{Aabb, PathType, TestFixture};
use mcrs_voxel::{BlockPos, BlockStateId};
use std::hint::black_box;

#[path = "../tests/it/dense_world.rs"]
mod dense_world;
#[path = "../tests/it/fixture.rs"]
#[expect(
    dead_code,
    reason = "the bench shares the integration fixtures and uses a subset"
)]
mod fixture;

use dense_world::DenseWorld;

const LAYOUT_EXTENT: i32 = 40;
const MAZE_WALLS: [MazeWall; 4] = [
    MazeWall { x: 4, gap_z: 3 },
    MazeWall { x: 8, gap_z: -3 },
    MazeWall { x: 12, gap_z: 3 },
    MazeWall { x: 16, gap_z: -3 },
];
const HILL_PROFILE: [i32; 4] = [0, 1, 2, 1];

struct MazeWall {
    x: i32,
    gap_z: i32,
}

struct Scenario {
    name: &'static str,
    world: fn() -> DenseWorld,
    start_y: f64,
    width: f32,
    height: f32,
    target: BlockPos,
    budget: usize,
    expected_pops: usize,
    expected_status: PathStatus,
}

fn floor_world() -> DenseWorld {
    let mut world = DenseWorld::new(3);
    world.fill(
        BlockPos::new(-LAYOUT_EXTENT, 0, -LAYOUT_EXTENT),
        BlockPos::new(LAYOUT_EXTENT, 0, LAYOUT_EXTENT),
        fixture::SPECIAL.id(PathType::Blocked),
    );
    world
}

fn maze_world() -> DenseWorld {
    let mut world = floor_world();
    for wall in MAZE_WALLS {
        world.fill(
            BlockPos::new(wall.x, 1, -LAYOUT_EXTENT),
            BlockPos::new(wall.x, 3, LAYOUT_EXTENT),
            fixture::SPECIAL.id(PathType::Blocked),
        );
        world.fill(
            BlockPos::new(wall.x, 1, wall.gap_z),
            BlockPos::new(wall.x, 3, wall.gap_z),
            BlockStateId::AIR,
        );
    }
    world
}

fn hills_world() -> DenseWorld {
    let mut world = DenseWorld::new(3);
    for x in -LAYOUT_EXTENT..=LAYOUT_EXTENT {
        for z in -LAYOUT_EXTENT..=LAYOUT_EXTENT {
            let profile_index = x.div_euclid(2).rem_euclid(4) as usize;
            let height = HILL_PROFILE.get(profile_index).copied().unwrap_or(0)
                + z.div_euclid(3).rem_euclid(2);
            world.fill(
                BlockPos::new(x, 0, z),
                BlockPos::new(x, height, z),
                fixture::SPECIAL.id(PathType::Blocked),
            );
        }
    }
    world
}

fn danger_world(last_local_x: i32, last_local_z: i32) -> DenseWorld {
    let mut world = floor_world();
    for x in -LAYOUT_EXTENT..=LAYOUT_EXTENT {
        for z in -LAYOUT_EXTENT..=LAYOUT_EXTENT {
            let local_x = x.rem_euclid(10);
            let local_z = z.rem_euclid(10);
            if !(3..=last_local_x).contains(&local_x) || !(2..=last_local_z).contains(&local_z) {
                continue;
            }
            let (height, kind) = match (x.div_euclid(10) + z.div_euclid(10)).rem_euclid(4) {
                0 => (0, PathType::Fire),
                1 => (1, PathType::Damaging),
                2 => (0, PathType::Water),
                _ => (0, PathType::Lava),
            };
            world.set(BlockPos::new(x, height, z), fixture::SPECIAL.id(kind));
        }
    }
    world
}

fn shore_world() -> DenseWorld {
    let mut world = floor_world();
    world.fill(
        BlockPos::new(-LAYOUT_EXTENT, 1, -LAYOUT_EXTENT),
        BlockPos::new(2, 1, LAYOUT_EXTENT),
        fixture::SPECIAL.id(PathType::Blocked),
    );
    world.fill(
        BlockPos::new(3, 1, -LAYOUT_EXTENT),
        BlockPos::new(LAYOUT_EXTENT, 1, LAYOUT_EXTENT),
        fixture::SPECIAL.id(PathType::Water),
    );
    world
}

fn scenarios() -> [Scenario; 8] {
    let unreachable = BlockPos::new(0, 65, 0);
    [
        Scenario {
            name: "dense_floor_560",
            world: floor_world,
            start_y: 1.0,
            width: 0.6,
            height: 1.95,
            target: unreachable,
            budget: 561,
            expected_pops: 560,
            expected_status: PathStatus::Partial,
        },
        Scenario {
            name: "dense_floor_1508",
            world: floor_world,
            start_y: 1.0,
            width: 0.6,
            height: 1.95,
            target: unreachable,
            budget: 1509,
            expected_pops: 1508,
            expected_status: PathStatus::Partial,
        },
        Scenario {
            name: "dense_maze",
            world: maze_world,
            start_y: 1.0,
            width: 0.6,
            height: 1.95,
            target: BlockPos::new(18, 1, 0),
            budget: 1509,
            expected_pops: 229,
            expected_status: PathStatus::Reached,
        },
        Scenario {
            name: "dense_hills",
            world: hills_world,
            start_y: 1.0,
            width: 0.6,
            height: 1.95,
            target: unreachable,
            budget: 561,
            expected_pops: 560,
            expected_status: PathStatus::Partial,
        },
        Scenario {
            name: "dense_danger_10",
            world: || danger_world(4, 6),
            start_y: 1.0,
            width: 0.6,
            height: 1.95,
            target: unreachable,
            budget: 1509,
            expected_pops: 1508,
            expected_status: PathStatus::Partial,
        },
        Scenario {
            name: "dense_danger_30",
            world: || danger_world(7, 7),
            start_y: 1.0,
            width: 0.6,
            height: 1.95,
            target: unreachable,
            budget: 1509,
            expected_pops: 1508,
            expected_status: PathStatus::Partial,
        },
        Scenario {
            name: "dense_shore",
            world: shore_world,
            start_y: 2.0,
            width: 0.6,
            height: 1.95,
            target: unreachable,
            budget: 561,
            expected_pops: 560,
            expected_status: PathStatus::Partial,
        },
        Scenario {
            name: "dense_wide_floor_560",
            world: floor_world,
            start_y: 1.0,
            width: 1.4,
            height: 0.9,
            target: unreachable,
            budget: 561,
            expected_pops: 560,
            expected_status: PathStatus::Partial,
        },
    ]
}

#[expect(
    clippy::panic,
    reason = "a benchmark scenario must produce a valid search and path"
)]
fn bench_search_matrix(criterion: &mut Criterion) {
    for scenario in scenarios() {
        let mut world = (scenario.world)();
        world.build_masks(&fixture::SPECIAL.tables.collision);
        let limits = SearchLimits {
            length: 64.0,
            budget: scenario.budget,
        };
        let position = DVec3::new(0.5, scenario.start_y, 0.5);
        let mut inputs = MobInputs::new(
            TestFixture::query_entity(position),
            Aabb::of_body(position, scenario.width, scenario.height),
            scenario.width,
            scenario.height,
        );
        inputs.on_ground = true;
        inputs.path.malus = MalusTable::new([(PathType::Lava, 8.0)]);
        let region = SearchRegion::new(inputs.path.block_position, limits.length, -64..=319);
        let mut scratch = SearchScratch::default();
        let mut path = Path::default();
        let mut run = || {
            let mut evaluator = GroundEvaluator::new(
                &world,
                &fixture::SPECIAL.tables,
                &fixture::SPECIAL.types,
                &inputs,
                &region,
                &mut scratch,
            )?;
            let mut search = PathSearch::new(&mut evaluator, &[scenario.target], 0, limits)?;
            search.advance(usize::MAX);
            let status = search.write_path(&mut path)?.status;
            black_box(&path);
            Some((search.popped(), status))
        };
        let Some((popped, status)) = run() else {
            panic!(
                "the scenario {} must produce a search and a path",
                scenario.name
            );
        };
        assert_eq!(
            popped, scenario.expected_pops,
            "the workload must pop the named number of nodes"
        );
        assert_eq!(
            status, scenario.expected_status,
            "the workload must end with the named path status"
        );
        eprintln!("{}: {popped} pops, {status:?}", scenario.name);
        criterion.bench_function(scenario.name, |bench| bench.iter(&mut run));
    }
}

criterion_group!(search_matrix, bench_search_matrix);
criterion_main!(search_matrix);
