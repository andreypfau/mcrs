use bevy_ecs::entity::Entity;

pub fn entity_bits(entities: &[Entity]) -> usize {
    let bits: Vec<u64> = entities.iter().map(|entity| entity.to_bits()).collect();
    bits.len()
}
