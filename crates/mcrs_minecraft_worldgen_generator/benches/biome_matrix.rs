#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "a benchmark has no caller to return an error to"
)]

mod common;
use mcrs_minecraft_chunk::palette::BiomePalette;
use mcrs_minecraft_resource::{ResourceKeyBuf, ResourceLocationBuf};
use mcrs_minecraft_worldgen_density::aquifer_cells::AquiferCells;
use mcrs_minecraft_worldgen_generator::ColumnBiomes;
use mcrs_minecraft_worldgen_generator::ColumnCaches;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mcrs_minecraft_biome::parameter_list::Preset;
use mcrs_minecraft_biome::source::{BiomeSource, MultiNoiseBiomeSource};
use mcrs_minecraft_registries::{Diagnostics, Registries, Resolver};
use mcrs_minecraft_worldgen_density::router::NoiseRouter;
use mcrs_minecraft_worldgen_generator::multi_noise_biomes::MultiNoiseBiomeTable;
use mcrs_minecraft_worldgen_generator::task::CancellationToken;
use mcrs_minecraft_worldgen_generator::{
    ColumnBlocks, SurfaceIds, SurfaceStates, apply_material_surface, fill_column_dense_any,
};
use mcrs_minecraft_worldgen_surface::MaterialScratch;
use mcrs_minecraft_worldgen_surface::compile::MaterialProgram;

use common::support::{
    biome_id, biomes_of, corpus, corpus_biomes, material_router, test_registries,
};

const NETHER: [&str; 5] = [
    "nether_wastes",
    "crimson_forest",
    "warped_forest",
    "soul_sand_valley",
    "basalt_deltas",
];
const END: [&str; 5] = [
    "the_end",
    "end_barrens",
    "end_highlands",
    "end_midlands",
    "small_end_islands",
];

fn corpus_biome_ids() -> Vec<String> {
    let names: Vec<String> = corpus_biomes()
        .iter()
        .map(|(_, name, _)| name.path().to_owned())
        .collect();
    assert!(names.len() <= 256, "the biome grid stores a u8");
    names
}

fn overworld_subset(names: &[String]) -> Vec<(usize, String)> {
    names
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            !n.starts_with("beta_") && !NETHER.contains(&n.as_str()) && !END.contains(&n.as_str())
        })
        .map(|(i, n)| (i, n.clone()))
        .collect()
}

#[derive(Clone, Copy)]
struct Bench<'a> {
    router: &'a NoiseRouter,
    material: &'a MaterialProgram,
    names: &'a [String],
    ids: &'a Ids,
    registry: &'a Registries,
    y_sections: &'a [i32],
    cancel: &'a CancellationToken,
}

struct Ids {
    surface: std::sync::Arc<SurfaceIds>,
    states: SurfaceStates,
}

fn surface_ids(registries: &Registries) -> Ids {
    let surface = SurfaceIds::resolve(registries, &mut Diagnostics::default())
        .expect("the corpus holds the surface biomes");
    Ids {
        surface: std::sync::Arc::new(surface),
        states: SurfaceStates::new(corpus()),
    }
}

fn fixed_source(registries: &Registries, name: &str) -> BiomeSource {
    BiomeSource::Fixed {
        biome: biome_id(registries, &format!("minecraft:{name}")),
    }
}

fn main() {
    let mut args = std::env::args().skip(1).filter(|a| !a.starts_with("--"));
    let mode = args.next().unwrap_or_else(|| "matrix".to_owned());
    let side: i32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(6);
    let seed: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(845);
    let offsets: Vec<i32> = args
        .next()
        .map(|s| s.split(',').filter_map(|p| p.parse().ok()).collect())
        .unwrap_or_else(|| vec![-128]);

    let names = corpus_biome_ids();
    let registry = test_registries();
    let (router, material) = material_router("overworld", seed, registry);
    let ids = surface_ids(registry);
    let y_sections: Vec<i32> = (-4..20).collect();
    let cancel = CancellationToken::new();

    let bench = Bench {
        router: &router,
        material: &material,
        names: &names,
        ids: &ids,
        registry,
        y_sections: &y_sections,
        cancel: &cancel,
    };
    match mode.as_str() {
        "natural" => {
            for offset in &offsets {
                natural(&bench, side, *offset);
            }
        }
        _ => matrix(&bench, side, &offsets),
    }
}

fn run_pinned(
    bench: &Bench,
    side: i32,
    offset: i32,
    source: &BiomeSource,
    column: &mut ColumnBlocks,
    scratch: &mut MaterialScratch,
) -> Duration {
    let Bench {
        router,
        material,
        ids,
        y_sections,
        cancel,
        ..
    } = *bench;
    let mut total = Duration::ZERO;
    for z in 0..side {
        for x in 0..side {
            let (cx, cz) = (offset + x, offset + z);
            let mut cells = AquiferCells::default();
            let Some(mut filled) = fill_column_dense_any(
                column,
                cx,
                cz,
                y_sections,
                router,
                &mut cells,
                &ColumnBiomes::new(Some(source), None, None).unwrap(),
                None,
                None,
                cancel,
                &mut ColumnCaches::default(),
            ) else {
                continue;
            };
            let t = Instant::now();
            apply_material_surface(
                column,
                cx,
                cz,
                &mut filled.tops,
                &filled.biomes,
                y_sections[0],
                router,
                material,
                &ids.surface,
                &ids.states,
                scratch,
                None,
            );
            total += t.elapsed();
        }
    }
    total
}

