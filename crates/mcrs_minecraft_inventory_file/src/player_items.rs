use mcrs_minecraft_item_stack::ItemStack;

#[derive(Clone, Debug)]
pub struct PlayerItems {
    pub slots: [Option<ItemStack>; 41],
    pub cursor: Option<ItemStack>,
    pub craft_grid: [Option<ItemStack>; 4],
    pub selected: u8,
}

impl Default for PlayerItems {
    fn default() -> Self {
        Self {
            slots: [const { None }; 41],
            cursor: None,
            craft_grid: Default::default(),
            selected: 0,
        }
    }
}

impl PlayerItems {
    #[must_use]
    pub fn exact(&self, other: &Self) -> bool {
        self.selected == other.selected
            && exact_slot(self.cursor.as_ref(), other.cursor.as_ref())
            && exact_slots(&self.slots, &other.slots)
            && exact_slots(&self.craft_grid, &other.craft_grid)
    }
}

fn exact_slots(left: &[Option<ItemStack>], right: &[Option<ItemStack>]) -> bool {
    left.len() == right.len()
        && (left.iter().zip(right)).all(|(left, right)| exact_slot(left.as_ref(), right.as_ref()))
}

fn exact_slot(left: Option<&ItemStack>, right: Option<&ItemStack>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => left.exact(right),
        (None, None) => true,
        _ => false,
    }
}
