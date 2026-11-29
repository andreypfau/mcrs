use mcrs_minecraft_item_component::Count;
use mcrs_minecraft_item_component::ItemComponent;
use mcrs_minecraft_item_component::ItemTemplate;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_component::PatchEntry;

use crate::Prototype;
use crate::Prototypes;

#[derive(Clone, Debug, Hash)]
pub struct ItemStack {
    template: ItemTemplate,
}

impl ItemStack {
    #[must_use]
    pub fn new(kind: Kind, count: Count) -> Self {
        Self {
            template: ItemTemplate::new(kind, count),
        }
    }

    #[must_use]
    pub fn normalize(mut template: ItemTemplate, prototypes: &(impl Prototypes + ?Sized)) -> Self {
        let prototype = prototypes.prototype(template.kind);
        template.retain(|entry| has_effect(entry, prototype));
        Self { template }
    }

    #[must_use]
    pub fn kind(&self) -> Kind {
        self.template.kind
    }

    #[must_use]
    pub fn count(&self) -> Count {
        self.template.count
    }

    pub fn set_count(&mut self, count: Count) {
        self.template.count = count;
    }

    #[must_use]
    pub fn patch(&self) -> &[PatchEntry] {
        self.template.patch()
    }

    #[must_use]
    pub fn as_template(&self) -> &ItemTemplate {
        &self.template
    }

    #[must_use]
    pub fn into_template(self) -> ItemTemplate {
        self.template
    }

    #[must_use]
    pub fn set<T: ItemComponent>(
        mut self,
        value: T,
        prototypes: &(impl Prototypes + ?Sized),
    ) -> Self {
        let prototype = prototypes.prototype(self.kind());
        if prototype.and_then(Prototype::get::<T>) == Some(&value) {
            self.template.retain(|entry| !T::is_entry_of(entry));
        } else {
            self.template = self.template.set(value);
        }
        self
    }

    #[must_use]
    pub fn unset<T: ItemComponent>(mut self, prototypes: &(impl Prototypes + ?Sized)) -> Self {
        let prototype = prototypes.prototype(self.kind());
        if prototype.and_then(Prototype::get::<T>).is_some() {
            self.template = self.template.unset::<T>();
        } else {
            self.template.retain(|entry| !T::is_entry_of(entry));
        }
        self
    }

    #[must_use]
    pub fn same_item(&self, other: &Self) -> bool {
        self.kind() == other.kind()
    }

    #[must_use]
    pub fn same_components(&self, other: &Self) -> bool {
        self.same_item(other) && self.patch() == other.patch()
    }

    #[must_use]
    pub fn exact(&self, other: &Self) -> bool {
        self.same_components(other) && self.count() == other.count()
    }

    #[must_use]
    pub fn exact_option(left: Option<&Self>, right: Option<&Self>) -> bool {
        match (left, right) {
            (Some(left), Some(right)) => left.exact(right),
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        }
    }
}

fn has_effect(entry: &PatchEntry, prototype: Option<&Prototype>) -> bool {
    match entry {
        PatchEntry::Value(value) => {
            prototype.and_then(|prototype| prototype.component(value.key())) != Some(value)
        }
        PatchEntry::Removal(key) => {
            prototype.is_some_and(|prototype| prototype.component(*key).is_some())
        }
        PatchEntry::Custom(_)
        | PatchEntry::Undecoded(_)
        | PatchEntry::UndecodedRemoval(_)
        | PatchEntry::UndecodedWire(_) => true,
    }
}
