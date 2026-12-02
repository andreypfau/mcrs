use std::sync::Arc;

use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_volume::{Access, BlockVolume, BlockVolumeMut, Denied, Unavailable, Volume};
use mcrs_minecraft_worldgen_feature::placer::WorldGenVolume;
use mcrs_voxel::BlockPos;
use mcrs_voxel::BlockStateId;
use mcrs_voxel::ColumnPos;
use mcrs_voxel::SectionPos;

use crate::ColumnBlocks;
use crate::stages::ColumnRegion;
use crate::staging::RegionSnapshots;
use crate::tests::{
    bare_fill_context, build_beta_router, corpus, corpus_state_of, flat_snapshot, region_of,
};

const CENTRE: ColumnPos = ColumnPos { x: 0, z: 0 };
const Y_SECTIONS: [i32; 1] = [0];

fn empty_region() -> RegionSnapshots {
    let y_sections: Arc<[i32]> = Y_SECTIONS.as_slice().into();
    region_of(CENTRE, |col| {
        flat_snapshot(col, &y_sections, |_| None, None)
    })
}

#[test]
#[cfg(debug_assertions)]
#[should_panic = "left the region"]
fn a_write_past_the_ring_is_a_debug_assertion() {
    let snapshots = empty_region();
    let mut blocks = ColumnBlocks::new(&Y_SECTIONS);
    let ctx = bare_fill_context(build_beta_router());
    let mut cubes = crate::RingCubes::default();
    let mut region = ColumnRegion::new(&snapshots, &mut blocks, &ctx, &mut cubes);
    region.set(BlockPos::new(32, 8, 0), VoxelId::default());
}

#[test]
#[cfg(debug_assertions)]
#[should_panic = "left the region"]
fn a_read_past_the_ring_is_a_debug_assertion() {
    let snapshots = empty_region();
    let mut blocks = ColumnBlocks::new(&Y_SECTIONS);
    let ctx = bare_fill_context(build_beta_router());
    let mut cubes = crate::RingCubes::default();
    let region = ColumnRegion::new(&snapshots, &mut blocks, &ctx, &mut cubes);
    let _ = region.get(BlockPos::new(0, 8, -17));
}

#[test]
fn the_region_grants_its_corners_and_refuses_one_block_past_them() {
    let snapshots = empty_region();
    let mut blocks = ColumnBlocks::new(&Y_SECTIONS);
    let ctx = bare_fill_context(build_beta_router());
    let mut cubes = crate::RingCubes::default();
    let mut region = ColumnRegion::new(&snapshots, &mut blocks, &ctx, &mut cubes);
    let state = corpus().default_state("minecraft:stone").unwrap();
    let (bottom, top) = (0, 15);
    let corners: [((i32, i32), &[(i32, i32)]); 4] = [
        ((-16, -16), &[(-1, 0), (0, -1)]),
        ((31, 31), &[(1, 0), (0, 1)]),
        ((-1, 31), &[(0, 1)]),
        ((31, -1), &[(1, 0)]),
    ];
    for ((x, z), outward) in corners {
        for y in [bottom, top] {
            let at = BlockPos::new(x, y, z);
            assert_eq!(region.access(SectionPos::from(at)), Access::Write, "{at}");
            assert_eq!(region.set_block(at, state), Ok(BlockStateId::AIR), "{at}");
            assert_eq!(region.block(at), Ok(state), "{at}");
            region.set(at, VoxelId(state.number()));
            assert_eq!(region.get(at), VoxelId(state.number()), "{at}");
        }
        for &(dx, dz) in outward {
            let past = BlockPos::new(x + dx, bottom, z + dz);
            assert_eq!(
                region.access(SectionPos::from(past)),
                Access::Outside,
                "{past}"
            );
            assert_eq!(region.block(past), Err(Unavailable::Outside), "{past}");
        }
        for past in [
            BlockPos::new(x, bottom - 1, z),
            BlockPos::new(x, top + 1, z),
        ] {
            assert_eq!(
                region.access(SectionPos::from(past)),
                Access::Outside,
                "{past}"
            );
            assert_eq!(region.block(past), Err(Unavailable::Outside), "{past}");
            assert_eq!(
                region.set_block(past, state),
                Err(Denied::Outside),
                "{past}"
            );
        }
    }

    let mut written: Vec<_> = region
        .finish()
        .iter()
        .map(|(col, delta)| ((col.x, col.z), delta.writes.len()))
        .collect();
    written.sort();
    assert_eq!(
        written,
        vec![((-1, -1), 2), ((-1, 1), 2), ((1, -1), 2), ((1, 1), 2)]
    );
}

#[test]
fn a_rewrite_answers_the_earlier_write() {
    let stone = VoxelId::from(corpus().default_state("minecraft:stone").unwrap().number());
    let y_sections: Arc<[i32]> = Y_SECTIONS.as_slice().into();
    let snapshots = region_of(CENTRE, |col| {
        flat_snapshot(col, &y_sections, |_| Some(stone), None)
    });
    let mut blocks = ColumnBlocks::new(&Y_SECTIONS);
    blocks.unpack(&snapshots[4].sections);
    let ctx = bare_fill_context(build_beta_router());
    let mut cubes = crate::RingCubes::default();
    let mut region = ColumnRegion::new(&snapshots, &mut blocks, &ctx, &mut cubes);
    let (first, second) = (
        corpus().default_state("minecraft:dirt").unwrap(),
        corpus().default_state("minecraft:gravel").unwrap(),
    );
    for at in [BlockPos::new(20, 4, -3), BlockPos::new(5, 4, 9)] {
        assert_eq!(
            region.set_block(at, first),
            Ok(corpus_state_of(stone)),
            "{at}"
        );
        assert_eq!(region.set_block(at, second), Ok(first), "{at}");
        assert_eq!(region.block(at), Ok(second), "{at}");
    }
}

#[test]
fn a_tick_goes_to_the_column_it_falls_in() {
    use mcrs_minecraft_block::fluid_keys::Fluid;
    use mcrs_minecraft_simulation::{PendingTick, ScheduleTicks, TickPriority};

    let snapshots = empty_region();
    let mut blocks = ColumnBlocks::new(&Y_SECTIONS);
    let ctx = bare_fill_context(build_beta_router());
    let mut cubes = crate::RingCubes::default();
    let mut region = ColumnRegion::new(&snapshots, &mut blocks, &ctx, &mut cubes);
    let tick = |pos| PendingTick::Fluid {
        pos,
        fluid: Fluid::Water,
        delay: 0,
        priority: TickPriority::Normal,
    };
    let east = BlockPos::new(20, 8, 3);
    assert_eq!(region.schedule_tick(tick(east)), Ok(()));
    assert_eq!(
        region.schedule_tick(tick(BlockPos::new(32, 8, 0))),
        Err(Denied::Outside)
    );

    let deltas = region.finish();
    assert_eq!(deltas.len(), 1);
    let (col, delta) = &deltas[0];
    assert_eq!(*col, ColumnPos::new(1, 0));
    assert_eq!(delta.ticks, [tick(east)]);
}
