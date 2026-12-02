use bevy::math::DVec3;
use bevy::prelude::*;
use mcrs_minecraft_block::definition::{BlockDefinitions, Blocks};
use mcrs_minecraft_engine_world::entity::physics::Transform as PhysicsTransform;
use mcrs_minecraft_entity::entity_type_keys::EntityType;
use mcrs_minecraft_entity_attribute::AttributeInstances;
use mcrs_minecraft_entity_visual::{ClientEntity, Motion, SyncedData, dimensions};
use mcrs_minecraft_physics::Aabb;
use mcrs_minecraft_volume::BlockVolume;

use crate::block_target::{EntityBox, Reach, Target, target};
use crate::column_store::ColumnStore;
use crate::local_motion::{self, LocalMotion};
use crate::player::{Player, look_direction};
use crate::section::AIR;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameTarget(pub Option<Target>);

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameTargetSystems;

pub type Targets = (
    Entity,
    &'static ClientEntity,
    &'static Motion,
    &'static SyncedData,
);

#[must_use]
pub fn pick(
    transform: &PhysicsTransform,
    motion: Option<&LocalMotion>,
    reach: Reach,
    blocks: &BlockDefinitions,
    store: &ColumnStore,
    targets: &Query<Targets, Without<Player>>,
) -> Option<Target> {
    let eye = transform.translation + DVec3::Y * f64::from(local_motion::eye_height(motion));
    let rotation = transform.rotation;
    let direction = look_direction(rotation.yaw(), rotation.pitch())
        .as_dvec3()
        .normalize();
    let boxes = targets.iter().filter_map(|(entity, client, motion, data)| {
        if matches!(client.kind, EntityType::Item | EntityType::ExperienceOrb) || data.is_dying() {
            return None;
        }
        let size = dimensions(client, data)?;
        let aabb = Aabb::of_body(motion.current.position, size.width, size.height);
        Some(EntityBox {
            entity,
            min: aabb.min,
            max: aabb.max,
        })
    });
    target(
        eye,
        direction,
        reach,
        |pos| {
            let state = store.block(pos).unwrap_or(AIR);
            blocks.shape(blocks.state(state).selection_shape)
        },
        boxes,
    )
}

pub(crate) fn aim_frame(
    player: Single<
        (
            &PhysicsTransform,
            Option<&LocalMotion>,
            Option<&AttributeInstances>,
            &mut FrameTarget,
        ),
        With<Player>,
    >,
    blocks: Option<Res<Blocks>>,
    store: Option<Res<ColumnStore>>,
    targets: Query<Targets, Without<Player>>,
) {
    let (transform, motion, instances, mut frame) = player.into_inner();
    let target = match (instances.and_then(Reach::from_instances), blocks, store) {
        (Some(reach), Some(blocks), Some(store)) => {
            pick(transform, motion, reach, &blocks.0, &store, &targets)
        }
        _ => None,
    };
    frame.set_if_neq(FrameTarget(target));
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bevy::math::DVec3;
    use mcrs_minecraft_block::definition::build_block_definitions;
    use mcrs_minecraft_engine_world::entity::physics::Rotation;
    use mcrs_minecraft_entity::attribute_bases;
    use mcrs_minecraft_entity::entity_type_keys::EntityType;
    use mcrs_minecraft_entity_visual::{ClientEntity, Motion, Placement, SyncedData};
    use mcrs_minecraft_protocol::uuid::Uuid;

    use super::*;
    use crate::block_breaking::BlockBreakingPlugin;
    use crate::block_target::EntityHit;

    #[test]
    fn chr_show_001_the_frame_target_follows_the_view_in_each_frame() {
        let (definitions, _) = build_block_definitions::<&str>(&[], Vec::new()).unwrap();
        let mut app = App::new();
        app.add_plugins(BlockBreakingPlugin)
            .insert_resource(Blocks(Arc::new(definitions)))
            .init_resource::<ColumnStore>();
        let player = app
            .world_mut()
            .spawn((
                Player,
                PhysicsTransform::from_translation(DVec3::ZERO),
                AttributeInstances::new(attribute_bases(EntityType::Player).unwrap()),
            ))
            .id();
        let pig = app
            .world_mut()
            .spawn((
                ClientEntity {
                    network_id: 1,
                    uuid: Uuid::from_u128(1),
                    kind: EntityType::Pig,
                },
                Motion::new(
                    Placement::new(DVec3::new(0.0, 1.0, 2.0), 0.0, 0.0),
                    DVec3::ZERO,
                ),
                SyncedData::default(),
            ))
            .id();
        let target = |app: &mut App| {
            app.update();
            app.world().get::<FrameTarget>(player).unwrap().0
        };
        assert!(matches!(
            target(&mut app),
            Some(Target::Entity(EntityHit { entity, .. })) if entity == pig
        ));
        app.world_mut()
            .get_mut::<PhysicsTransform>(player)
            .unwrap()
            .rotation = Rotation::new(180.0, 0.0);
        assert_eq!(target(&mut app), None);
    }
}
