use crate::fixture::{BLOCKS, SPECIAL, TABLES, TYPES, mob};
use glam::DVec3;
use mcrs_minecraft_pathfind::{
    GroundEvaluator, MalusTable, MobInputs, Path, PathSearch, PathStatus, SearchLimits,
    SearchRegion, SearchScratch, SearchStatus, find_path,
};
use mcrs_minecraft_physics::{PathType, TestWorld};
use mcrs_test_alloc::allocations;
use mcrs_voxel::BlockPos;

fn inputs() -> MobInputs {
    let mut inputs = mob(DVec3::new(0.5, 1.0, 0.5));
    inputs.on_ground = true;
    inputs
}

fn corridor() -> TestWorld {
    let mut world = TestWorld::new();
    world.fill(
        BlockPos::new(0, 0, 0),
        BlockPos::new(12, 0, 0),
        BLOCKS.stone,
    );
    world.build_masks(&TABLES.collision);
    world
}

#[test]
fn src_001_budgets_and_walked_limits_keep_the_best_frontier_node() {
    struct Case {
        budget: usize,
        length: f32,
        popped: usize,
        end: i32,
        status: PathStatus,
    }
    let world = corridor();
    let inputs = inputs();
    let region = SearchRegion::new(inputs.path.block_position, 16.0, -64..=319);
    let mut scratch = SearchScratch::default();
    let mut path = Path::default();
    for case in [
        Case {
            budget: 0,
            length: 16.0,
            popped: 0,
            end: 0,
            status: PathStatus::Partial,
        },
        Case {
            budget: 1,
            length: 16.0,
            popped: 0,
            end: 0,
            status: PathStatus::Partial,
        },
        Case {
            budget: 2,
            length: 16.0,
            popped: 1,
            end: 1,
            status: PathStatus::Partial,
        },
        Case {
            budget: 3,
            length: 16.0,
            popped: 2,
            end: 2,
            status: PathStatus::Partial,
        },
        Case {
            budget: 50,
            length: 0.0,
            popped: 1,
            end: 0,
            status: PathStatus::Partial,
        },
        Case {
            budget: 50,
            length: 1.0,
            popped: 1,
            end: 0,
            status: PathStatus::Partial,
        },
        Case {
            budget: 50,
            length: 2.0,
            popped: 2,
            end: 1,
            status: PathStatus::Partial,
        },
        Case {
            budget: 50,
            length: 16.0,
            popped: 6,
            end: 5,
            status: PathStatus::Reached,
        },
    ] {
        let mut evaluator =
            GroundEvaluator::new(&world, &TABLES, &TYPES, &inputs, &region, &mut scratch)
                .expect("evaluator");
        let mut search = PathSearch::new(
            &mut evaluator,
            &[BlockPos::new(5, 1, 0)],
            0,
            SearchLimits {
                length: case.length,
                budget: case.budget,
            },
        )
        .expect("search");
        assert_eq!(search.advance(usize::MAX), SearchStatus::Complete);
        assert_eq!(search.popped(), case.popped);
        search.write_path(&mut path).expect("path");
        assert_eq!(path.status, case.status);
        assert_eq!(
            path.nodes
                .iter()
                .map(|node| node.position)
                .collect::<Vec<_>>(),
            (0..=case.end)
                .map(|x| BlockPos::new(x, 1, 0))
                .collect::<Vec<_>>()
        );
        assert_eq!(path.next, 0);
    }
}

