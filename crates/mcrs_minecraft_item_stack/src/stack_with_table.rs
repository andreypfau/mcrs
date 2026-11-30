use mcrs_minecraft_item_component::ItemComponent;
use mcrs_minecraft_item_component::ItemTemplate;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_component::PatchEntry;

use crate::ItemStack;
use crate::Prototypes;
use crate::StackView;

#[derive(Debug)]
pub struct StackWithTable<'a, P: ?Sized> {
    template: &'a ItemTemplate,
    table: &'a P,
}

impl<P: ?Sized> Clone for StackWithTable<'_, P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<P: ?Sized> Copy for StackWithTable<'_, P> {}

impl<'a, P: Prototypes + ?Sized> StackWithTable<'a, P> {
    #[must_use]
    pub fn new(stack: &'a ItemStack, table: &'a P) -> Self {
        Self::of_template(stack.as_template(), table)
    }

    #[must_use]
    pub fn of_template(template: &'a ItemTemplate, table: &'a P) -> Self {
        Self { template, table }
    }

    #[must_use]
    pub fn template(&self) -> &'a ItemTemplate {
        self.template
    }

    #[must_use]
    pub fn table(&self) -> &'a P {
        self.table
    }
}

impl<P: Prototypes + ?Sized> StackView for StackWithTable<'_, P> {
    fn kind(&self) -> Kind {
        self.template.kind
    }

    fn count(&self) -> u32 {
        u32::from(self.template.count.get())
    }

    fn get<T: ItemComponent>(&self) -> Option<&T> {
        match self
            .template
            .patch()
            .iter()
            .find(|entry| T::is_entry_of(entry))
        {
            Some(PatchEntry::Value(value)) => T::from_builtin(value),
            Some(
                PatchEntry::Removal(_)
                | PatchEntry::Undecoded(_)
                | PatchEntry::UndecodedRemoval(_)
                | PatchEntry::UndecodedWire(_)
                | PatchEntry::Custom(_),
            ) => None,
            None => self.table.prototype(self.template.kind)?.get(),
        }
    }
}
