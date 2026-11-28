use alloc::vec;

use mcrs_minecraft_item_component::CustomName;
use mcrs_minecraft_item_component::ItemName;
use mcrs_minecraft_item_component::Profile;
use mcrs_minecraft_item_stack::ItemStack;
use mcrs_minecraft_item_stack::NameLookup;
use mcrs_minecraft_item_stack::NameTable;
use mcrs_minecraft_item_stack::StackView;
use mcrs_minecraft_item_stack::StackWithTable;
use mcrs_minecraft_item_table::ItemTable;
use mcrs_minecraft_profile::ProfileIdentity;
use mcrs_minecraft_text::Text;

#[must_use]
pub fn item_name(stack: &ItemStack, items: &ItemTable) -> Option<Text> {
    let view = StackWithTable::new(stack, items);
    if let Some(CustomName(name)) = view.get::<CustomName>() {
        return Some(name.clone());
    }
    head_name(view).or_else(|| view.get::<ItemName>().map(|ItemName(name)| name.clone()))
}

fn head_name(view: StackWithTable<'_, ItemTable>) -> Option<Text> {
    let item = view.table().name(NameTable::Item, view.kind().0)?;
    if item.namespace() != "minecraft" || item.path() != "player_head" {
        return None;
    }
    let player = match &view.get::<Profile>()?.profile {
        ProfileIdentity::Full(profile) => &profile.name,
        ProfileIdentity::Partial { name, .. } => name.as_ref()?,
    };
    Some(Text::translate(
        "block.minecraft.player_head.named",
        vec![Text::text(player.0.clone())],
    ))
}