fn matrix(bench: &Bench, side: i32, offsets: &[i32]) {
    let Bench {
        router,
        names,
        registry,
        y_sections,
        ..
    } = *bench;
    let overworld = overworld_subset(names);

    let mut column = ColumnBlocks::new(y_sections);
    let mut scratch = MaterialScratch::default();
    let columns = (side * side) as f64 * offsets.len() as f64;

    run_pinned(
        bench,
        2,
        offsets[0],
        &fixed_source(registry, &names[0]),
        &mut column,
        &mut scratch,
    );

    println!(
        "seed={seed} columns={n} per biome over offsets {offsets:?}\n",
        seed = router.world_seed,
        n = columns as u32,
    );

    let mut rows: Vec<(String, f64, usize)> = Vec::new();

    for (id, name) in &overworld {
        let source = fixed_source(registry, name);
        let mut elapsed = Duration::ZERO;
        for offset in offsets {
            elapsed += run_pinned(bench, side, *offset, &source, &mut column, &mut scratch);
        }

        rows.push((name.clone(), elapsed.as_secs_f64() * 1e3 / columns, *id));
    }

    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    println!("{:<28} {:>9}", "biome", "surface");
    for (name, ms, _) in &rows {
        println!("{name:<28} {ms:>7.3}ms");
    }

    let median = {
        let mut v: Vec<f64> = rows.iter().map(|r| r.1).collect();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    println!("\nmedian {median:.3} ms/column");
    for (name, ms, ..) in &rows {
        if *ms > median * 2.0 {
            println!("  {name} is {:.1}x the median", ms / median);
        }
    }
}

fn natural(bench: &Bench, side: i32, offset: i32) {
    let Bench {
        router,
        material,
        names,
        ids,
        registry,
        y_sections,
        cancel,
    } = *bench;
    let overworld =
        ResourceKeyBuf::from_location(ResourceLocationBuf::read("minecraft:overworld").unwrap());
    let multi = MultiNoiseBiomeSource::Preset(Resolver::id(registry, &overworld).unwrap());
    let table = MultiNoiseBiomeTable::of_preset(Preset::Overworld, biomes_of(registry))
        .expect("the overworld preset resolves");
    let natural_source = BiomeSource::MultiNoise(multi.clone());
    let natural = ColumnBiomes::new(Some(&natural_source), Some(Arc::new(table)), None).unwrap();

    let mut column = ColumnBlocks::new(y_sections);
    let mut scratch = MaterialScratch::default();
    let mut per: BTreeMap<u8, (u32, f64, f64)> = BTreeMap::new();

    for z in 0..side {
        for x in 0..side {
            let (cx, cz) = (offset + x, offset + z);
            let mut cells = AquiferCells::default();
            let Some(filled) = fill_column_dense_any(
                &mut column,
                cx,
                cz,
                y_sections,
                router,
                &mut cells,
                &natural,
                None,
                None,
                cancel,
                &mut ColumnCaches::default(),
            ) else {
                continue;
            };
            let dominant = dominant_biome(&filled.biomes);

            let mut tops = filled.tops;
            let t = Instant::now();
            apply_material_surface(
                &mut column,
                cx,
                cz,
                &mut tops,
                &filled.biomes,
                y_sections[0],
                router,
                material,
                &ids.surface,
                &ids.states,
                &mut scratch,
                None,
            );
            let real = t.elapsed().as_secs_f64() * 1e3;

            let source = fixed_source(registry, &names[dominant as usize]);
            let mut cells = AquiferCells::default();
            let pinned_fill = fill_column_dense_any(
                &mut column,
                cx,
                cz,
                y_sections,
                router,
                &mut cells,
                &ColumnBiomes::new(Some(&source), None, None).unwrap(),
                None,
                None,
                cancel,
                &mut ColumnCaches::default(),
            )
            .expect("a fixed source fills the column");
            let mut tops = filled.tops;
            let t = Instant::now();
            apply_material_surface(
                &mut column,
                cx,
                cz,
                &mut tops,
                &pinned_fill.biomes,
                y_sections[0],
                router,
                material,
                &ids.surface,
                &ids.states,
                &mut scratch,
                None,
            );
            let pinned = t.elapsed().as_secs_f64() * 1e3;

            let slot = per.entry(dominant).or_default();
            slot.0 += 1;
            slot.1 += real;
            slot.2 += pinned;
        }
    }

    report(router.world_seed, side, offset, names, per);
}

fn dominant_biome(biomes: &[BiomePalette]) -> u8 {
    let mut counts = [0u32; 256];
    for section in biomes {
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    counts[section.get_cell(x, y, z).unwrap() as usize] += 1;
                }
            }
        }
    }
    counts
        .iter()
        .enumerate()
        .max_by_key(|(_, c)| **c)
        .map(|(i, _)| i as u8)
        .unwrap()
}

fn report(seed: u64, side: i32, offset: i32, names: &[String], per: BTreeMap<u8, (u32, f64, f64)>) {
    println!(
        "seed={} columns={} at [{offset}..{})\n",
        seed,
        side * side,
        offset + side
    );
    println!(
        "{:<28} {:>6} {:>10} {:>10} {:>8}",
        "dominant biome", "cols", "natural", "pinned", "ratio"
    );
    let mut rows: Vec<_> = per.into_iter().collect();
    rows.sort_by_key(|(_, (n, ..))| std::cmp::Reverse(*n));
    for (id, (n, real, pinned)) in rows {
        let (real, pinned) = (real / n as f64, pinned / n as f64);
        println!(
            "{:<28} {n:>6} {real:>8.3}ms {pinned:>8.3}ms {:>7.2}x",
            names[id as usize],
            pinned / real
        );
    }
}