#[test]
fn src_004_unreachable_targets_choose_by_manhattan_then_count_then_position() {
    struct Case {
        targets: Vec<BlockPos>,
        expected: BlockPos,
        end: i32,
    }
    let world = corridor();
    let inputs = inputs();
    let region = SearchRegion::new(inputs.path.block_position, 32.0, -64..=319);
    let mut scratch = SearchScratch::default();
    let mut path = Path::default();
    for case in [
        Case {
            targets: vec![BlockPos::new(20, 1, 0)],
            expected: BlockPos::new(20, 1, 0),
            end: 12,
        },
        Case {
            targets: vec![BlockPos::new(15, 1, 0), BlockPos::new(-2, 1, 0)],
            expected: BlockPos::new(-2, 1, 0),
            end: 0,
        },
        Case {
            targets: vec![BlockPos::new(14, 1, 0), BlockPos::new(-2, 1, 0)],
            expected: BlockPos::new(-2, 1, 0),
            end: 0,
        },
        Case {
            targets: vec![BlockPos::new(-1, 1, 1), BlockPos::new(-2, 1, 0)],
            expected: BlockPos::new(-2, 1, 0),
            end: 0,
        },
    ] {
        let mut evaluator =
            GroundEvaluator::new(&world, &TABLES, &TYPES, &inputs, &region, &mut scratch)
                .expect("evaluator");
        find_path(
            &mut evaluator,
            &case.targets,
            0,
            SearchLimits {
                length: 32.0,
                budget: 512,
            },
            &mut path,
        )
        .expect("partial path");
        assert_eq!(path.status, PathStatus::Partial);
        assert_eq!(path.target, case.expected);
        assert_eq!(
            path.nodes.last().map(|node| node.position),
            Some(BlockPos::new(case.end, 1, 0))
        );
    }
}

#[test]
fn inv_002_wall_paths_pass_the_gap_and_every_step_is_an_evaluator_neighbour() {
    let mut world = TestWorld::new();
    world.fill(
        BlockPos::new(-2, 0, -4),
        BlockPos::new(8, 0, 4),
        BLOCKS.stone,
    );
    for z in -4..=4 {
        if z != 2 {
            world.fill(BlockPos::new(3, 1, z), BlockPos::new(3, 3, z), BLOCKS.stone);
        }
    }
    world.build_masks(&TABLES.collision);
    let inputs = inputs();
    let region = SearchRegion::new(inputs.path.block_position, 32.0, -64..=319);
    let mut scratch = SearchScratch::default();
    let mut path = Path::default();
    {
        let mut evaluator =
            GroundEvaluator::new(&world, &TABLES, &TYPES, &inputs, &region, &mut scratch)
                .expect("evaluator");
        find_path(
            &mut evaluator,
            &[BlockPos::new(6, 1, 0)],
            0,
            SearchLimits {
                length: 32.0,
                budget: 512,
            },
            &mut path,
        )
        .expect("gap path");
    }
    assert_eq!(path.status, PathStatus::Reached);
    assert!(
        path.nodes
            .iter()
            .any(|node| node.position == BlockPos::new(3, 1, 2)),
        "the wall can only be crossed at its gap"
    );
    assert!(
        path.nodes.iter().all(|node| region.contains(node.position)),
        "every path node stays in the search region"
    );
    for pair in path.nodes.windows(2) {
        let mut inputs = mob(pair[0].position.bottom_centre());
        inputs.on_ground = true;
        let mut evaluator =
            GroundEvaluator::new(&world, &TABLES, &TYPES, &inputs, &region, &mut scratch)
                .expect("evaluator");
        let start = evaluator.start();
        let mut neighbours = [None; 8];
        evaluator.neighbours(start, &mut neighbours);
        assert!(
            neighbours.into_iter().flatten().any(|id| scratch
                .node(id)
                .is_some_and(|node| node.position == pair[1].position)),
            "every path edge is accepted by the evaluator"
        );
    }
}

