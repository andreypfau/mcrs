use std::num::NonZeroUsize;

use mcrs_minecraft_server::MinecraftServerPlugins;

#[test]
fn generation_and_both_light_pools_of_a_dimension_fit_the_budget() {
    for budget in 3..=64 {
        let plugins = MinecraftServerPlugins::default()
            .with_thread_budget(NonZeroUsize::new(budget).unwrap());
        let generation = plugins.world_gen.threads_per_dimension.get();
        let light = plugins.lighting.threads_per_stage.get();
        assert!(
            generation + 2 * light <= budget,
            "budget {budget}: {generation} generation and 2 x {light} light threads"
        );
    }
}
