use core::slice;

use glam::DVec3;
use mcrs_minecraft_brain::Applied;
use mcrs_minecraft_brain::PathIntent;
use mcrs_minecraft_brain::Progress;
use mcrs_minecraft_brain::Ticket;
use mcrs_minecraft_pathfind::Node;
use mcrs_minecraft_pathfind::Path;
use mcrs_minecraft_physics::PathType;
use mcrs_voxel::BlockPos;

use crate::BodyFlags;
use crate::ControlInput;
use crate::PathAcceptance;
use crate::PathEnd;
use crate::PathResult;
use crate::path_acceptance;
use crate::path_result;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Follower {
    ticket: Ticket,
    path: Path,
    speed_modifier: f32,
    floor: Option<f64>,
    ticks: u64,
    stuck: StuckCheck,
    timeout: Timeout,
    end_reason: Option<PathEnd>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct StuckCheck {
    tick: u64,
    position: DVec3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Timeout {
    node: Option<BlockPos>,
    time: u64,
    timer: u64,
    limit: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FollowerStep {
    pub wanted: Option<Wanted>,
    pub ended: Option<PathEnd>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted {
    pub position: DVec3,
    pub speed_modifier: f32,
}

const STUCK_TICKS: u64 = 100;

impl Follower {
    #[must_use]
    pub const fn applied(&self) -> Applied {
        Applied {
            ticket: self.ticket,
            progress: if self.is_running() {
                Progress::Running
            } else {
                Progress::Ended
            },
        }
    }

    #[must_use]
    pub const fn is_running(&self) -> bool {
        self.path.next < self.path.nodes.len()
    }

    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.is_running().then_some(&self.path)
    }

    #[must_use]
    pub const fn end_reason(&self) -> Option<PathEnd> {
        self.end_reason
    }

    pub fn accept(
        &mut self,
        mut result: PathResult,
        ticket: Ticket,
        speed_modifier: f32,
        input: &ControlInput,
        is_cauldron: impl Fn(BlockPos) -> bool,
        has_floatable_fluid: impl Fn(BlockPos) -> bool,
    ) -> PathAcceptance {
        if let PathResult::Search(path) = &mut result {
            path_result::raise_cauldrons(path, is_cauldron);
        }
        let outcome = path_acceptance::acceptance(&self.path, &result);
        if matches!(result, PathResult::NoPathToEntity) {
            return outcome;
        }
        if outcome == PathAcceptance::Dropped {
            self.drop_path();
            self.ticket = ticket;
            return outcome;
        }
        if let PathResult::Search(path) = result {
            if outcome == PathAcceptance::Changed {
                self.path = path;
                self.floor = None;
            } else {
                self.path.target = path.target;
                self.path.reach = path.reach;
            }
        }
        if outcome == PathAcceptance::Changed {
            self.start_path(temporary_position(input, has_floatable_fluid));
        }
        self.speed_modifier = speed_modifier;
        self.ticket = ticket;
        outcome
    }

    pub fn apply(&mut self, intent: &PathIntent, position: DVec3) {
        match *intent {
            PathIntent::Walk {
                ticket,
                target,
                speed_modifier,
            } => {
                let mut node = Node::new(BlockPos::from(target));
                node.kind = PathType::Walkable;
                let outcome =
                    path_acceptance::nodes_acceptance(&self.path, slice::from_ref(&node), 0);
                if outcome == PathAcceptance::Changed {
                    self.path.clear();
                    self.path.target = node.position;
                    self.path.nodes.push(node);
                    let temporary = DVec3::new(position.x, (position.y + 0.5).floor(), position.z);
                    self.start_path(temporary);
                }
                self.floor = Some(target.y);
                self.speed_modifier = speed_modifier;
                self.ticket = ticket;
            }
            PathIntent::Clear { ticket } => {
                self.drop_path();
                self.ticket = ticket;
            }
        }
    }

    pub fn step(&mut self, input: &ControlInput) -> FollowerStep {
        let floor = self.floor;
        self.step_with(input, |_| false, |_| floor)
    }

    pub fn step_with(
        &mut self,
        input: &ControlInput,
        has_floatable_fluid: impl Fn(BlockPos) -> bool,
        floor_level: impl Fn(BlockPos) -> Option<f64>,
    ) -> FollowerStep {
        self.ticks = self.ticks.saturating_add(1);
        let Some(node) = self.path.nodes.get(self.path.next) else {
            return FollowerStep::default();
        };
        let temporary = temporary_position(input, has_floatable_fluid);
        let can_update = input.flags.contains(BodyFlags::ON_GROUND)
            || input.flags.contains(BodyFlags::IN_LIQUID)
            || input.flags.contains(BodyFlags::PASSENGER);
        let advance = if can_update {
            close_to_node(input, node.position) || self.cuts_corner(temporary)
        } else {
            let block = BlockPos::from(input.position);
            let point = BlockPos::from(node_point(node.position, input.body.width));
            temporary.y > f64::from(node.position.y) && block.x == point.x && block.z == point.z
        };
        if advance {
            self.path.next = self.path.next.saturating_add(1);
            self.reset_stuck(temporary);
            if !self.is_running() {
                return self.end(PathEnd::Done);
            }
        }
        if can_update {
            if self.ticks.saturating_sub(self.stuck.tick) > STUCK_TICKS {
                let speed = input.speed;
                let scale = if speed >= 1.0 { speed } else { speed * speed };
                let reach = f64::from(scale * STUCK_TICKS as f32 * 0.25);
                let moved = temporary.distance_squared(self.stuck.position);
                self.reset_stuck(temporary);
                if moved < reach * reach {
                    return self.end(PathEnd::Stuck);
                }
            }
            if self.timed_out(input, temporary) {
                self.timeout = Timeout::default();
                return self.end(PathEnd::TimedOut);
            }
        }
        let wanted = self.path.nodes.get(self.path.next).map(|node| {
            let point = node_point(node.position, input.body.width);
            Wanted {
                position: DVec3::new(
                    point.x,
                    floor_level(BlockPos::from(point)).unwrap_or(point.y),
                    point.z,
                ),
                speed_modifier: self.speed_modifier,
            }
        });
        FollowerStep {
            wanted,
            ended: None,
        }
    }

    fn cuts_corner(&self, position: DVec3) -> bool {
        let mut nodes = self.path.nodes.iter().skip(self.path.next);
        let Some(node) = nodes.next() else {
            return false;
        };
        if matches!(
            node.kind,
            PathType::FireInNeighbor | PathType::DamagingInNeighbor | PathType::WalkableDoor
        ) {
            return false;
        }
        let Some(after) = nodes.next() else {
            return false;
        };
        let toward = node.position.bottom_centre() - position;
        let beyond = after.position.bottom_centre() - position;
        let distance = toward.length_squared();
        distance < 4.0
            && (beyond.length_squared() < distance || distance < 0.5)
            && normalized(beyond).dot(normalized(toward)) < 0.0
    }

    fn timed_out(&mut self, input: &ControlInput, position: DVec3) -> bool {
        let Some(node) = self.path.nodes.get(self.path.next) else {
            return false;
        };
        let node = node.position;
        let time = input.tick;
        if self.timeout.node == Some(node) {
            self.timeout.timer = self
                .timeout
                .timer
                .saturating_add(time.saturating_sub(self.timeout.time));
        } else {
            self.timeout.node = Some(node);
            self.timeout.timer = 0;
            let distance = position.distance(node.bottom_centre());
            let speed = f64::from(input.speed);
            self.timeout.limit = if speed > 0.0 {
                distance / speed * 20.0
            } else {
                0.0
            };
        }
        self.timeout.time = time;
        self.timeout.limit > 0.0 && self.timeout.timer as f64 > 3.0 * self.timeout.limit
    }

    fn reset_stuck(&mut self, position: DVec3) {
        self.stuck = StuckCheck {
            tick: self.ticks,
            position,
        };
    }

    fn start_path(&mut self, position: DVec3) {
        self.reset_stuck(position);
        self.timeout = Timeout::default();
        self.end_reason = None;
    }

    fn drop_path(&mut self) {
        self.path.nodes.clear();
        self.path.next = 0;
    }

    fn end(&mut self, end: PathEnd) -> FollowerStep {
        self.drop_path();
        self.end_reason = Some(end);
        FollowerStep {
            wanted: None,
            ended: Some(end),
        }
    }
}

fn temporary_position(
    input: &ControlInput,
    has_floatable_fluid: impl Fn(BlockPos) -> bool,
) -> DVec3 {
    let position = input.position;
    let block = BlockPos::from(position);
    let mut y = (position.y + 0.5).floor();
    if input.flags.contains(BodyFlags::CAN_FLOAT) && has_floatable_fluid(block) {
        y = f64::from(block.y);
        for offset in 1..=16 {
            let Some(next_y) = block.y.checked_add(offset) else {
                break;
            };
            if !has_floatable_fluid(BlockPos::new(block.x, next_y, block.z)) {
                y = f64::from(next_y);
                break;
            }
        }
    }
    DVec3::new(position.x, y, position.z)
}

fn node_point(node: BlockPos, width: f32) -> DVec3 {
    let offset = f64::from((width + 1.0) as i32) * 0.5;
    DVec3::new(
        f64::from(node.x) + offset,
        f64::from(node.y),
        f64::from(node.z) + offset,
    )
}

fn close_to_node(input: &ControlInput, node: BlockPos) -> bool {
    let width = input.body.width;
    let limit = f64::from(if width > 0.75 {
        width / 2.0
    } else {
        0.75 - width / 2.0
    });
    let position = input.position;
    (position.x - (f64::from(node.x) + 0.5)).abs() < limit
        && (position.z - (f64::from(node.z) + 0.5)).abs() < limit
        && (position.y - f64::from(node.y)).abs() < 1.0
}

fn normalized(vector: DVec3) -> DVec3 {
    let length = vector.length();
    if length < f64::from(1.0e-5_f32) {
        DVec3::ZERO
    } else {
        vector / length
    }
}