#[test]
fn src_003_magma_detours_and_lava_overrides_apply_the_mob_malus_table() {
    let mut detour = TestWorld::new();
    detour.fill(
        BlockPos::new(0, 0, 0),
        BlockPos::new(10, 0, 0),
        SPECIAL.id(PathType::Fire),
    );
    detour.fill(
        BlockPos::new(0, 0, 0),
        BlockPos::new(0, 0, 3),
        SPECIAL.id(PathType::Blocked),
    );
    detour.fill(
        BlockPos::new(10, 0, 0),
        BlockPos::new(10, 0, 3),
        SPECIAL.id(PathType::Blocked),
    );
    detour.fill(
        BlockPos::new(0, 0, 3),
        BlockPos::new(10, 0, 3),
        SPECIAL.id(PathType::Blocked),
    );
    detour.fill(
        BlockPos::new(1, 1, 1),
        BlockPos::new(9, 2, 2),
        SPECIAL.id(PathType::Blocked),
    );
    let mut lava = TestWorld::new();
    lava.fill(
        BlockPos::new(0, 0, 0),
        BlockPos::new(10, 0, 0),
        SPECIAL.id(PathType::Blocked),
    );
    lava.set(BlockPos::new(5, 1, 0), SPECIAL.id(PathType::Lava));
    struct Case {
        world: TestWorld,
        malus: MalusTable,
        status: PathStatus,
        detour: bool,
    }
    for mut case in [
        Case {
            world: detour,
            malus: MalusTable::default(),
            status: PathStatus::Reached,
            detour: true,
        },
        Case {
            world: lava.clone(),
            malus: MalusTable::default(),
            status: PathStatus::Partial,
            detour: false,
        },
        Case {
            world: lava,
            malus: MalusTable::new([(PathType::Lava, 8.0)]),
            status: PathStatus::Reached,
            detour: false,
        },
    ] {
        case.world.build_masks(&SPECIAL.tables.collision);
        let mut inputs = inputs();
        inputs.path.malus = case.malus;
        let region = SearchRegion::new(inputs.path.block_position, 32.0, -64..=319);
        let mut scratch = SearchScratch::default();
        let mut path = Path::default();
        let mut evaluator = GroundEvaluator::new(
            &case.world,
            &SPECIAL.tables,
            &SPECIAL.types,
            &inputs,
            &region,
            &mut scratch,
        )
        .expect("evaluator");
        find_path(
            &mut evaluator,
            &[BlockPos::new(10, 1, 0)],
            0,
            SearchLimits {
                length: 32.0,
                budget: 512,
            },
            &mut path,
        )
        .expect("path");
        assert_eq!(path.status, case.status);
        let positions: Vec<_> = path.nodes.iter().map(|node| node.position).collect();
        if case.detour {
            assert_eq!(path.nodes.len(), 17);
            assert!(
                positions.contains(&BlockPos::new(5, 1, 3)),
                "the longer stone route avoids magma"
            );
        } else if case.status == PathStatus::Reached {
            assert!(
                positions.contains(&BlockPos::new(5, 1, 0)),
                "the piglin override permits the lava node"
            );
        }
    }
}

#[test]
fn src_004_reached_paths_can_end_at_a_better_node_still_in_the_open_set() {
    let mut world = TestWorld::new();
    world.fill(
        BlockPos::new(-2, 0, -3),
        BlockPos::new(5, 0, 3),
        SPECIAL.id(PathType::Blocked),
    );
    world.set(BlockPos::new(3, 0, 0), SPECIAL.id(PathType::Fire));
    world.set(BlockPos::new(2, 0, 0), SPECIAL.id(PathType::Fire));
    world.build_masks(&SPECIAL.tables.collision);
    let mut inputs = inputs();
    inputs.path.malus = MalusTable::new([(PathType::FireInNeighbor, 0.0)]);
    let region = SearchRegion::new(inputs.path.block_position, 16.0, -64..=319);
    let mut scratch = SearchScratch::default();
    let mut path = Path::default();
    {
        let mut evaluator = GroundEvaluator::new(
            &world,
            &SPECIAL.tables,
            &SPECIAL.types,
            &inputs,
            &region,
            &mut scratch,
        )
        .expect("evaluator");
        find_path(
            &mut evaluator,
            &[BlockPos::new(3, 1, 0)],
            1,
            SearchLimits {
                length: 16.0,
                budget: 512,
            },
            &mut path,
        )
        .expect("reached path");
    }
    assert_eq!(path.status, PathStatus::Reached);
    assert_eq!(
        path.nodes.last().map(|node| node.position),
        Some(BlockPos::new(3, 1, 0))
    );
    let end = scratch
        .nodes()
        .iter()
        .find(|node| node.position == BlockPos::new(3, 1, 0))
        .expect("end node");
    assert!(
        !end.closed && end.heap_index.is_some(),
        "the heuristic best can remain open when another node reaches the target"
    );
}

