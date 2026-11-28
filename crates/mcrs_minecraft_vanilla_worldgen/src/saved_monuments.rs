use bevy_ecs::prelude::{Commands, Entity, Query, Res, ResMut, With};
use mcrs_minecraft_anvil::{ChunkStructures, SavedPiece};
use mcrs_minecraft_engine::stored_column::{PendingColumnFacts, SectionChanged, TakenFromStore};
use mcrs_minecraft_engine_world::world_seed::WorldSeed;
use mcrs_minecraft_worldgen_structure::piece::rebuild_monument_rooms;
use mcrs_voxel::{ColumnPos, SectionPos};
use tracing::warn;

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "rebuilds the rooms of a saved ocean monument only for a column that lands from the store with empty rooms"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(5))]
pub(crate) fn rebuild_saved_monument_rooms(
    seed: Res<WorldSeed>,
    mut landed: ResMut<PendingColumnFacts>,
    sections: Query<(Entity, &SectionPos), With<TakenFromStore>>,
    mut commands: Commands,
) {
    for (&(_, column), (structures, _)) in landed.0.iter_mut() {
        if !rebuild_rooms(&mut structures.0, column, seed.0 as i64) {
            continue;
        }
        let section = sections
            .iter()
            .find_map(|(section, &pos)| (ColumnPos::from(pos) == column).then_some(section));
        match section {
            Some(section) => {
                commands.entity(section).try_insert(SectionChanged);
            }
            None => warn!(
                ?column,
                "a rebuilt monument column has no stored section to mark"
            ),
        }
    }
}

pub(crate) fn rebuild_rooms(
    structures: &mut ChunkStructures,
    column: ColumnPos,
    seed: i64,
) -> bool {
    let mut rebuilt = false;
    for start in structures.starts.values_mut() {
        for piece in &mut start.pieces {
            if let SavedPiece::OceanMonumentBuilding(tag) = piece
                && tag.rooms.is_empty()
            {
                rebuilt |= rebuild_monument_rooms(seed, column, tag);
            }
        }
    }
    rebuilt
}
