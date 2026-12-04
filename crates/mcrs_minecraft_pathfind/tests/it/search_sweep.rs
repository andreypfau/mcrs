use crate::dense_world::DenseWorld;
use crate::fixture::SPECIAL;
use glam::DVec3;
use mcrs_minecraft_pathfind::{
    GroundEvaluator, MalusTable, MobFlags, MobInputs, Path, PathSearch, PathStatus, SearchLimits,
    SearchRegion, SearchScratch,
};
use mcrs_minecraft_physics::{Aabb, PathType, TestFixture};
use mcrs_minecraft_random::Random;
use mcrs_minecraft_random::xoroshiro::XoroshiroRandom;
use mcrs_voxel::{BlockPos, BlockStateId};
use std::ops::{Range, RangeInclusive};

const DIGEST_START: u64 = 0xcbf2_9ce4_8422_2325;
const DIGEST_PRIME: u64 = 0x0000_0100_0000_01b3;
const NO_PREVIOUS: u64 = 0x5eed_0000_dead_beef;

struct Generated {
    world: DenseWorld,
    mob: MobInputs,
    targets: Vec<BlockPos>,
    reach: u32,
    limits: SearchLimits,
    build_height: RangeInclusive<i32>,
}

#[derive(Clone, Copy)]
enum Outcome {
    Empty,
    Reached,
    Partial,
}

#[derive(Debug, PartialEq, Eq)]
struct Counts {
    reached: u32,
    partial: u32,
    empty: u32,
    danger_neighbour: u32,
}

struct Sweep {
    digests: Vec<u64>,
    counts: Counts,
}

fn uniform(random: &mut XoroshiroRandom, min: i32, max: i32) -> i32 {
    random.next_int_between_inclusive(min, max)
}

fn chance(random: &mut XoroshiroRandom, numerator: u32, denominator: u32) -> bool {
    random.next_u32_bound(denominator) < numerator
}

#[expect(
    clippy::indexing_slicing,
    reason = "the bound of the random index is the length of the slice"
)]
fn pick<T: Copy>(random: &mut XoroshiroRandom, items: &[T]) -> T {
    items[random.next_i32_bound(items.len() as i32) as usize]
}

fn fill_column(world: &mut DenseWorld, x: i32, z: i32, height: i32, state: BlockStateId) {
    world.fill(BlockPos::new(x, 1, z), BlockPos::new(x, height, z), state);
}

fn generate_world(random: &mut XoroshiroRandom) -> DenseWorld {
    let blocked = SPECIAL.id(PathType::Blocked);
    let mut world = DenseWorld::new(2);
    let holes = uniform(random, 0, 149);
    let walls = uniform(random, 0, 149);
    let steps = uniform(random, 0, 199);
    for z in -32..=31 {
        for x in -32..=31 {
            let roll = uniform(random, 0, 999);
            if roll < holes {
                continue;
            }
            world.set(BlockPos::new(x, 0, z), blocked);
            if roll < holes + walls {
                fill_column(&mut world, x, z, 3, blocked);
            } else if roll < holes + walls + steps {
                let height = uniform(random, 1, 2);
                fill_column(&mut world, x, z, height, blocked);
            }
        }
    }
    let patch_kinds = [
        PathType::Fire,
        PathType::Lava,
        PathType::Damaging,
        PathType::PowderSnow,
        PathType::DamageCautious,
        PathType::Sticky,
        PathType::Water,
        PathType::Water,
    ];
    for _ in 0..uniform(random, 0, 6) {
        let state = SPECIAL.id(pick(random, &patch_kinds));
        let centre_x = uniform(random, -12, 12);
        let centre_z = uniform(random, -12, 12);
        let radius = uniform(random, 0, 2);
        let layer = uniform(random, 0, 1);
        for z in centre_z - radius..=centre_z + radius {
            for x in centre_x - radius..=centre_x + radius {
                if chance(random, 3, 4) {
                    world.set(BlockPos::new(x, layer, z), state);
                }
            }
        }
    }
    let rare_kinds = [
        PathType::Fence,
        PathType::DoorWoodClosed,
        PathType::DoorOpen,
        PathType::DoorIronClosed,
        PathType::DropDown,
        PathType::Rail,
        PathType::Leaves,
    ];
    for _ in 0..uniform(random, 0, 8) {
        let state = SPECIAL.id(pick(random, &rare_kinds));
        let x = uniform(random, -12, 12);
        let z = uniform(random, -12, 12);
        world.set(BlockPos::new(x, 1, z), state);
    }
    if chance(random, 3, 4) {
        for z in -1..=1 {
            for x in -1..=1 {
                world.set(BlockPos::new(x, 0, z), blocked);
                fill_column(&mut world, x, z, 3, BlockStateId::AIR);
            }
        }
    }
    world.build_masks(&SPECIAL.tables.collision);
    world
}

