use mcrs_minecraft_inventory_file::PlayerItems;
use mcrs_minecraft_item_stack::ItemStack;

pub(crate) fn same_items(left: &PlayerItems, right: &PlayerItems) -> bool {
    let same_slots = |left: &[Option<ItemStack>], right: &[Option<ItemStack>]| {
        (left.iter().zip(right))
            .all(|(left, right)| ItemStack::exact_option(left.as_ref(), right.as_ref()))
    };
    left.selected == right.selected
        && ItemStack::exact_option(left.cursor.as_ref(), right.cursor.as_ref())
        && same_slots(&left.slots, &right.slots)
        && same_slots(&left.craft_grid, &right.craft_grid)
}
