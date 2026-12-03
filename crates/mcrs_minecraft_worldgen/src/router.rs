use crate::beard::{BeardifierPlacement, beardifier_placement};
use mcrs_minecraft_biome::Biome;
use mcrs_minecraft_block::block_keys::Block;
use mcrs_minecraft_block_predicate::block_state::BlockState;
use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_noise::proto::NoiseParam;
use mcrs_minecraft_registries::{IdSet, KeySet, Registries, Resolve};
use mcrs_minecraft_resource::{RegistryValue, ResourceLocationBuf};
use mcrs_minecraft_worldgen_density::compile::CompileError;
use mcrs_minecraft_worldgen_density::proto::DensityFunctionHolder;
use mcrs_minecraft_worldgen_density::router::{NoiseGeneratorSettings, NoiseRouter, RouterBlocks};
use mcrs_minecraft_worldgen_density::router_key::RouterBuild;
use mcrs_minecraft_worldgen_surface::compile::{MaterialProgram, build_router_and_material};
use mcrs_minecraft_worldgen_surface::{
    MaterialConditionHolder, MaterialInputs, MaterialRuleHolder,
};
use std::collections::BTreeMap;

fn named<T: RegistryValue + Clone + Send + Sync + 'static>(
    registries: &Registries,
) -> BTreeMap<ResourceLocationBuf, T> {
    registries
        .registry::<T>()
        .into_iter()
        .flat_map(|registry| registry.iter())
        .map(|(_, name, value)| (name.clone(), value.clone()))
        .collect()
}

fn density_functions(
    registries: &Registries,
) -> BTreeMap<ResourceLocationBuf, DensityFunctionHolder> {
    named(registries)
}

pub fn build_dimension_router(
    registries: &Registries,
    settings: &NoiseGeneratorSettings,
    seed: u64,
    build: RouterBuild,
    block: &impl Fn(&BlockState) -> Option<VoxelId>,
) -> Result<(NoiseRouter, MaterialProgram), CompileError> {
    let resolve = |state: &BlockState| {
        block(state).ok_or_else(|| CompileError::UnknownBlockState(state.name.as_str().to_string()))
    };
    let stone = BlockState::from(Block::Stone);
    let blocks = RouterBlocks {
        default_block: resolve(settings.default_block.as_ref().unwrap_or(&stone))?,
        default_fluid: resolve(&settings.default_fluid)?,
        water: resolve(&Block::Water.into())?,
        lava: resolve(&Block::Lava.into())?,
    };

    let rules = named::<MaterialRuleHolder>(registries);
    let conditions = named::<MaterialConditionHolder>(registries);
    let biome_tags = registries.tags::<Biome>();
    let biomes = |set: &KeySet<Biome>| {
        let set = IdSet::<Biome>::resolve(set.clone(), registries).ok()?;
        Some(
            set.ids(biome_tags.as_ref()?)
                .map(|id| id.number())
                .collect(),
        )
    };
    let material = MaterialInputs {
        rules: &rules,
        conditions: &conditions,
        block,
        biomes: &biomes,
    };
    build_router_and_material(
        settings,
        &density_functions(registries),
        &named::<NoiseParam>(registries),
        seed,
        build,
        blocks,
        &material,
    )
}

pub fn dimension_beardifier_placement(
    registries: &Registries,
    settings: &NoiseGeneratorSettings,
) -> BeardifierPlacement {
    beardifier_placement(
        &settings.noise_router.final_density,
        &density_functions(registries),
    )
}
