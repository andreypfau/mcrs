use glam::DVec3;
use mcrs_minecraft_brain::PathIntent;
use mcrs_minecraft_brain::Ticket;
use mcrs_minecraft_mob_control::BodyFlags;
use mcrs_minecraft_mob_control::Follower;
use mcrs_minecraft_mob_control::PathAcceptance;
use mcrs_minecraft_mob_control::PathEnd;
use mcrs_minecraft_mob_control::PathResult;
use mcrs_minecraft_physics::PathType;
use mcrs_test_alloc::allocations;
use mcrs_voxel::BlockPos;

use super::fixture;
use super::fixture::path;

#[test]
fn fol_001_several_nodes_advance_one_at_a_time_and_use_the_wanted_floor_and_body_width() {
    for width in [0.6, 2.0] {
        let mut input = fixture::input(DVec3::new(0.5, 0.0, 0.5));
        input.body.width = width;
        let mut follower = Follower::default();
        let route = path([
            BlockPos::new(0, 0, 0),
            BlockPos::new(1, 0, 0),
            BlockPos::new(2, 1, 0),
        ]);
        assert_eq!(
            follower.accept(
                PathResult::Search(route.clone()),
                Ticket(1),
                1.5,
                &input,
                |_| false,
                |_| false
            ),
            PathAcceptance::Changed
        );
        let offset = if width < 1.0 { 0.5 } else { 1.5 };
        let wanted = follower
            .step_with(
                &input,
                |_| false,
                |point| {
                    assert_eq!(
                        point,
                        BlockPos::new((1.0 + offset) as i32, 0, offset as i32)
                    );
                    Some(0.75)
                },
            )
            .wanted
            .unwrap();
        assert_eq!(follower.path().unwrap().next, 1);
        assert_eq!(wanted.position, DVec3::new(1.0 + offset, 0.75, offset));
        assert_eq!(wanted.speed_modifier, 1.5);
        input.position = DVec3::new(1.5, 0.0, 0.5);
        assert_eq!(
            follower.step(&input).wanted.unwrap().position,
            DVec3::new(2.0 + offset, 1.0, offset)
        );
        input.position = DVec3::new(2.5, 1.0, 0.5);
        assert_eq!(follower.step(&input).ended, Some(PathEnd::Done));
        assert_eq!(follower.end_reason(), Some(PathEnd::Done));
        assert_eq!(
            follower.accept(
                PathResult::Search(route),
                Ticket(2),
                1.0,
                &input,
                |_| false,
                |_| false
            ),
            PathAcceptance::Changed
        );
        assert_eq!(follower.path().unwrap().next, 0);
        assert_eq!(follower.end_reason(), None);
    }
}

#[test]
fn fol_002_corner_cutting_obeys_path_types_distances_and_normalization() {
    struct Case {
        x: f64,
        after_x: i32,
        advances: bool,
    }
    for kind in [
        PathType::Walkable,
        PathType::FireInNeighbor,
        PathType::DamagingInNeighbor,
        PathType::WalkableDoor,
    ] {
        for case in [
            Case {
                x: 1.1,
                after_x: 1,
                advances: true,
            },
            Case {
                x: 0.0,
                after_x: 1,
                advances: false,
            },
            Case {
                x: 1.8,
                after_x: 1,
                advances: false,
            },
            Case {
                x: 2.6,
                after_x: 3,
                advances: false,
            },
            Case {
                x: 1.5,
                after_x: 1,
                advances: false,
            },
            Case {
                x: 1.5 - 5e-6,
                after_x: 1,
                advances: false,
            },
            Case {
                x: 1.5 - 2e-5,
                after_x: 1,
                advances: true,
            },
        ] {
            let input = fixture::input(DVec3::new(case.x, 0.0, 0.5));
            let mut route = path([BlockPos::new(0, 0, 0), BlockPos::new(case.after_x, 0, 0)]);
            route.nodes[0].kind = kind;
            let mut follower = fixture::following(route, &input);
            follower.step(&input);
            let advances = case.advances && kind == PathType::Walkable;
            assert_eq!(
                follower.path().unwrap().next,
                usize::from(advances),
                "kind {kind:?}, x {}",
                case.x
            );
        }
    }
}

#[test]
fn fol_002_reaching_uses_strict_width_and_height_limits_and_the_raw_mob_height() {
    for (width, limit) in [(0.6_f32, 0.44999998807907104_f64), (1.0_f32, 0.5_f64)] {
        for (dx, y, reaches) in [
            (limit, 0.0, false),
            (limit - 1e-6, 0.8, true),
            (0.0, 1.0, false),
        ] {
            let mut input = fixture::input(DVec3::new(0.5 + dx, y, 0.5));
            input.body.width = width;
            let mut follower = fixture::following(path([BlockPos::new(0, 0, 0)]), &input);
            assert_eq!(
                follower.step(&input).ended,
                reaches.then_some(PathEnd::Done)
            );
        }
    }
}

#[test]
fn fol_001_airborne_advances_use_rounded_temporary_height_and_the_width_adjusted_node_point() {
    for width in [0.6, 2.0] {
        for y in [0.49, 0.5] {
            let coordinate = if width < 1.0 { 0.5 } else { 1.5 };
            let mut input = fixture::input(DVec3::new(coordinate, y, coordinate));
            input.flags = BodyFlags::NONE;
            input.body.width = width;
            let mut follower = fixture::following(
                path([BlockPos::new(0, 0, 0), BlockPos::new(10, 0, 0)]),
                &input,
            );
            follower.step(&input);
            assert_eq!(follower.path().unwrap().next, usize::from(y == 0.5));
        }
    }
}

