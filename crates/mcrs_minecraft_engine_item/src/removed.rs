use bevy_ecs::component::Component;
use mcrs_minecraft_item_component::BuiltinKey;
use mcrs_minecraft_item_component::ItemComponent;

use crate::row_mask::RowMask;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Removed {
    rows: RowMask,
}

impl Removed {
    #[must_use]
    pub fn contains<T: ItemComponent>(&self) -> bool {
        T::builtin_key().is_some_and(|key| self.rows.contains(key.index()))
    }

    pub(crate) const EMPTY: Self = Self {
        rows: RowMask::EMPTY,
    };

    pub(crate) fn rows(self) -> RowMask {
        self.rows
    }

    pub(crate) fn with(self, key: BuiltinKey) -> Self {
        Self {
            rows: self.rows.with(key.index()),
        }
    }

    pub(crate) fn without(self, key: BuiltinKey) -> Self {
        Self {
            rows: self.rows.without(key.index()),
        }
    }
}
