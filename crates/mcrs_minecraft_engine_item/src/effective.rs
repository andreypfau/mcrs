use bevy_ecs::component::Component;
use bevy_ecs::query::QueryData;
use mcrs_minecraft_item_component::ItemComponent;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_component::Neutral;
use mcrs_minecraft_item_stack::Prototypes;
use mcrs_minecraft_item_table::ItemTable;

use crate::ComponentState;
use crate::Removed;

#[derive(QueryData)]
pub struct Effective<T: ItemComponent + Component> {
    stored: Option<&'static T>,
    removed: Option<&'static Removed>,
    kind: &'static Kind,
}

impl<'w, T: ItemComponent + Component> EffectiveItem<'w, '_, T> {
    #[must_use]
    pub fn get(&self) -> Option<&'w T> {
        effective(self.stored, self.removed)
    }

    #[must_use]
    pub fn or_neutral(&self) -> &'w T
    where
        T: Neutral,
    {
        self.get().unwrap_or(T::NEUTRAL)
    }

    #[must_use]
    pub fn state(&self, table: &ItemTable) -> ComponentState<'w, T> {
        ComponentState::of(
            self.get(),
            self.removed,
            table.prototypes().prototype(*self.kind),
        )
    }
}

#[must_use]
pub fn effective<'a, T: ItemComponent + 'static>(
    stored: Option<&'a T>,
    removed: Option<&Removed>,
) -> Option<&'a T> {
    stored.or_else(|| {
        if removed.is_some_and(Removed::contains::<T>) {
            None
        } else {
            T::neutral()
        }
    })
}
