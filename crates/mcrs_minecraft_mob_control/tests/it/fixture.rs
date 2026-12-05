use glam::DVec3;
use mcrs_minecraft_brain::Ticket;
use mcrs_minecraft_entity::EntityTypeData;
use mcrs_minecraft_entity::MobData;
use mcrs_minecraft_mob_control::BodyData;
use mcrs_minecraft_mob_control::BodyFlags;
use mcrs_minecraft_mob_control::ControlInput;
use mcrs_minecraft_mob_control::Follower;
use mcrs_minecraft_mob_control::LookDefaults;
use mcrs_minecraft_mob_control::PathResult;
use mcrs_minecraft_mob_control::Rotations;
use mcrs_minecraft_pathfind::Node;
use mcrs_minecraft_pathfind::Path;
use mcrs_minecraft_physics::PathType;
use mcrs_voxel::BlockPos;

pub(super) const PIG_LOOK: LookDefaults = LookDefaults {
    turn_speed: MobData::DEFAULT.head_turn_speed,
    pitch_limit: MobData::DEFAULT.pitch_limit,
};

const PIG: BodyData = BodyData {
    width: EntityTypeData::PIG.width,
    eye_height: EntityTypeData::PIG.eye_height,
    step_height: 0.6,
    head_yaw_limit: MobData::DEFAULT.head_yaw_limit,
};

pub(super) fn input(position: DVec3) -> ControlInput {
    ControlInput {
        tick: 0,
        position,
        rotations: Rotations::default(),
        body: PIG,
        flags: BodyFlags::ON_GROUND,
        sideways: 0.0,
        speed: 0.0,
        movement_speed: 0.25,
        feet_block_top: None,
    }
}

pub(super) fn path(positions: impl IntoIterator<Item = BlockPos>) -> Path {
    let mut path = Path::default();
    for position in positions {
        let mut node = Node::new(position);
        node.kind = PathType::Walkable;
        path.target = position;
        path.nodes.push(node);
    }
    path
}

pub(super) fn following(route: Path, input: &ControlInput) -> Follower {
    let mut follower = Follower::default();
    follower.accept(
        PathResult::Search(route),
        Ticket(1),
        1.0,
        input,
        |_| false,
        |_| false,
    );
    follower
}