#[test]
fn fol_001_floatable_columns_supply_temporary_height_with_a_sixteen_block_scan_limit() {
    struct Case {
        can_float: bool,
        fluid_height: i32,
        last_tick: u64,
    }
    for case in [
        Case {
            can_float: false,
            fluid_height: 4,
            last_tick: 254,
        },
        Case {
            can_float: true,
            fluid_height: 0,
            last_tick: 254,
        },
        Case {
            can_float: true,
            fluid_height: 1,
            last_tick: 254,
        },
        Case {
            can_float: true,
            fluid_height: 4,
            last_tick: 180,
        },
        Case {
            can_float: true,
            fluid_height: 16,
            last_tick: 742,
        },
        Case {
            can_float: true,
            fluid_height: 17,
            last_tick: 300,
        },
    ] {
        let mut input = fixture::input(DVec3::new(0.5, 0.6, 0.5));
        input.speed = 1.0;
        if case.can_float {
            input.flags = input.flags.union(BodyFlags::CAN_FLOAT);
        }
        let fluid = |at: BlockPos| {
            assert_eq!((at.x, at.z), (0, 0));
            at.y < case.fluid_height
        };
        let mut follower = Follower::default();
        follower.accept(
            PathResult::Search(path([BlockPos::new(3, 4, 0)])),
            Ticket(1),
            1.0,
            &input,
            |_| false,
            fluid,
        );
        assert_eq!(follower.step_with(&input, fluid, |_| None).ended, None);
        input.tick = case.last_tick;
        assert_eq!(
            follower.step_with(&input, fluid, |_| None).ended,
            None,
            "fluid height {}",
            case.fluid_height
        );
        input.tick += 1;
        assert_eq!(
            follower.step_with(&input, fluid, |_| None).ended,
            Some(PathEnd::TimedOut),
            "fluid height {}",
            case.fluid_height
        );
    }
}

#[test]
fn fol_004_a_new_next_node_restarts_the_timeout_including_the_origin() {
    for first_x in [-1, 1] {
        let mut input = fixture::input(DVec3::new(f64::from(first_x) - 0.5, 0.0, 0.5));
        input.speed = 1.0;
        let mut follower = fixture::following(
            path([
                BlockPos::new(first_x, 0, 0),
                BlockPos::new(first_x + 1, 0, 0),
            ]),
            &input,
        );
        follower.step(&input);
        input.tick = 59;
        assert_eq!(follower.step(&input).ended, None);
        input.tick = 60;
        input.position.x += 1.0;
        assert_eq!(follower.step(&input).ended, None);
        assert_eq!(follower.path().unwrap().next, 1);
        for tick in [119, 120] {
            input.tick = tick;
            assert_eq!(
                follower.accept(
                    PathResult::Current,
                    Ticket(2),
                    2.0,
                    &input,
                    |_| panic!("current paths skip the cauldron rule"),
                    |_| false
                ),
                PathAcceptance::Same
            );
            assert_eq!(follower.step(&input).ended, None);
        }
        input.tick = 121;
        assert_eq!(follower.step(&input).ended, Some(PathEnd::TimedOut));
    }
}

#[test]
fn fol_003_advancing_at_tick_101_keeps_the_next_node_and_restarts_the_stuck_window() {
    let mut input = fixture::input(DVec3::new(0.5, 0.0, 0.5));
    input.speed = 0.25;
    let mut follower = fixture::following(
        path([BlockPos::new(10, 0, 0), BlockPos::new(11, 0, 0)]),
        &input,
    );
    for tick in 0..100 {
        input.tick = tick;
        assert_eq!(follower.step(&input).ended, None);
    }
    input.position.x = 10.5;
    assert_eq!(follower.step(&input).ended, None);
    assert_eq!(follower.path().unwrap().next, 1);
    for tick in 101..201 {
        input.tick = tick;
        assert_eq!(follower.step(&input).ended, None);
    }
    assert_eq!(follower.step(&input).ended, Some(PathEnd::Stuck));
}

#[test]
fn warm_straight_routes_and_multi_node_steps_reuse_their_buffers_without_allocations() {
    let input = fixture::input(DVec3::new(0.5, 0.0, 0.5));
    let intent = PathIntent::Walk {
        ticket: Ticket(1),
        target: DVec3::new(10.5, 0.0, 0.5),
        speed_modifier: 1.0,
    };
    let mut follower = Follower::default();
    follower.apply(&intent, input.position);
    let before = allocations();
    for _ in 0..1000 {
        follower.apply(&intent, input.position);
        std::hint::black_box(follower.step(&input));
        follower.apply(&PathIntent::Clear { ticket: Ticket(2) }, input.position);
    }
    assert_eq!(
        allocations() - before,
        0,
        "straight routes must reuse their warmed node buffer"
    );
    follower.accept(
        PathResult::Search(path([BlockPos::new(10, 0, 0), BlockPos::new(11, 0, 0)])),
        Ticket(3),
        1.0,
        &input,
        |_| false,
        |_| false,
    );
    let before = allocations();
    for _ in 0..1000 {
        follower.accept(
            PathResult::Current,
            Ticket(4),
            1.0,
            &input,
            |_| false,
            |_| false,
        );
        std::hint::black_box(follower.step_with(&input, |_| false, |_| None));
    }
    assert_eq!(
        allocations() - before,
        0,
        "following and reusing a multi-node path must not allocate"
    );
    assert!(
        follower.is_running(),
        "zero speed keeps a stationary multi-node route"
    );
}
