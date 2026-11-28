use mcrs_minecraft_item_stack::ItemStack;

#[derive(Clone, Copy, Debug)]
pub enum ItemSubject<'a> {
    Empty,
    Stack(&'a ItemStack),
}
