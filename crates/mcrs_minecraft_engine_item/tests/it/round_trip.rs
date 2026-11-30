use bevy_ecs::system::SystemState;
use mcrs_minecraft_engine_item::Stacks;
use mcrs_minecraft_item_component::Damage;
use mcrs_minecraft_item_component::Lore;
use mcrs_minecraft_item_component::Rarity;
use mcrs_minecraft_item_component::RepairCost;
use mcrs_minecraft_item_component::Tool;
use mcrs_minecraft_item_stack::ItemStack;

use crate::fixture::FOOD;
use crate::fixture::LORED;
use crate::fixture::PLAIN;
use crate::fixture::SWORD;
use crate::fixture::Soulbound;
use crate::fixture::TABLE;
use crate::fixture::Unregistered;
use crate::fixture::app;
use crate::fixture::count;
use crate::fixture::lore;
use crate::fixture::spawn;
use crate::fixture::value;

#[test]
fn to_value_gives_back_the_spawned_stack() {
    let stacks = [
        ItemStack::new(PLAIN, count(64)),
        ItemStack::new(SWORD, count(1))
            .set(Damage(2), &*TABLE)
            .set(Rarity::Epic, &*TABLE),
        ItemStack::new(SWORD, count(1))
            .unset::<Rarity>(&*TABLE)
            .unset::<Tool>(&*TABLE),
        ItemStack::new(LORED, count(3)).unset::<Lore>(&*TABLE),
        ItemStack::new(FOOD, count(7))
            .set(lore(&["new"]), &*TABLE)
            .set(RepairCost(4), &*TABLE),
        ItemStack::new(PLAIN, count(1)).set(Soulbound(7), &*TABLE),
        ItemStack::new(PLAIN, count(1)).set(Unregistered(9), &*TABLE),
    ];
    let mut app = app();
    for stack in stacks {
        let world = app.world_mut();
        let entity = spawn(world, stack.clone());
        assert!(value(world, entity).is_some_and(|value| value.exact(&stack)));
    }
}

#[test]
fn equals_value_holds_for_the_value_of_the_stack_and_fails_for_a_changed_entry() {
    let rows = [
        (
            ItemStack::new(SWORD, count(1)).set(Damage(2), &*TABLE),
            ItemStack::new(SWORD, count(1)).set(Damage(1), &*TABLE),
        ),
        (
            ItemStack::new(SWORD, count(1)).set(Damage(0), &*TABLE),
            ItemStack::new(SWORD, count(1)).set(Damage(1), &*TABLE),
        ),
        (
            ItemStack::new(LORED, count(3)).unset::<Lore>(&*TABLE),
            ItemStack::new(LORED, count(3)),
        ),
        (
            ItemStack::new(PLAIN, count(1)).set(Soulbound(7), &*TABLE),
            ItemStack::new(PLAIN, count(1)).set(Soulbound(8), &*TABLE),
        ),
    ];
    let mut app = app();
    for (spawned, changed) in rows {
        let world = app.world_mut();
        let entity = spawn(world, spawned.clone());
        let mut state = SystemState::<Stacks>::new(world);
        let mut stacks = state.get_mut(world).unwrap();
        let value = stacks.to_value(entity).unwrap();
        assert!(stacks.equals_value(entity, &value), "{spawned:?}");
        assert!(!stacks.equals_value(entity, &changed), "{spawned:?}");
    }
}