#[test]
fn src_003_node_costs_match_known_f32_values() {
    let mut world = TestWorld::new();
    world.fill(
        BlockPos::new(-2, 0, -2),
        BlockPos::new(6, 0, 6),
        SPECIAL.id(PathType::Blocked),
    );
    world.set(BlockPos::new(2, 0, 2), SPECIAL.id(PathType::Fire));
    world.build_masks(&SPECIAL.tables.collision);
    let mut inputs = inputs();
    inputs.path.malus = MalusTable::new([(PathType::Fire, 8.0), (PathType::FireInNeighbor, 0.0)]);
    let region = SearchRegion::new(inputs.path.block_position, 16.0, -64..=319);
    let mut scratch = SearchScratch::default();
    let mut path = Path::default();
    {
        let mut evaluator = GroundEvaluator::new(
            &world,
            &SPECIAL.tables,
            &SPECIAL.types,
            &inputs,
            &region,
            &mut scratch,
        )
        .expect("evaluator");
        find_path(
            &mut evaluator,
            &[BlockPos::new(5, 1, 5)],
            0,
            SearchLimits {
                length: 16.0,
                budget: 3,
            },
            &mut path,
        );
    }
    let node = scratch
        .nodes()
        .iter()
        .find(|node| node.position == BlockPos::new(2, 1, 2))
        .expect("node");
    assert_eq!(node.g.to_bits(), 0x412d413d);
    assert_eq!(node.h.to_bits(), 0x40cba591);
}

#[test]
fn det_002_reuse_and_slices_preserve_paths_node_bits_and_warm_allocations() {
    let mut world = TestWorld::new();
    world.fill(
        BlockPos::new(-8, 0, -8),
        BlockPos::new(16, 0, 8),
        BLOCKS.stone,
    );
    world.build_masks(&TABLES.collision);
    let inputs = inputs();
    let region = SearchRegion::new(inputs.path.block_position, 32.0, -64..=319);
    let mut scratch = SearchScratch::default();
    let mut path = Path::default();
    let targets = [BlockPos::new(12, 1, 5), BlockPos::new(14, 1, -5)];
    let limits = SearchLimits {
        length: 32.0,
        budget: 512,
    };
    {
        let mut evaluator =
            GroundEvaluator::new(&world, &TABLES, &TYPES, &inputs, &region, &mut scratch)
                .expect("evaluator");
        find_path(&mut evaluator, &targets, 0, limits, &mut path).expect("path");
    }
    for node in &path.nodes {
        let searched = scratch
            .nodes()
            .iter()
            .find(|searched| searched.position == node.position)
            .expect("output node belongs to the search");
        assert_eq!(node, searched, "the path retains the complete node record");
    }
    let expected = path.clone();
    let expected_nodes = scratch.nodes().to_vec();
    for slice in [usize::MAX, 0, 1, 3, 7] {
        let before = allocations();
        {
            let mut evaluator =
                GroundEvaluator::new(&world, &TABLES, &TYPES, &inputs, &region, &mut scratch)
                    .expect("evaluator");
            let mut search = PathSearch::new(&mut evaluator, &targets, 0, limits).expect("search");
            if slice == 0 {
                assert_eq!(search.advance(0), SearchStatus::Pending);
                assert_eq!(search.popped(), 0);
            }
            while search.advance(slice.max(1)) == SearchStatus::Pending {}
            search.write_path(&mut path).expect("path");
        }
        let allocated = allocations() - before;
        assert_eq!(
            allocated, 0,
            "a warm search, including targets and output, must not allocate"
        );
        assert_eq!(path, expected);
        assert_eq!(scratch.nodes().len(), expected_nodes.len());
        for (node, expected) in scratch.nodes().iter().zip(&expected_nodes) {
            let bits = |node: &mcrs_minecraft_pathfind::Node| {
                [
                    node.g.to_bits(),
                    node.h.to_bits(),
                    node.f.to_bits(),
                    node.walked.to_bits(),
                    node.malus.to_bits(),
                ]
            };
            assert_eq!(bits(node), bits(expected));
            assert_eq!(node.position, expected.position);
            assert_eq!(node.kind, expected.kind);
            assert_eq!(node.previous, expected.previous);
            assert_eq!(node.closed, expected.closed);
            assert_eq!(node.heap_index, expected.heap_index);
        }
    }
}

