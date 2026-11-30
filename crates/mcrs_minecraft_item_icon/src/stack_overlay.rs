use mcrs_minecraft_item_stack::StackWithTable;
use mcrs_minecraft_item_table::ItemTable;
use mcrs_minecraft_model::model_stack_ext::ModelStackExt;

use crate::durability::Durability;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StackOverlay {
    pub count: u8,
    pub durability: Option<Durability>,
}

impl StackOverlay {
    #[must_use]
    pub fn of(view: StackWithTable<'_, ItemTable>) -> Self {
        Self {
            count: view.template().count.get(),
            durability: view.is_damaged().then(|| Durability {
                damage: view.damage_value(),
                max_damage: view.max_damage(),
            }),
        }
    }
}
