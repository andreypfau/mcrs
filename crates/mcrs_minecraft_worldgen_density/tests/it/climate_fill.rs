use crate::vanilla_parity::dimension_router;
use glam::IVec3;
use mcrs_minecraft_noise::sample_grid::SampleGrid;
use mcrs_minecraft_resource::rl;
use mcrs_minecraft_worldgen_density::program::Workspace;
use mcrs_minecraft_worldgen_density::router::CLIMATE_ROOTS;
use mcrs_minecraft_worldgen_density::router_key::RouterBuild;

#[test]
fn one_shared_climate_plan_fills_each_root_as_its_own_plan_does() {
    let shapes = [
        SampleGrid::new(
            IVec3::new(57, 1, 57),
            IVec3::new(-1_812, 0, 3_100),
            IVec3::splat(4),
        ),
        SampleGrid::new(
            IVec3::new(1, 30, 1),
            IVec3::new(400, -64, -9_000),
            IVec3::splat(4),
        ),
        SampleGrid::new(IVec3::ONE, IVec3::new(-33, 72, 51), IVec3::ONE),
        SampleGrid::new(
            IVec3::new(18, 96, 10),
            IVec3::new(-36, -64, 124),
            IVec3::splat(4),
        ),
    ];
    let mut ws = Workspace::new();
    let routers = [rl!("minecraft:overworld"), rl!("minecraft:nether")]
        .map(|settings| dimension_router(&settings.to_buf(), 845, RouterBuild::default()));
    for (router, volume) in routers
        .iter()
        .flat_map(|router| shapes.iter().map(move |volume| (router, volume)))
    {
        let mut alone = vec![0.0f32; CLIMATE_ROOTS.len() * volume.len()];
        router.fill_roots(&mut ws, volume, &CLIMATE_ROOTS, &mut alone);
        let mut shared = vec![0.0f32; alone.len()];
        router.fill_climate(&mut ws, volume, &mut shared);
        let differ = alone
            .iter()
            .zip(&shared)
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        assert_eq!(
            differ,
            0,
            "size {:?} at {:?}",
            volume.size(),
            volume.min_block()
        );
    }
}