#[test]
fn det_003_invalid_requests_clear_the_output_and_targets_are_sorted_as_a_set() {
    let world = corridor();
    let inputs = inputs();
    let region = SearchRegion::new(inputs.path.block_position, 16.0, -64..=319);
    let mut scratch = SearchScratch::default();
    let mut path = Path::default();
    let mut evaluator =
        GroundEvaluator::new(&world, &TABLES, &TYPES, &inputs, &region, &mut scratch)
            .expect("evaluator");
    let targets = [
        BlockPos::new(2, 1, 0),
        BlockPos::new(0, 2, 0),
        BlockPos::new(0, 1, 2),
        BlockPos::new(0, 1, -2),
        BlockPos::new(0, 1, -2),
    ];
    find_path(
        &mut evaluator,
        &targets,
        2,
        SearchLimits {
            length: 16.0,
            budget: 50,
        },
        &mut path,
    )
    .expect("reached at start");
    assert_eq!(path.target, BlockPos::new(0, 1, -2));
    assert_eq!(path.status, PathStatus::Reached);
    assert_eq!(
        path.nodes
            .iter()
            .map(|node| node.position)
            .collect::<Vec<_>>(),
        [BlockPos::new(0, 1, 0)]
    );
    assert_eq!(path.reach, 2);
    for length in [f32::NAN, f32::INFINITY, -1.0] {
        assert!(
            find_path(
                &mut evaluator,
                &targets,
                0,
                SearchLimits { length, budget: 50 },
                &mut path
            )
            .is_none(),
            "non-finite and negative lengths are invalid"
        );
        assert!(
            path.nodes.is_empty(),
            "an invalid request cannot leave a previous path in the output"
        );
    }
    assert!(
        find_path(
            &mut evaluator,
            &[],
            0,
            SearchLimits {
                length: 16.0,
                budget: 50
            },
            &mut path
        )
        .is_none(),
        "an empty target set has no path"
    );
}

#[test]
fn src_003_a_rejected_neighbour_still_gets_a_new_walked_distance() {
    let mut world = TestWorld::new();
    world.fill(
        BlockPos::new(-4, 0, -4),
        BlockPos::new(8, 0, 4),
        BLOCKS.stone,
    );
    world.build_masks(&TABLES.collision);
    let inputs = inputs();
    let region = SearchRegion::new(inputs.path.block_position, 16.0, -64..=319);
    let mut scratch = SearchScratch::default();
    let mut path = Path::default();
    {
        let mut evaluator =
            GroundEvaluator::new(&world, &TABLES, &TYPES, &inputs, &region, &mut scratch)
                .expect("evaluator");
        find_path(
            &mut evaluator,
            &[BlockPos::new(4, 1, 0)],
            0,
            SearchLimits {
                length: 16.0,
                budget: 3,
            },
            &mut path,
        )
        .expect("partial path");
    }
    let diagonal = scratch
        .nodes()
        .iter()
        .find(|node| node.position == BlockPos::new(1, 1, 1))
        .expect("diagonal node");
    assert_eq!(diagonal.g, 2.0_f32.sqrt());
    assert_eq!(diagonal.walked, 2.0);
    let previous = scratch
        .node(diagonal.previous.expect("start predecessor"))
        .expect("start node");
    assert_eq!(previous.position, BlockPos::new(0, 1, 0));
}
