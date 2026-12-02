use criterion::{Criterion, criterion_group, criterion_main};
use glam::DVec3;
use mcrs_minecraft_pathfind::{
    GroundEvaluator, MalusTable, Path, PathSearch, SearchLimits, SearchRegion, SearchScratch,
};
use mcrs_minecraft_physics::{PathType, TestWorld};
use mcrs_voxel::BlockPos;
use std::hint::black_box;

#[path = "../tests/it/fixture.rs"]
#[expect(
    dead_code,
    reason = "the bench shares the integration fixtures and uses a subset"
)]
mod fixture;

#[expect(
    clippy::expect_used,
    reason = "benchmark fixtures must produce valid searches and paths"
)]
fn bench_search(criterion: &mut Criterion) {
    struct Scenario {
        name: &'static str,
        radius: i32,
        start_x: i32,
        target: BlockPos,
        floor: PathType,
        limits: SearchLimits,
        expected_pops: Option<usize>,
    }
    for scenario in [
        Scenario {
            name: "pops_560",
            radius: 40,
            start_x: 0,
            target: BlockPos::new(0, 65, 0),
            floor: PathType::Blocked,
            limits: SearchLimits {
                length: 64.0,
                budget: 561,
            },
            expected_pops: Some(560),
        },
        Scenario {
            name: "pops_1508",
            radius: 40,
            start_x: 0,
            target: BlockPos::new(0, 65, 0),
            floor: PathType::Blocked,
            limits: SearchLimits {
                length: 64.0,
                budget: 1509,
            },
            expected_pops: Some(1508),
        },
        Scenario {
            name: "synthetic_magma_edge_to_centre",
            radius: 8,
            start_x: 8,
            target: BlockPos::new(0, 1, 0),
            floor: PathType::Fire,
            limits: SearchLimits {
                length: 35.0,
                budget: 560,
            },
            expected_pops: None,
        },
    ] {
        let mut world = TestWorld::new();
        world.fill(
            BlockPos::new(-scenario.radius, 0, -scenario.radius),
            BlockPos::new(scenario.radius, 0, scenario.radius),
            fixture::SPECIAL.id(scenario.floor),
        );
        world.build_masks(&fixture::SPECIAL.tables.collision);
        let position = DVec3::new(f64::from(scenario.start_x) + 0.5, 1.0, 0.5);
        let mut inputs = fixture::mob(position);
        inputs.on_ground = true;
        inputs.path.malus = MalusTable::new([(PathType::Lava, 8.0)]);
        let region = SearchRegion::new(
            inputs.path.block_position,
            scenario.limits.length,
            -64..=319,
        );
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
            )
            .expect("valid benchmark evaluator");
            let mut search =
                PathSearch::new(&mut evaluator, &[scenario.target], 0, scenario.limits)
                    .expect("valid benchmark search");
            search.advance(usize::MAX);
            search.write_path(&mut path).expect("benchmark path");
            black_box(&path);
            search.popped()
        };
        let popped = run();
        if let Some(expected) = scenario.expected_pops {
            assert_eq!(
                popped, expected,
                "the workload must pop the named number of nodes"
            );
        }
        eprintln!("{}: {popped} pops", scenario.name);
        criterion.bench_function(scenario.name, |bench| bench.iter(&mut run));
    }
}

criterion_group!(search, bench_search);
criterion_main!(search);
