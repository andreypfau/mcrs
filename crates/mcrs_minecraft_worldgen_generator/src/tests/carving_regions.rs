use crate::GenerationScratch;
use mcrs_minecraft_resource::rl;
use mcrs_minecraft_worldgen_density::aquifer_cells::AquiferCells;
use std::collections::HashMap;
use std::sync::Arc;

use mcrs_minecraft_biome::climate::ParameterPoint;
use mcrs_minecraft_biome::parameter_list::Preset;
use mcrs_minecraft_biome::source::{BiomeSource, MultiNoiseBiomeSource};
use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_value_provider::{FloatProvider, HeightContext};
use mcrs_minecraft_worldgen_carver::config::CarverConfig;
use mcrs_minecraft_worldgen_carver::mask::CarvingMask;
use mcrs_minecraft_worldgen_density::program::Workspace;
use mcrs_minecraft_worldgen_density::router::NoiseRouter;
use mcrs_voxel::ColumnPos;

use super::beta_surface::build_beta_biome_source;
use super::carvers_of;
use super::surface::{fill_context, overworld_biome_registry, overworld_material_router};
use super::{build_settings_router, corpus};
use crate::ColumnBlocks;
use crate::generation_planner::{
    ColumnCarving, ColumnPlan, GenerationPlanner, PlanCarving, PlanInputs, PlanJob, PlanKey,
};
use crate::modern_carvers::{
    CarverBiomeTable, ColumnSpan, ModernCarverBlockIds, carve_sources, whole_climate_space,
};
use crate::stages::{ColumnGenerator, FillContext, extent, fill_pooled, plan_alone};

fn table(preset: Preset, width: i32) -> CarverBiomeTable {
    CarverBiomeTable::from_climate(preset.parameter_list(), carvers_of)
        .with_region(width)
        .expect("a modern table takes a region width")
}

fn inputs<'a>(
    router: &'a NoiseRouter,
    carving: PlanCarving<'a>,
    height: HeightContext,
) -> PlanInputs<'a> {
    PlanInputs {
        router,
        world_seed: router.world_seed as i64,
        height,
        carving,
        structures: None,
    }
}

pub(super) fn planned_mask(
    planner: &mut GenerationPlanner,
    router: &NoiseRouter,
    table: &CarverBiomeTable,
    height: HeightContext,
    (x, z): (i32, i32),
) -> CarvingMask {
    let inputs = inputs(router, PlanCarving::Regions(table), height);
    match planner
        .plan_now(&inputs, ColumnPos::new(x, z), &mut Workspace::new())
        .map(|plan| plan.carving)
    {
        Some(ColumnCarving::Mask(mask)) => mask,
        _ => panic!("a modern table plans a mask for column ({x}, {z})"),
    }
}

fn per_column(
    router: &NoiseRouter,
    table: &CarverBiomeTable,
    height: HeightContext,
    (x, z): (i32, i32),
) -> CarvingMask {
    let inputs = inputs(router, PlanCarving::Windows(table), height);
    let Some(ColumnCarving::Window(window)) = GenerationPlanner::default()
        .plan_now(&inputs, ColumnPos::new(x, z), &mut Workspace::new())
        .map(|plan| plan.carving)
    else {
        panic!("a window plan carries a source window");
    };
    carve_sources(
        || panic!("no Beta carver runs in a modern dimension"),
        x,
        z,
        router.world_seed as i64,
        table,
        &window,
        height,
    )
}

fn square(x: i32, z: i32, width: i32) -> Vec<(i32, i32)> {
    (x..x + width)
        .flat_map(|x| (z..z + width).map(move |z| (x, z)))
        .collect()
}

fn assert_regions_match_columns(
    router: &NoiseRouter,
    preset: Preset,
    width: i32,
    columns: &[(i32, i32)],
) -> usize {
    let seed = router.world_seed;
    let height = extent(router);
    let regional = table(preset, width);
    let alone = table(preset, 1);
    let mut planner = GenerationPlanner::default();
    let mut carved = 0;
    for &(x, z) in columns {
        let slot = planned_mask(&mut planner, router, &regional, height, (x, z));
        let expected = per_column(router, &alone, height, (x, z));
        assert!(
            slot == expected,
            "column ({x}, {z}) of a width {width} region, {} seed {seed}, differs from the \
             column carved on its own",
            preset.name()
        );
        carved += usize::from(!expected.is_empty());
    }
    carved
}