fn generate_mob(random: &mut XoroshiroRandom) -> MobInputs {
    let (width, height) = pick(
        random,
        &[(0.6_f32, 1.95_f32), (0.6, 1.95), (1.4, 0.9), (0.4, 0.7)],
    );
    let on_ground = chance(random, 3, 4);
    let y = if on_ground {
        1.0
    } else {
        1.0 + f64::from(uniform(random, 0, 3)) + 0.3
    };
    let position = DVec3::new(0.5, y, 0.5);
    let mut mob = MobInputs::new(
        TestFixture::query_entity(position),
        Aabb::of_body(position, width, height),
        width,
        height,
    );
    mob.on_ground = on_ground;
    let mut flags = MobFlags::default();
    for flag in [
        MobFlags::OPEN_DOORS,
        MobFlags::FLOAT,
        MobFlags::WALK_OVER_FENCES,
    ] {
        if chance(random, 1, 4) {
            flags = flags.union(flag);
        }
    }
    if chance(random, 1, 8) {
        flags = flags.without(MobFlags::PASS_DOORS);
    }
    mob.path.flags = flags;
    mob.in_floatable_fluid = chance(random, 1, 4);
    mob.step_height = pick(random, &[0.6, 0.6, 1.0, 2.0]);
    mob.fall_limit = pick(random, &[3, 3, 1, 8]);
    mob.path.malus = match uniform(random, 0, 3) {
        0 => MalusTable::default(),
        1 => MalusTable::new([(PathType::Lava, 8.0)]),
        2 => MalusTable::new([
            (PathType::Fire, 0.0),
            (PathType::FireInNeighbor, 0.0),
            (PathType::Water, 0.0),
        ]),
        _ => MalusTable::new([
            (PathType::DamagingInNeighbor, -1.0),
            (PathType::WaterBorder, -1.0),
        ]),
    };
    mob
}

fn generate_targets(random: &mut XoroshiroRandom) -> Vec<BlockPos> {
    (0..uniform(random, 1, 3))
        .map(|_| match uniform(random, 0, 3) {
            0 | 1 => {
                let x = uniform(random, -12, 12);
                let z = uniform(random, -12, 12);
                BlockPos::new(x, 1, z)
            }
            2 => {
                let x = uniform(random, -12, 12);
                let y = 1 + uniform(random, 0, 3);
                let z = uniform(random, -12, 12);
                BlockPos::new(x, y, z)
            }
            _ => {
                let x = 40 + uniform(random, 0, 59);
                let z = uniform(random, -12, 12);
                BlockPos::new(x, 1, z)
            }
        })
        .collect()
}

fn generate(seed: u64) -> Generated {
    let mut random = XoroshiroRandom::new(seed);
    let world = generate_world(&mut random);
    let mob = generate_mob(&mut random);
    let targets = generate_targets(&mut random);
    let reach = pick(&mut random, &[0, 0, 1, 2]);
    let length = pick(&mut random, &[4.0, 8.0, 16.0, 16.0, 24.0]);
    let budget = pick(&mut random, &[1, 2, 16, 64, 256, 512, 512, 1508]);
    let (lowest, highest) = pick(
        &mut random,
        &[(-64, 319), (-64, 319), (-64, 319), (0, 15), (1, 3)],
    );
    Generated {
        world,
        mob,
        targets,
        reach,
        limits: SearchLimits { length, budget },
        build_height: lowest..=highest,
    }
}

struct Digest(u64);

impl Digest {
    fn word(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(DIGEST_PRIME);
    }

