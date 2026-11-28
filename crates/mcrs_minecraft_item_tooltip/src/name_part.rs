use mcrs_minecraft_item_component::CustomName;
use mcrs_minecraft_item_component::Enchantments;
use mcrs_minecraft_item_component::Rarity;
use mcrs_minecraft_item_stack::ItemStack;
use mcrs_minecraft_item_stack::StackView;
use mcrs_minecraft_item_stack::StackWithTable;
use mcrs_minecraft_item_table::ItemTable;
use mcrs_minecraft_text::Color;
use mcrs_minecraft_text::IntoText;
use mcrs_minecraft_text::Text;

use crate::item_name::item_name;

pub(crate) fn name_part(stack: &ItemStack, items: &ItemTable) -> Text {
    let view = StackWithTable::new(stack, items);
    let part = Text::default()
        .color(rarity_color(view))
        .add_child(item_name(stack, items).unwrap_or_default());
    match view.get::<CustomName>() {
        Some(_) => part.italic(),
        None => part,
    }
}

fn rarity_color(view: StackWithTable<'_, ItemTable>) -> Color {
    let rarity = view.get::<Rarity>().copied().unwrap_or(Rarity::Common);
    let enchanted = view
        .get::<Enchantments>()
        .is_some_and(|enchantments| !enchantments.entries().is_empty());
    match (rarity, enchanted) {
        (Rarity::Common, false) => Color::WHITE,
        (Rarity::Uncommon, false) => Color::YELLOW,
        (Rarity::Rare, false) | (Rarity::Common | Rarity::Uncommon, true) => Color::AQUA,
        (Rarity::Epic, _) | (Rarity::Rare, true) => Color::LIGHT_PURPLE,
    }
}