fn land() -> NoiseRouter {
    build_settings_router("overworld", 12345)
}

#[test]
fn a_region_slot_equals_the_column_carved_alone() {
    let carved = assert_regions_match_columns(&land(), Preset::Overworld, 4, &square(8, -8, 4));
    assert!(
        carved > 0,
        "the land region carved nothing, so nothing was compared"
    );
}

#[test]
fn a_region_is_keyed_by_floor_and_reach_built_once_and_evicted_out_of_reach() {
    let router = land();
    a_column_below_zero_belongs_to_the_region_below_zero(&router);
    a_source_past_a_columns_reach_does_not_carve_it_through_a_shared_region(&router);
    a_region_asked_for_by_each_of_its_columns_is_built_once(&router);
    retain_drops_the_regions_no_wanted_column_reaches(&router);
    a_reset_planner_carves_another_seed_like_a_fresh_one(
        &router,
        &build_settings_router("overworld", 845),
    );
    a_reset_planner_carves_another_height_like_a_fresh_one(&router);
    a_job_of_an_old_context_keeps_the_new_pending_request(&router);
    a_region_of_one_column_equals_the_column_carved_alone(&router);
}

fn a_column_below_zero_belongs_to_the_region_below_zero(router: &NoiseRouter) {
    let height = extent(router);
    let regional = table(Preset::Overworld, 3);
    let alone = table(Preset::Overworld, 1);
    let mut planner = GenerationPlanner::default();

    let mut carved = 0;
    let mut ask = |x: i32, z: i32| {
        let slot = planned_mask(&mut planner, router, &regional, height, (x, z));
        let expected = per_column(router, &alone, height, (x, z));
        assert!(slot == expected, "column ({x}, {z})");
        carved += usize::from(!expected.is_empty());
        regional.region_of(ColumnPos::new(x, z)).region
    };

    let below = ask(-1, 0);
    let first_below = ask(-3, 0);
    let above = ask(0, 0);
    let last_above = ask(2, 2);
    let beside = ask(0, -1);

    assert_eq!(below, first_below);
    assert_eq!(above, last_above);
    assert_ne!(below, above);
    assert_ne!(above, beside);
    assert!(carved > 0, "every column compared was empty");
}

fn long_canyon_table(width: i32) -> CarverBiomeTable {
    let mut canyon: CarverConfig =
        mcrs_minecraft_worldgen_testing::read("carver", &rl!("minecraft:canyon").to_buf());
    let CarverConfig::Canyon {
        probability, shape, ..
    } = &mut canyon
    else {
        panic!("the shipped canyon is a canyon");
    };
    *probability = 1.0;
    shape.distance_factor = FloatProvider::Constant(5.0);
    let entries: Vec<(ParameterPoint, String)> =
        vec![(whole_climate_space(), "minecraft:plains".to_owned())];
    CarverBiomeTable::from_entries(entries, move |_| Arc::from([canyon.clone()]))
        .expect("one biome")
        .with_region(width)
        .expect("a modern table takes a region width")
}

fn a_source_past_a_columns_reach_does_not_carve_it_through_a_shared_region(router: &NoiseRouter) {
    let height = extent(router);
    let regional = long_canyon_table(4);
    let alone = long_canyon_table(1);
    let mut planner = GenerationPlanner::default();

    let mut carved = 0;
    for (x, z) in square(0, 0, 4) {
        let slot = planned_mask(&mut planner, router, &regional, height, (x, z));
        let expected = per_column(router, &alone, height, (x, z));
        assert!(
            slot == expected,
            "column ({x}, {z}) was carved by a source outside its own source radius"
        );
        carved += usize::from(!expected.is_empty());
    }
    assert!(carved > 0, "the canyons carved nothing");
}

