use std::sync::LazyLock;

use glam::IVec3;
use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_random::Random;
use mcrs_minecraft_random::legacy::LegacyRandom;
use mcrs_voxel::BlockPos;

use crate::placement::{PlacementModifier, VerticalDirection};
use mcrs_minecraft_block_predicate::predicate::HeightmapName;
use mcrs_minecraft_noise::simplex::SimplexNoise;
use mcrs_minecraft_value_provider::BoundedIntProvider;

use super::{Predicate, WorldGenVolume};

static BIOME_INFO_NOISE: LazyLock<SimplexNoise> =
    LazyLock::new(|| SimplexNoise::from_random_at_origin(&mut LegacyRandom::new(2345)));

pub type Modifier = PlacementModifier<Predicate>;

pub fn biome_info_noise(x: f64, z: f64) -> f64 {
    BIOME_INFO_NOISE.sample_2d(x, z, 1.0, 1.0) as f32 as f64
}

impl PlacementModifier<Predicate> {
    pub(super) fn apply<W: WorldGenVolume, R: Random>(
        &self,
        volume: &W,
        rng: &mut R,
        origin: BlockPos,
        carries: &impl Fn(u16) -> bool,
        out: &mut Vec<BlockPos>,
    ) {
        use PlacementModifier::*;
        match self {
            BlockPredicateFilter { predicate } => {
                out.extend(predicate.test(volume, origin).then_some(origin));
            }
            RarityFilter { chance } => {
                out.extend((rng.next_f32() < 1.0 / chance.0 as f32).then_some(origin));
            }
            RandomChance { chance } => {
                out.extend((rng.next_f32() < chance.0 as f32).then_some(origin))
            }
            SurfaceRelativeThresholdFilter {
                heightmap,
                min_inclusive,
                max_inclusive,
            } => {
                let surface = volume.height(*heightmap, origin.x, origin.z) as i64;
                let range = surface + min_inclusive.0 as i64..=surface + max_inclusive.0 as i64;
                out.extend(range.contains(&(origin.y as i64)).then_some(origin));
            }
            SurfaceWaterDepthFilter { max_water_depth } => {
                let floor = volume.height(HeightmapName::OceanFloor, origin.x, origin.z);
                let surface = volume.height(HeightmapName::WorldSurface, origin.x, origin.z);
                out.extend((surface - floor <= *max_water_depth).then_some(origin));
            }
            Biome {} => out.extend(carries(volume.biome(origin)).then_some(origin)),
            Count { count } => push_repeated(out, origin, count.sample(rng)),
            NoiseBasedCount {
                noise_to_count_ratio,
                noise_factor,
                noise_offset,
            } => {
                let x = origin.x as f64 / *noise_factor;
                let noise = biome_info_noise(x, origin.z as f64 / *noise_factor);
                let count = ((noise + *noise_offset) * *noise_to_count_ratio as f64).ceil() as i32;
                push_repeated(out, origin, count);
            }
            NoiseThresholdCount {
                noise_level,
                below_noise,
                above_noise,
            } => {
                let noise = biome_info_noise(origin.x as f64 / 200.0, origin.z as f64 / 200.0);
                let count = if noise < *noise_level {
                    below_noise
                } else {
                    above_noise
                };
                push_repeated(out, origin, *count);
            }
            CountOnEveryLayer { count } => count_on_every_layer(volume, rng, origin, count, out),
            Cuboid {
                xz_size,
                y_size,
                include_edges,
                include_interior,
            } => {
                let height = y_size.sample(rng);
                let size = [xz_size.sample(rng), height, xz_size.sample(rng)];
                push_cuboid(origin, size, *include_edges, *include_interior, out);
            }
            EnvironmentScan {
                direction_of_search,
                target_condition,
                allowed_search_condition,
                max_steps,
            } => environment_scan(
                volume,
                origin,
                *direction_of_search,
                target_condition,
                allowed_search_condition.as_ref(),
                max_steps.0,
                out,
            ),
            Heightmap { heightmap } => out.extend(surface_top(volume, *heightmap, origin)),
            HeightRange { height } => {
                let y = height.sample(rng, volume.extent());
                out.push(BlockPos::new(origin.x, y, origin.z));
            }
            InSquare {} => {
                let x = rng.next_i32_bound(16) + origin.x;
                let z = rng.next_i32_bound(16) + origin.z;
                out.push(BlockPos::new(x, origin.y, z));
            }
            Offset { x, y, z } => {
                out.push(origin + IVec3::new(x.sample(rng), y.sample(rng), z.sample(rng)));
            }
            RandomlySelected { placements } => {
                let chosen = rng.next_i32_bound(placements.len() as i32) as usize;
                if let Some(placement) = placements.get(chosen) {
                    placement.apply(volume, rng, origin, carries, out);
                }
            }
            FixedPlacement { positions } => push_fixed_in_chunk(origin, positions, out),
        }
    }
}

