use glam::DVec3;
use mcrs_minecraft_brain::PathIntent;
use mcrs_minecraft_brain::Ticket;
use mcrs_minecraft_mob_control::Follower;
use mcrs_minecraft_mob_control::PathAcceptance;
use mcrs_minecraft_mob_control::PathEnd;
use mcrs_minecraft_mob_control::PathResult;
use mcrs_minecraft_pathfind::Path;
use mcrs_minecraft_physics::PathType;
use mcrs_voxel::BlockPos;

use super::fixture;
use super::fixture::path;

#[test]
fn req_004_same_search_positions_keep_the_index_node_data_and_stuck_window() {
    let mut input = fixture::input(DVec3::new(0.5, 0.0, 0.5));
    input.speed = 0.25;
    let route = path([
        BlockPos::new(0, 0, 0),
        BlockPos::new(10, 0, 0),
        BlockPos::new(11, 0, 0),
    ]);
    let mut follower = fixture::following(route.clone(), &input);
    assert_eq!(follower.step(&input).ended, None);
    assert_eq!(follower.path().unwrap().next, 1);
    for tick in 1..=100 {
        input.tick = tick;
        assert_eq!(follower.step(&input).ended, None);
    }
    let mut result = route;
    result.target = BlockPos::new(12, 0, 0);
    result.reach = 2;
    result.nodes[1].kind = PathType::FireInNeighbor;
    result.nodes[1].malus = 8.0;
    assert_eq!(
        follower.accept(
            PathResult::Search(result),
            Ticket(2),
            2.0,
            &input,
            |_| false,
            |_| false
        ),
        PathAcceptance::Same
    );
    let kept = follower.path().unwrap();
    assert_eq!(kept.next, 1);
    assert_eq!(kept.nodes[1].kind, PathType::Walkable);
    assert_eq!(kept.nodes[1].malus, 0.0);
    assert_eq!(kept.target, BlockPos::new(12, 0, 0));
    assert_eq!(kept.reach, 2);
    assert_eq!(follower.step(&input).ended, Some(PathEnd::Stuck));
    assert_eq!(follower.end_reason(), Some(PathEnd::Stuck));
    assert_eq!(
        follower.accept(
            PathResult::NoPathToEntity,
            Ticket(3),
            3.0,
            &input,
            |_| false,
            |_| false
        ),
        PathAcceptance::Same
    );
    assert_eq!(follower.end_reason(), Some(PathEnd::Stuck));
    follower.apply(&PathIntent::Clear { ticket: Ticket(4) }, input.position);
    assert_eq!(follower.end_reason(), Some(PathEnd::Stuck));
    follower.apply(
        &PathIntent::Walk {
            ticket: Ticket(5),
            target: DVec3::new(20.5, 0.0, 0.5),
            speed_modifier: 1.0,
        },
        input.position,
    );
    assert_eq!(follower.end_reason(), None);
}

#[test]
fn req_004_missing_entity_results_preserve_everything_and_other_missing_or_done_results_drop_the_path()
 {
    let input = fixture::input(DVec3::new(0.5, 0.0, 0.5));
    let route = path([BlockPos::new(10, 0, 0), BlockPos::new(11, 0, 0)]);
    let mut done = route.clone();
    done.next = done.nodes.len();
    for result in [
        PathResult::NoPathToEntity,
        PathResult::NoPath,
        PathResult::Search(Path::default()),
        PathResult::Search(done),
    ] {
        let mut follower = fixture::following(route.clone(), &input);
        follower.step(&input);
        let before = follower.clone();
        let keeps = matches!(result, PathResult::NoPathToEntity);
        let outcome = follower.accept(result, Ticket(2), 2.0, &input, |_| false, |_| false);
        if keeps {
            assert_eq!(outcome, PathAcceptance::Same);
            assert_eq!(follower, before);
        } else {
            assert_eq!(outcome, PathAcceptance::Dropped);
            assert!(
                !follower.is_running(),
                "missing point and target-set results and done paths stop navigation"
            );
        }
    }
}