fn a_region_asked_for_by_each_of_its_columns_is_built_once(router: &NoiseRouter) {
    let height = extent(router);
    let shared = table(Preset::Overworld, 4);
    let inputs = inputs(router, PlanCarving::Regions(&shared), height);
    let columns = square(0, 0, 4);
    let mut planner = GenerationPlanner::default();
    let mut ws = Workspace::new();
    let mut plans = HashMap::new();
    let mut builds = 0;
    while plans.len() < columns.len() {
        let mut jobs = Vec::new();
        for &(x, z) in &columns {
            if let Some(plan) = planner.fill(
                &inputs,
                ColumnPos::new(x, z),
                ColumnSpan::around(ColumnPos::new(x, z), 0),
                &mut jobs,
            ) {
                plans.insert((x, z), plan);
            }
        }
        assert!(
            !jobs.is_empty() || plans.len() == columns.len(),
            "planning stalled with {} of {} columns planned",
            plans.len(),
            columns.len()
        );
        builds += jobs
            .iter()
            .filter(|job| matches!(job.key(), PlanKey::Region(_)))
            .count();
        for job in jobs {
            planner.accept(job.run(&inputs, &mut ws));
        }
    }

    assert_eq!(builds, 1);
    for (column, plan) in &plans {
        let ColumnCarving::Mask(mask) = &plan.carving else {
            panic!("column {column:?} has no mask");
        };
        assert!(
            *mask == per_column(router, &shared, height, *column),
            "column {column:?}"
        );
    }
}

fn retain_drops_the_regions_no_wanted_column_reaches(router: &NoiseRouter) {
    let height = extent(router);
    let kept = table(Preset::Overworld, 2);
    let inputs = inputs(router, PlanCarving::Regions(&kept), height);
    let mut planner = GenerationPlanner::default();
    let mut ws = Workspace::new();
    for region in 0..4 {
        planner.plan_now(&inputs, ColumnPos::new(region * 2, 0), &mut ws);
    }
    let held = planner.held();

    planner.retain(&inputs, [ColumnPos::new(0, 0)], 0);
    assert!(planner.held() < held);

    let mut jobs = Vec::new();
    assert!(
        planner
            .fill(
                &inputs,
                ColumnPos::new(1, 1),
                ColumnSpan::around(ColumnPos::new(1, 1), 0),
                &mut jobs
            )
            .is_some(),
        "a region a wanted column reaches is held"
    );
    assert!(jobs.is_empty());

    assert!(
        planner
            .fill(
                &inputs,
                ColumnPos::new(6, 0),
                ColumnSpan::around(ColumnPos::new(6, 0), 0),
                &mut jobs
            )
            .is_none()
    );
    let keys: Vec<_> = jobs.iter().map(|job| job.key()).collect();
    assert_eq!(
        keys,
        [PlanKey::Region(kept.region_of(ColumnPos::new(6, 0)).region)],
        "an evicted region is built again from the source tiles still held"
    );
}

fn a_reset_planner_carves_another_seed_like_a_fresh_one(first: &NoiseRouter, second: &NoiseRouter) {
    let shared = table(Preset::Overworld, 2);
    let alone = table(Preset::Overworld, 1);
    let mut planner = GenerationPlanner::default();
    for router in [first, second, first] {
        planner.reset();
        let seed = router.world_seed;
        let height = extent(router);
        for (x, z) in square(0, 0, 2) {
            let slot = planned_mask(&mut planner, router, &shared, height, (x, z));
            let expected = per_column(router, &alone, height, (x, z));
            assert!(slot == expected, "seed {seed} column ({x}, {z})");
        }
    }
    let differing = square(0, 0, 2)
        .into_iter()
        .filter(|&column| {
            let [a, b] =
                [first, second].map(|router| per_column(router, &alone, extent(router), column));
            a != b
        })
        .count();
    assert!(differing > 0, "the two seeds carve the same columns alike");
}

fn a_reset_planner_carves_another_height_like_a_fresh_one(router: &NoiseRouter) {
    let tall = extent(router);
    let short = HeightContext {
        min_y: 0,
        depth: 256,
        sea_level: 63,
    };
    let shared = table(Preset::Overworld, 2);
    let alone = table(Preset::Overworld, 1);
    let mut planner = GenerationPlanner::default();
    for height in [tall, short, tall] {
        planner.reset();
        for (x, z) in square(0, 0, 2) {
            let slot = planned_mask(&mut planner, router, &shared, height, (x, z));
            let expected = per_column(router, &alone, height, (x, z));
            assert_eq!(slot.min_y(), expected.min_y());
            assert_eq!(slot.max_y(), expected.max_y());
            assert!(slot == expected, "{height:?} column ({x}, {z})");
        }
    }
}