fn count_on_every_layer<W: WorldGenVolume, R: Random>(
    volume: &W,
    rng: &mut R,
    origin: BlockPos,
    count: &BoundedIntProvider<0, 256>,
    out: &mut Vec<BlockPos>,
) {
    let mut layer = 0;
    loop {
        let mut found_any = false;
        let mut i = 0;
        while i < count.sample(rng) {
            let x = rng.next_i32_bound(16) + origin.x;
            let z = rng.next_i32_bound(16) + origin.z;
            let start = volume.height(HeightmapName::MotionBlocking, x, z);
            if let Some(y) = on_ground_y(volume, x, start, z, layer) {
                out.push(BlockPos::new(x, y, z));
                found_any = true;
            }
            i += 1;
        }
        layer += 1;
        if !found_any {
            break;
        }
    }
}

fn push_cuboid(
    origin: BlockPos,
    [width, height, length]: [i32; 3],
    include_edges: bool,
    include_interior: bool,
    out: &mut Vec<BlockPos>,
) {
    for x in 0..width {
        let x_face = x == 0 || x == width - 1;
        for y in 0..height {
            let y_face = y == 0 || y == height - 1;
            for z in 0..length {
                let z_face = z == 0 || z == length - 1;
                let on_edge = x_face && y_face || z_face && y_face || x_face && z_face;
                let on_face = x_face || y_face || z_face;
                if (include_edges || !on_edge) && (include_interior || on_face) {
                    out.push(BlockPos::new(x + origin.x, y + origin.y, z + origin.z));
                }
            }
        }
    }
}

fn environment_scan<W: WorldGenVolume>(
    volume: &W,
    origin: BlockPos,
    direction_of_search: VerticalDirection,
    target_condition: &Predicate,
    allowed_search_condition: Option<&Predicate>,
    max_steps: i32,
    out: &mut Vec<BlockPos>,
) {
    let allowed = |pos| allowed_search_condition.is_none_or(|p| p.test(volume, pos));
    if !allowed(origin) {
        return;
    }
    let step = match direction_of_search {
        VerticalDirection::Up => 1,
        VerticalDirection::Down => -1,
    };
    let extent = volume.extent();
    let mut pos = origin;
    for _ in 0..max_steps {
        if target_condition.test(volume, pos) {
            out.push(pos);
            return;
        }
        pos.y += step;
        if !extent.contains(pos.y) {
            return;
        }
        if !allowed(pos) {
            break;
        }
    }
    if target_condition.test(volume, pos) {
        out.push(pos);
    }
}

fn surface_top<W: WorldGenVolume>(
    volume: &W,
    heightmap: HeightmapName,
    origin: BlockPos,
) -> Option<BlockPos> {
    let height = volume.height(heightmap, origin.x, origin.z);
    (height > volume.extent().min_y).then(|| BlockPos::new(origin.x, height, origin.z))
}

fn push_repeated(out: &mut Vec<BlockPos>, origin: BlockPos, count: i32) {
    out.extend(std::iter::repeat_n(origin, count.max(0) as usize));
}

fn push_fixed_in_chunk(origin: BlockPos, positions: &[[i32; 3]], out: &mut Vec<BlockPos>) {
    let chunk_x = origin.x >> 4;
    let chunk_z = origin.z >> 4;
    for &position in positions {
        let position = BlockPos::from(position);
        if position.x >> 4 == chunk_x && position.z >> 4 == chunk_z {
            out.push(position);
        }
    }
}

fn on_ground_y<W: WorldGenVolume>(
    volume: &W,
    x: i32,
    y_start: i32,
    z: i32,
    layer_to_place_on: i32,
) -> Option<i32> {
    let world = volume.world();
    let is_empty = |state: VoxelId| world.is_empty_or_water_or_lava(state);
    let bedrock = &world.bedrock;
    let min_y = volume.extent().min_y;
    let mut current_layer = 0;
    let mut current = volume.get(BlockPos::new(x, y_start, z));
    let mut y = y_start;
    while y > min_y {
        let below = volume.get(BlockPos::new(x, y - 1, z));
        if !is_empty(below) && is_empty(current) && !bedrock.contains(below.0 as usize) {
            if current_layer == layer_to_place_on {
                return Some(y);
            }
            current_layer += 1;
        }
        current = below;
        y -= 1;
    }
    None
}
