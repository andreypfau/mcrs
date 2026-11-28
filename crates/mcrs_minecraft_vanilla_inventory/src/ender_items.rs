use bevy_ecs::component::Component;
use mcrs_minecraft_item_stack::ItemStack;
use mcrs_minecraft_item_stack::SlotStack;

#[derive(Component, Clone, Debug, Default)]
pub struct EnderItems(pub Vec<SlotStack<ItemStack>>);