fn a_job_of_an_old_context_keeps_the_new_pending_request(router: &NoiseRouter) {
    let shared = table(Preset::Overworld, 4);
    let inputs = inputs(router, PlanCarving::Regions(&shared), extent(router));
    let column = ColumnPos::new(0, 0);
    let mut planner = GenerationPlanner::default();
    let mut old = Vec::new();
    assert!(
        planner
            .fill(&inputs, column, ColumnSpan::around(column, 0), &mut old)
            .is_none()
    );
    planner.reset();
    let mut new = Vec::new();
    assert!(
        planner
            .fill(&inputs, column, ColumnSpan::around(column, 0), &mut new)
            .is_none()
    );
    let keys = |jobs: &[PlanJob]| jobs.iter().map(PlanJob::key).collect::<Vec<_>>();
    assert!(
        !old.is_empty() && keys(&old) == keys(&new),
        "both contexts ask for the same source tiles"
    );
    for job in &old {
        planner.abandon(job.ticket());
    }
    let mut again = Vec::new();
    assert!(
        planner
            .fill(&inputs, column, ColumnSpan::around(column, 0), &mut again)
            .is_none()
    );
    assert!(
        again.is_empty(),
        "a job abandoned in the old context dropped a request of the new one"
    );
}

fn a_region_of_one_column_equals_the_column_carved_alone(router: &NoiseRouter) {
    let height = extent(router);
    let single = table(Preset::Overworld, 1);
    let mut planner = GenerationPlanner::default();
    for (x, z) in square(-2, -2, 4) {
        let slot = planned_mask(&mut planner, router, &single, height, (x, z));
        let expected = per_column(router, &single, height, (x, z));
        assert!(slot == expected, "column ({x}, {z})");
    }
}

#[test]
fn a_beta_table_refuses_a_region() {
    let (source, _) = build_beta_biome_source();
    assert!(super::beta_carver_table(&source).with_region(4).is_none());
}
fn overworld_context(seed: u64) -> FillContext {
    let (registry, ids) = overworld_biome_registry();
    let (router, material) = overworld_material_router(seed, &ids);
    let source = BiomeSource::MultiNoise(MultiNoiseBiomeSource::Preset(super::parameter_list_id(
        Preset::Overworld.name(),
    )));
    let mut context = fill_context(router, material, registry, source);
    let bedrock: VoxelId = corpus()
        .default_state("minecraft:bedrock")
        .unwrap()
        .number()
        .into();
    if let ColumnGenerator::Modern { carver_blocks, .. } = &mut context.program.generator {
        *carver_blocks = Arc::new(ModernCarverBlockIds::for_test(vec![bedrock]));
    }
    context
}

fn fill(context: &FillContext, (x, z): (i32, i32), plan: ColumnPlan) -> (ColumnBlocks, Vec<u16>) {
    let mut scratch = GenerationScratch::default();
    let mut cells = AquiferCells::default();
    let snapshot = fill_pooled(
        context,
        ColumnPos::new(x, z),
        plan,
        None,
        &mut cells,
        &mut scratch,
    )
    .expect("the dimension has a noise router");
    let mut blocks = Vec::new();
    for section in &snapshot.sections {
        match section {
            Some((palette, _)) => palette.0.for_each(|state| blocks.push(state.0)),
            None => blocks.push(u16::MAX),
        }
    }
    (scratch.column, blocks)
}

fn generate(
    context: &FillContext,
    order: &[(i32, i32)],
    threads: usize,
) -> HashMap<(i32, i32), Vec<u16>> {
    let inputs = context.plan_inputs().expect("the context carves");
    let mut planner = GenerationPlanner::default();
    let mut ws = Workspace::new();
    let mut plans: Vec<_> = order
        .iter()
        .map(|&(x, z)| {
            let plan = planner
                .plan_now(&inputs, ColumnPos::new(x, z), &mut ws)
                .expect("a column is planned");
            ((x, z), plan)
        })
        .collect();
    let chunk = plans.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let mut workers = Vec::new();
        while !plans.is_empty() {
            let share = plans.split_off(plans.len().saturating_sub(chunk));
            workers.push(scope.spawn(move || {
                share
                    .into_iter()
                    .map(|(column, plan)| (column, fill(context, column, plan).1))
                    .collect::<Vec<_>>()
            }));
        }
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a worker finished"))
            .collect()
    })
}

