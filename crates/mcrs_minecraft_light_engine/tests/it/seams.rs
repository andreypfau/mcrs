use std::sync::Arc;

use crate::common::{AIR, Reference, STONE, TORCH, TestWorld, WATER, filled, registry};
use mcrs_minecraft_chunk::LightLayer;
use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_light_engine::prelude::*;
use mcrs_voxel::{BlockPos, SectionPos};

const SECTIONS_Y: i32 = 4;

fn world() -> LightWorld {
    LightWorld::new(registry(), LightBounds::new(0, SECTIONS_Y - 1))
}

fn load_column(world: &mut LightWorld, x: i32, z: i32, floor_y: i32, floor: VoxelId) {
    let loads: Vec<Edit> = (0..SECTIONS_Y)
        .map(|y| Edit::LoadSection {
            entity: 0,
            pos: SectionPos::new(x, y, z),
            blocks: Arc::new(filled(if y == floor_y { floor } else { AIR })),
        })
        .collect();
    world.update_now(loads);
}

fn check(world: &LightWorld, columns_x: i32, columns_z: i32) {
    let min = BlockPos::new(0, 0, 0);
    let max = BlockPos::new(columns_x * 16 - 1, SECTIONS_Y * 16 - 1, columns_z * 16 - 1);
    let reference = Reference::compute(world, min, max);
    let diff = reference.diff(world);
    assert!(
        diff.is_none(),
        "engine disagrees with the reference solver: {}",
        diff.unwrap_or_default()
    );
}

fn water_columns_arriving_one_at_a_time_match_one_pass(columns: i32) {
    let mut world = world();
    for x in 0..columns {
        for z in 0..columns {
            load_column(&mut world, x, z, 1, WATER);
        }
    }
    check(&world, columns, columns);
}

#[test]
fn two_by_two_water_columns_arriving_one_at_a_time_match_one_pass() {
    water_columns_arriving_one_at_a_time_match_one_pass(2);
}

#[test]
fn a_column_arriving_in_pieces_bottom_up_matches_one_pass() {
    let half = SECTIONS_Y / 2;
    let halves = [0..half, half..SECTIONS_Y];
    let sections: Vec<_> = (0..SECTIONS_Y).map(|y| y..y + 1).collect();
    for pieces in [halves.as_slice(), sections.as_slice()] {
        let mut world = world();
        for piece in pieces {
            let loads: Vec<Edit> = piece
                .clone()
                .map(|y| Edit::LoadSection {
                    entity: 0,
                    pos: SectionPos::new(0, y, 0),
                    blocks: Arc::new(filled(AIR)),
                })
                .collect();
            world.update_now(loads);
        }
        check(&world, 1, 1);
    }
}

fn load_ocean_column(world: &mut LightWorld, x: i32, z: i32, water_sections: i32) {
    let loads: Vec<Edit> = (0..SECTIONS_Y)
        .map(|y| Edit::LoadSection {
            entity: 0,
            pos: SectionPos::new(x, y, z),
            blocks: Arc::new(filled(if y < water_sections { WATER } else { AIR })),
        })
        .collect();
    world.update_now(loads);
}

#[test]
fn an_ocean_surface_is_lit_the_same_everywhere_including_chunk_borders() {
    const WATER_SECTIONS: i32 = 2;
    const COLUMNS: i32 = 3;
    let surface = WATER_SECTIONS * 16 - 1;

    let mut world = world();
    for x in 0..COLUMNS {
        for z in 0..COLUMNS {
            load_ocean_column(&mut world, x, z, WATER_SECTIONS);
        }
    }

    let air_above = |w: &LightWorld, x: i32, z: i32| {
        w.light_at(BlockPos::new(x, surface + 1, z), LightLayer::Sky)
            .get()
    };
    let top_of_water = |w: &LightWorld, x: i32, z: i32| {
        w.light_at(BlockPos::new(x, surface, z), LightLayer::Sky)
            .get()
    };

    let width = COLUMNS * 16;
    let expected_air = air_above(&world, width / 2, width / 2);
    let expected_water = top_of_water(&world, width / 2, width / 2);
    assert_eq!(expected_air, 15, "open air over the sea is full sky light");

    for x in 0..width {
        for z in 0..width {
            assert_eq!(
                air_above(&world, x, z),
                expected_air,
                "air over the sea at ({x}, {z}), {} blocks from a chunk border",
                (x % 16).min(15 - x % 16).min((z % 16).min(15 - z % 16)),
            );
            assert_eq!(
                top_of_water(&world, x, z),
                expected_water,
                "sea surface at ({x}, {z}), {} blocks from a chunk border",
                (x % 16).min(15 - x % 16).min((z % 16).min(15 - z % 16)),
            );
        }
    }
}

#[test]
fn a_section_replaced_by_solid_stone_takes_its_emitters_light_from_its_neighbour() {
    let mut world = TestWorld::new(2, SECTIONS_Y, 1);
    world.world.update_now([Edit::LoadSection {
        entity: 0,
        pos: SectionPos::new(1, SECTIONS_Y - 1, 0),
        blocks: Arc::new(filled(STONE)),
    }]);
    world.set(BlockPos::new(17, 24, 8), TORCH);
    assert!(world.block_light(BlockPos::new(14, 24, 8)) > 0);

    world.world.update_now([Edit::LoadSection {
        entity: 0,
        pos: SectionPos::new(1, 1, 0),
        blocks: Arc::new(filled(STONE)),
    }]);

    assert_eq!(world.block_light(BlockPos::new(14, 24, 8)), 0);
    world.check_against_reference();
}

mod exhaustive {
    #[test]
    fn three_by_three_water_columns_arriving_one_at_a_time_match_one_pass() {
        super::water_columns_arriving_one_at_a_time_match_one_pass(3);
    }
}
