use bevy_ecs::entity::Entity;
use bevy_ecs::query::With;
use bevy_ecs::query::Without;
use bevy_ecs::system::Commands;
use bevy_ecs::system::Local;
use bevy_ecs::system::Populated;
use bevy_ecs::system::Res;
use glam::DVec3;
use mcrs_minecraft_engine_entity_motion::MotionKind;
use mcrs_minecraft_engine_entity_motion::MotionState;
use mcrs_minecraft_engine_entity_motion_replication::Appearance;
use mcrs_minecraft_engine_entity_motion_replication::SpawnOrder;
use mcrs_minecraft_engine_item::Dropped;
use mcrs_minecraft_engine_item::Stacks;
use mcrs_minecraft_engine_world::entity_births::EntityBirths;
use mcrs_minecraft_entity::EntityTypeData;
use mcrs_minecraft_entity_key::BirthSequences;
use mcrs_minecraft_entity_key::BirthSource;
use mcrs_minecraft_entity_key::KeyedStream;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_entity::ItemEntity;
use mcrs_minecraft_item_entity::Start;
use mcrs_minecraft_item_table::ItemTable;
use mcrs_minecraft_physics::Body;
use mcrs_minecraft_physics::EntityState;
use mcrs_minecraft_physics::MotionRow;
use mcrs_minecraft_physics::block_at;
use mcrs_minecraft_replication::SpawnLook;

use crate::Form;
use crate::item_spawn_request::FixedKey;
use crate::launch::Launching;
use crate::wire_stack::wire_stack_of;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Newcomer {
    sequence: Option<u64>,
    index: usize,
    stack: Entity,
}

fn motion_row() -> MotionRow {
    MotionRow {
        lifetime: None,
        ..MotionRow::item()
    }
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "writes the wire form of the stack of each new item entity into a buffer, only for entities that lack a motion state"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(17))]
pub(crate) fn spawn_motions(
    mut commands: Commands,
    pending: Populated<
        (Entity, &Dropped, Option<&Launching>, Option<&FixedKey>),
        (With<Kind>, Without<MotionState>),
    >,
    births: EntityBirths,
    mut sequences: Local<BirthSequences>,
    mut stacks: Stacks,
    table: Res<ItemTable>,
    mut bytes: Local<Vec<u8>>,
    mut batch: Local<Vec<Newcomer>>,
) {
    batch.clear();
    for (index, (stack, _, launching, _)) in pending.iter().enumerate() {
        batch.push(Newcomer {
            sequence: launching.map(|launching| launching.sequence),
            index,
            stack,
        });
    }
    batch.sort_unstable_by_key(|newcomer| (newcomer.sequence, newcomer.index));
    for newcomer in batch.iter() {
        let Ok((stack, dropped, launching, fixed)) = pending.get(newcomer.stack) else {
            continue;
        };
        let Some(wire) = wire_stack_of(&mut stacks, &table, stack, &mut bytes) else {
            commands.entity(stack).despawn();
            continue;
        };
        let (source, form) = match launching {
            Some(launching) => (launching.source, launching.form),
            None => (
                BirthSource::Block(block_at(dropped.pos)),
                Form::Fixed(Start {
                    position: dropped.pos,
                    velocity: DVec3::ZERO,
                }),
            ),
        };
        let key = match fixed {
            Some(fixed) => fixed.0,
            None => births.born(&source, sequences.next(births.tick(), &source)),
        };
        let start = form.start(&KeyedStream::new(&key, births.tick()));
        let body = Body {
            position: start.position,
            velocity: start.velocity,
            ..Body::default()
        };
        let mut state = EntityState::new(key, body, None);
        state.phase = key.phase_offset();
        let motion = (
            MotionState(state),
            MotionKind(motion_row()),
            Appearance {
                kind: &EntityTypeData::ITEM,
                look: SpawnLook::Item(wire),
            },
        );
        let mut entity = commands.entity(stack);
        entity.remove::<(Launching, FixedKey)>();
        match newcomer.sequence {
            Some(sequence) => entity.insert((motion, SpawnOrder(sequence))),
            None => entity.insert(motion),
        };
        entity.insert_if_new(ItemEntity::default());
    }
}