#[test]
fn req_004_cauldrons_raise_nodes_in_order_and_copy_all_node_fields_to_the_following_node() {
    let input = fixture::input(DVec3::new(-10.5, 0.0, 0.5));
    let mut route = path([
        BlockPos::new(0, 0, 0),
        BlockPos::new(1, 0, 1),
        BlockPos::new(2, 1, 2),
    ]);
    let first = &mut route.nodes[0];
    first.g = 2.0;
    first.h = 3.0;
    first.f = 5.0;
    first.walked = 6.0;
    first.kind = PathType::WalkableDoor;
    first.malus = 7.0;
    first.closed = true;
    first.heap_index = Some(4);
    let mut follower = Follower::default();
    let cauldron = |at| at == BlockPos::new(0, 0, 0) || at == BlockPos::new(1, 1, 1);
    assert_eq!(
        follower.accept(
            PathResult::Search(route.clone()),
            Ticket(1),
            1.0,
            &input,
            cauldron,
            |_| false
        ),
        PathAcceptance::Changed
    );
    let expected_positions = [
        BlockPos::new(0, 1, 0),
        BlockPos::new(1, 2, 1),
        BlockPos::new(2, 2, 2),
    ];
    for (node, position) in follower
        .path()
        .unwrap()
        .nodes
        .iter()
        .zip(expected_positions)
    {
        let mut expected = route.nodes[0].clone();
        expected.position = position;
        assert_eq!(*node, expected);
    }
    assert_eq!(
        follower.accept(
            PathResult::Current,
            Ticket(2),
            2.0,
            &input,
            |_| panic!("the current path is not raised twice"),
            |_| false
        ),
        PathAcceptance::Same
    );
    assert_eq!(
        follower.accept(
            PathResult::Search(route),
            Ticket(3),
            3.0,
            &input,
            cauldron,
            |_| false
        ),
        PathAcceptance::Same
    );
    assert_eq!(follower.step(&input).wanted.unwrap().speed_modifier, 3.0);
}

#[test]
fn req_004_cauldrons_keep_a_higher_following_node_and_reject_coordinate_overflow() {
    let input = fixture::input(DVec3::ZERO);
    for next_y in [1, 2] {
        let mut route = path([BlockPos::new(10, 0, 0), BlockPos::new(11, next_y, 0)]);
        route.nodes[0].kind = PathType::WalkableDoor;
        let mut follower = Follower::default();
        follower.accept(
            PathResult::Search(route),
            Ticket(1),
            1.0,
            &input,
            |at| at.x == 10,
            |_| false,
        );
        let nodes = &follower.path().unwrap().nodes;
        assert_eq!(nodes[0].position.y, 1);
        assert_eq!(nodes[1].position.y, next_y);
        assert_eq!(nodes[1].kind, PathType::Walkable);
    }
    let mut follower = Follower::default();
    let invalid = path([BlockPos::new(10, i32::MAX, 0)]);
    assert_eq!(
        follower.accept(
            PathResult::Search(invalid),
            Ticket(1),
            1.0,
            &input,
            |_| true,
            |_| false
        ),
        PathAcceptance::Dropped
    );
}

#[test]
fn req_004_a_cauldron_copies_the_path_type_that_disables_cutting_the_next_corner() {
    let input = fixture::input(DVec3::new(2.1, 1.0, 0.5));
    let mut route = path([
        BlockPos::new(0, 0, 0),
        BlockPos::new(1, 0, 0),
        BlockPos::new(2, 0, 0),
    ]);
    route.nodes[0].kind = PathType::WalkableDoor;
    route.next = 1;
    let mut follower = Follower::default();
    follower.accept(
        PathResult::Search(route),
        Ticket(1),
        1.0,
        &input,
        |at| at.x == 0,
        |_| false,
    );
    follower.step(&input);
    assert_eq!(follower.path().unwrap().next, 1);
    assert_eq!(
        follower.path().unwrap().nodes[1].kind,
        PathType::WalkableDoor
    );
}

#[test]
fn req_004_a_changed_search_result_restarts_the_timeout_and_an_equal_one_keeps_it() {
    for (second, acceptance, ended) in [
        (
            [BlockPos::new(1, 0, 0), BlockPos::new(2, 0, 0)],
            PathAcceptance::Same,
            Some(PathEnd::TimedOut),
        ),
        (
            [BlockPos::new(1, 0, 0), BlockPos::new(1, 0, 1)],
            PathAcceptance::Changed,
            None,
        ),
    ] {
        let mut input = fixture::input(DVec3::new(0.5, 0.0, 0.5));
        input.speed = 1.0;
        let mut follower = fixture::following(
            path([BlockPos::new(1, 0, 0), BlockPos::new(2, 0, 0)]),
            &input,
        );
        follower.step(&input);
        input.tick = 59;
        assert_eq!(follower.step(&input).ended, None);
        assert_eq!(
            follower.accept(
                PathResult::Search(path(second)),
                Ticket(2),
                2.0,
                &input,
                |_| false,
                |_| false
            ),
            acceptance
        );
        input.tick = 61;
        assert_eq!(follower.step(&input).ended, ended);
    }
}