    fn signed(&mut self, value: i32) {
        self.word(i64::from(value) as u64);
    }

    fn float(&mut self, value: f32) {
        self.word(u64::from(value.to_bits()));
    }

    fn position(&mut self, at: BlockPos) {
        self.signed(at.x);
        self.signed(at.y);
        self.signed(at.z);
    }
}

fn sweep(seeds: Range<u64>) -> Sweep {
    let mut result = Sweep {
        digests: Vec::new(),
        counts: Counts {
            reached: 0,
            partial: 0,
            empty: 0,
            danger_neighbour: 0,
        },
    };
    for seed in seeds {
        let generated = generate(seed);
        let region = SearchRegion::new(
            generated.mob.path.block_position,
            generated.limits.length,
            generated.build_height.clone(),
        );
        let mut scratch = SearchScratch::default();
        let mut path = Path::default();
        let (popped, written) = match GroundEvaluator::new(
            &generated.world,
            &SPECIAL.tables,
            &SPECIAL.types,
            &generated.mob,
            &region,
            &mut scratch,
        ) {
            None => (0, false),
            Some(mut evaluator) => match PathSearch::new(
                &mut evaluator,
                &generated.targets,
                generated.reach,
                generated.limits,
            ) {
                None => (0, false),
                Some(mut search) => {
                    search.advance(usize::MAX);
                    (search.popped(), search.write_path(&mut path).is_some())
                }
            },
        };
        let outcome = match (written, path.status) {
            (false, _) => Outcome::Empty,
            (true, PathStatus::Reached) => Outcome::Reached,
            (true, PathStatus::Partial) => Outcome::Partial,
        };
        match outcome {
            Outcome::Empty => result.counts.empty += 1,
            Outcome::Reached => result.counts.reached += 1,
            Outcome::Partial => result.counts.partial += 1,
        }
        let mut digest = Digest(DIGEST_START);
        digest.word(outcome as u64);
        digest.word(popped as u64);
        if written {
            digest.position(path.target);
            digest.word(path.nodes.len() as u64);
            for node in &path.nodes {
                digest.position(node.position);
            }
        }
        digest.word(scratch.nodes().len() as u64);
        for node in scratch.nodes() {
            digest.position(node.position);
            for value in [node.g, node.h, node.f, node.walked, node.malus] {
                digest.float(value);
            }
            digest.word(node.kind as usize as u64);
            match node.previous.and_then(|id| scratch.node(id)) {
                Some(previous) => digest.position(previous.position),
                None => {
                    for _ in 0..3 {
                        digest.word(NO_PREVIOUS);
                    }
                }
            }
        }
        result.digests.push(digest.0);
        if scratch.nodes().iter().any(|node| {
            matches!(
                node.kind,
                PathType::DamagingInNeighbor | PathType::FireInNeighbor | PathType::WaterBorder
            )
        }) {
            result.counts.danger_neighbour += 1;
        }
    }
    result
}

#[expect(
    clippy::expect_used,
    reason = "the recorded digests are a fixture of the test"
)]
fn recorded_digests() -> Vec<u64> {
    include_str!("search_sweep_digests.txt")
        .lines()
        .map(|line| line.parse().expect("each line holds one decimal u64"))
        .collect()
}

fn assert_recorded(recorded: &[u64], counts: Counts) {
    let result = sweep(0..recorded.len() as u64);
    let first_changed = recorded
        .iter()
        .zip(&result.digests)
        .position(|(expected, digest)| expected != digest);
    assert_eq!(
        first_changed, None,
        "each seed must give the search result recorded for it"
    );
    assert_eq!(result.counts, counts);
}

#[test]
fn generated_searches_match_their_recorded_results() {
    assert_recorded(
        &recorded_digests()[..50],
        Counts {
            reached: 8,
            partial: 41,
            empty: 1,
            danger_neighbour: 6,
        },
    );
}

mod exhaustive {
    use super::Counts;

    #[test]
    fn generated_searches_match_their_recorded_results_over_many_worlds() {
        super::assert_recorded(
            &super::recorded_digests(),
            Counts {
                reached: 400,
                partial: 1582,
                empty: 18,
                danger_neighbour: 310,
            },
        );
    }
}
