use alloc::boxed::Box;

use mcrs_minecraft_item_component::Builtin;
use mcrs_minecraft_item_component::BuiltinKey;
use mcrs_minecraft_item_component::ItemComponent;

#[derive(Clone, Debug, PartialEq)]
pub struct Prototype {
    components: Box<[Builtin]>,
    slots: [Option<u16>; BuiltinKey::COUNT],
}

impl Prototype {
    #[must_use]
    pub fn new(components: Box<[Builtin]>) -> Self {
        let mut slots = [None; BuiltinKey::COUNT];
        for (index, component) in components.iter().enumerate() {
            if let Some(slot) = slots.get_mut(component.key().index())
                && slot.is_none()
            {
                *slot = u16::try_from(index).ok();
            }
        }
        Self { components, slots }
    }

    #[must_use]
    pub fn get<T: ItemComponent>(&self) -> Option<&T> {
        T::from_builtin(self.component(T::builtin_key()?)?)
    }

    pub(crate) fn component(&self, key: BuiltinKey) -> Option<&Builtin> {
        let slot = (*self.slots.get(key.index())?)?;
        self.components.get(usize::from(slot))
    }

    #[doc(hidden)]
    #[must_use]
    pub fn components(&self) -> &[Builtin] {
        &self.components
    }
}