#[derive(Clone, Copy)]
enum Order {
    AsGiven,
    Reversed,
    Strided,
}

type Configuration = (i32, Order, usize);

const EVERY_CONFIGURATION: [Configuration; 6] = [
    (4, Order::AsGiven, 1),
    (4, Order::Reversed, 1),
    (3, Order::Strided, 1),
    (8, Order::Strided, 1),
    (4, Order::AsGiven, 4),
    (3, Order::Reversed, 4),
];

fn spread_columns() -> Vec<(i32, i32)> {
    square(-4, -2, 4)
        .into_iter()
        .chain(square(4, 4, 3))
        .collect()
}

fn assert_blocks_independent_of_region_order_and_cache(
    seed: u64,
    surfaced: bool,
    columns: &[(i32, i32)],
    configurations: &[Configuration],
) {
    let mut reversed = columns.to_vec();
    reversed.reverse();
    let strided: Vec<_> = (0..columns.len())
        .map(|index| columns[(index * 7) % columns.len()])
        .collect();
    assert_eq!(
        strided
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        columns.len(),
        "the stride visits each column once"
    );

    let mut context = overworld_context(seed);
    if !surfaced {
        context.material = None;
    }
    let with = |context: &mut FillContext, width| {
        context.program.carvers = Some(Arc::new(table(Preset::Overworld, width)));
    };

    with(&mut context, 1);
    let expected = generate(&context, columns, 1);
    assert!(
        expected.values().any(|blocks| blocks.contains(&0)),
        "the baseline generated no air at all"
    );

    for &(width, order, threads) in configurations {
        let order = match order {
            Order::AsGiven => columns,
            Order::Reversed => &reversed,
            Order::Strided => &strided,
        };
        with(&mut context, width);
        let got = generate(&context, order, threads);
        for column in columns {
            assert!(
                got[column] == expected[column],
                "seed {seed} surfaced {surfaced}: column {column:?} differs at width {width}, \
                 {threads} thread(s)"
            );
        }
    }
}

#[test]
fn a_columns_blocks_do_not_depend_on_the_region_the_order_or_the_cache() {
    assert_blocks_independent_of_region_order_and_cache(
        12345,
        true,
        &square(-2, -2, 3),
        &[EVERY_CONFIGURATION[2], EVERY_CONFIGURATION[5]],
    );
}

type Pair = ((i32, i32), (i32, i32));

fn wet_border_pairs(
    context: &FillContext,
    filled: &HashMap<(i32, i32), ColumnBlocks>,
) -> Vec<Pair> {
    let router = context.router.as_deref().expect("a noise context");
    let height = extent(router);
    let table = context
        .program
        .carvers
        .as_ref()
        .expect("the context carries a carver table");
    let water = router.water_state;
    let mut planner = GenerationPlanner::default();
    let masks: HashMap<_, _> = filled
        .keys()
        .map(|&column| {
            let mask = planned_mask(&mut planner, router, table, height, column);
            (column, mask)
        })
        .collect();

    let wet = |at: (i32, i32), x: i32, y: i32, z: i32| {
        masks[&at].contains(x, y, z)
            && !masks[&at].contains(x, y + 1, z)
            && filled[&at].get(x, y + 1, z) == Some(water)
    };
    let mut pairs = Vec::new();
    for &(x, z) in filled.keys() {
        let low = (x, z);
        for (high, along_x) in [((x + 1, z), true), ((x, z + 1), false)] {
            if !filled.contains_key(&high) {
                continue;
            }
            let touches = (masks[&low].min_y()..=masks[&low].max_y()).any(|y| {
                (0..16).any(|along| {
                    let (low_at, high_at) = if along_x {
                        ((15, along), (0, along))
                    } else {
                        ((along, 15), (along, 0))
                    };
                    wet(low, low_at.0, y, low_at.1) && wet(high, high_at.0, y, high_at.1)
                })
            });
            if touches {
                pairs.push((low, high));
            }
        }
    }
    pairs.sort_unstable();
    pairs
}

fn crosses_regions(width: i32, (low, high): Pair) -> bool {
    low.0.div_euclid(width) != high.0.div_euclid(width)
        || low.1.div_euclid(width) != high.1.div_euclid(width)
}

