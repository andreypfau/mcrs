#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "a benchmark has no caller to return an error to"
)]
use criterion::{Criterion, criterion_group, criterion_main};
use mcrs_minecraft_worldgen_generator::ColumnCaches;
mod common;
use mcrs_minecraft_worldgen_generator::ColumnBiomes;
use mcrs_minecraft_worldgen_generator::generate_column;
use mcrs_minecraft_worldgen_generator::task::CancellationToken;
use mcrs_voxel::BlockPos;
use mcrs_voxel::LocalPos;
use std::hint::black_box;

use common::support::build_settings_router;

fn y_sections() -> Vec<i32> {
    (-4..20).collect()
}

fn checksum(label: &str, router: &mcrs_minecraft_worldgen_density::router::NoiseRouter) {
    let cancel = CancellationToken::new();
    let y = y_sections();
    let mut checksum = 0u64;
    for i in 0..4 {
        let results = generate_column(
            i,
            -i,
            &y,
            router,
            &ColumnBiomes::None,
            &cancel,
            &mut ColumnCaches::default(),
        );
        for (blocks, _) in results.iter().flatten() {
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        let id = blocks.get(LocalPos::from(BlockPos::new(x, y, z)));
                        checksum = checksum
                            .wrapping_mul(1099511628211)
                            .wrapping_add(id.0 as u64);
                    }
                }
            }
        }
    }
    println!("[{label}] checksum={checksum:#x}");
}

fn bench_settings(c: &mut Criterion, label: &str) {
    let router = build_settings_router(label, 845);
    checksum(label, &router);

    let cancel = CancellationToken::new();
    let y = y_sections();
    let mut group = c.benchmark_group("generate_column");
    group.sample_size(10);
    group.bench_function(label, |b| {
        let mut i = 0i32;
        b.iter(|| {
            let (cx, cz) = (i % 8, i / 8);
            i = (i + 1) % 64;
            black_box(generate_column(
                cx,
                cz,
                &y,
                &router,
                &ColumnBiomes::None,
                &cancel,
                &mut ColumnCaches::default(),
            ))
        });
    });
    group.finish();
}

fn bench_beta(c: &mut Criterion) {
    bench_settings(c, "beta");
}

fn bench_overworld(c: &mut Criterion) {
    bench_settings(c, "overworld");
}

criterion_group!(benches, bench_beta, bench_overworld);
criterion_main!(benches);
