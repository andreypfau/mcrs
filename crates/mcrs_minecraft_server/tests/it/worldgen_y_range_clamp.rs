use mcrs_minecraft_engine_world::palette::non_air_block_count;
use mcrs_minecraft_resource::ResourceLocationBuf;
use mcrs_minecraft_worldgen_density::router_key::RouterBuild;
use mcrs_minecraft_worldgen_generator::ColumnBiomes;
use mcrs_minecraft_worldgen_generator::ColumnCaches;

use mcrs_minecraft_worldgen_builtin as builtin;
use mcrs_minecraft_worldgen_density::compile::build_router;
use mcrs_minecraft_worldgen_density::proto::DensityFunctionHolder;
use mcrs_minecraft_worldgen_density::router::NoiseGeneratorSettings;
use mcrs_minecraft_worldgen_generator::generate_column;
use mcrs_minecraft_worldgen_generator::task::CancellationToken;
use std::collections::BTreeMap;

fn load_noise_settings(name: &str) -> NoiseGeneratorSettings {
    builtin::noise_settings()
        .remove(&ResourceLocationBuf::minecraft(name).unwrap())
        .unwrap_or_else(|| panic!("noise_settings/{name} must be built in"))
}

fn load_beta_density_functions() -> BTreeMap<ResourceLocationBuf, DensityFunctionHolder> {
    builtin::density_functions()
        .into_iter()
        .filter(|(id, _)| id.path().starts_with("beta/"))
        .collect()
}

#[test]
fn beta_sections_outside_noise_range_are_air() {
    let settings = load_noise_settings("beta");
    assert_eq!(settings.noise.min_y, 0, "beta min_y must be 0");
    assert_eq!(settings.noise.height.get(), 128, "beta height must be 128");

    let functions = load_beta_density_functions();
    let noises = BTreeMap::new();
    let router = build_router(
        &settings,
        &functions,
        &noises,
        42,
        RouterBuild::default(),
        mcrs_minecraft_worldgen_density::router::RouterBlocks {
            default_block: mcrs_minecraft_chunk::VoxelId(1),
            default_fluid: mcrs_minecraft_chunk::VoxelId(86),
            water: mcrs_minecraft_chunk::VoxelId(86),
            lava: mcrs_minecraft_chunk::VoxelId(87),
        },
    )
    .expect("the beta noise router compiles");

    assert_eq!(router.noise.min_y, 0);
    assert_eq!(router.noise.height.get(), 128);

    let y_sections: Vec<i32> = (-4..=19).collect();
    let cancel = CancellationToken::new();

    let results = generate_column(
        0,
        0,
        &y_sections,
        &router,
        &ColumnBiomes::None,
        &cancel,
        &mut ColumnCaches::default(),
    );
    assert_eq!(results.len(), y_sections.len());

    for (&sy, result) in y_sections.iter().zip(results.iter()) {
        let section_min_y = sy * 16;
        let section_max_y = section_min_y + 16;
        let inside_range = section_min_y < 128 && section_max_y > 0;

        let (blocks, _biomes) = result.as_ref().expect("section must not be cancelled");

        if !inside_range {
            assert_eq!(
                non_air_block_count(blocks),
                0,
                "section sy={} (Y {}..{}) is outside beta noise range [0,128) but contains {} non-air blocks",
                sy,
                section_min_y,
                section_max_y,
                non_air_block_count(blocks),
            );
        }
    }
}