fn assert_blocks_independent_of_width(
    seed: u64,
    origin: i32,
    side: i32,
    widths: &[i32],
    threads: usize,
    at_least: usize,
) {
    let columns = square(origin, origin, side);
    let mut context = overworld_context(seed);
    context.program.carvers = Some(Arc::new(table(Preset::Overworld, 1)));

    let (buffers, expected): (HashMap<_, _>, HashMap<_, _>) = columns
        .iter()
        .map(|&column| {
            let (buffer, blocks) = fill(
                &context,
                column,
                plan_alone(&context, ColumnPos::new(column.0, column.1)),
            );
            ((column, buffer), (column, blocks))
        })
        .unzip();
    let wet = wet_border_pairs(&context, &buffers);

    for &width in widths {
        let crossing = wet
            .iter()
            .filter(|pair| crosses_regions(width, **pair))
            .count();
        assert!(
            crossing >= at_least,
            "seed {seed}, columns {origin}..{}: only {crossing} column borders with carved cells \
             under water on both sides lie between two regions of width {width}, {at_least} \
             are needed for the comparison to mean anything",
            origin + side
        );

        context.program.carvers = Some(Arc::new(table(Preset::Overworld, width)));

        let router = context.router.as_deref().expect("a noise context");
        let regional = context.program.carvers.as_ref().expect("a carver table");
        let alone = table(Preset::Overworld, 1);
        let height = extent(router);
        let mut planner = GenerationPlanner::default();
        for column in wet
            .iter()
            .filter(|pair| crosses_regions(width, **pair))
            .flat_map(|&(low, high)| [low, high])
        {
            let slot = planned_mask(&mut planner, router, regional, height, column);
            let alone = per_column(router, &alone, height, column);
            assert!(
                slot == alone,
                "seed {seed}: the mask of column {column:?} at region width {width} differs from \
                 the column carved on its own"
            );
        }

        let got = generate(&context, &columns, threads);
        for column in &columns {
            assert!(
                got[column] == expected[column],
                "seed {seed}: column {column:?} differs at region width {width}"
            );
        }
    }
}

#[test]
fn a_columns_blocks_do_not_depend_on_the_region_width() {
    assert_blocks_independent_of_width(845, -2, 4, &[2], 1, 3);
}

mod exhaustive {
    use super::*;

    #[test]
    fn an_ocean_and_a_nether_region_slot_equal_the_column_carved_alone() {
        let ocean = build_settings_router("overworld", 845);
        let nether = build_settings_router("nether", 12345);
        let carved = [
            assert_regions_match_columns(&ocean, Preset::Overworld, 4, &square(-4, -4, 4)),
            assert_regions_match_columns(&nether, Preset::Nether, 4, &square(-4, 0, 4)),
        ];
        assert!(
            carved.iter().all(|&carved| carved > 0),
            "a region carved nothing, so nothing was compared: ocean, nether {carved:?}"
        );
    }

    #[test]
    fn a_region_slot_equals_the_per_column_sources_at_every_width_and_origin() {
        let mut carved = 0;
        for seed in [12345, 845, 7] {
            let router = build_settings_router("overworld", seed);
            for width in [2, 3, 4, 5, 8] {
                for origin in [-width, -1, 0] {
                    carved += assert_regions_match_columns(
                        &router,
                        Preset::Overworld,
                        width,
                        &square(origin, 3 - origin, width),
                    );
                }
            }
        }
        let nether = build_settings_router("nether", 12345);
        for width in [3, 4] {
            carved += assert_regions_match_columns(
                &nether,
                Preset::Nether,
                width,
                &square(-width, -1, width),
            );
        }
        assert!(carved > 0);
    }

    #[test]
    fn column_blocks_ignore_region_order_and_cache_at_every_seed() {
        for (seed, surfaced) in [(12345, true), (845, true), (845, false)] {
            assert_blocks_independent_of_region_order_and_cache(
                seed,
                surfaced,
                &spread_columns(),
                &EVERY_CONFIGURATION,
            );
        }
    }

    #[test]
    fn a_columns_blocks_do_not_depend_on_the_region_width_at_every_seed() {
        assert_blocks_independent_of_width(845, -4, 8, &[4], 1, 3);
        for seed in [845, 12345, 7, 1] {
            for origin in [-8, -5] {
                assert_blocks_independent_of_width(seed, origin, 16, &[2, 3, 4, 5, 8], 4, 5);
            }
        }
    }
}
