use mcrs_minecraft_item::data_component_type_keys::DataComponentType;
use mcrs_minecraft_item_component::Bees;
use mcrs_minecraft_item_component::Builtin;
use mcrs_minecraft_item_component::BuiltinKey;
use mcrs_minecraft_item_component::BundleContents;
use mcrs_minecraft_item_component::ChargedProjectiles;
use mcrs_minecraft_item_component::Damage;
use mcrs_minecraft_item_component::EnchantmentGlintOverride;
use mcrs_minecraft_item_component::Enchantments;
use mcrs_minecraft_item_component::MaxDamage;
use mcrs_minecraft_item_component::MaxStackSize;
use mcrs_minecraft_item_component::PatchEntry;
use mcrs_minecraft_item_key::item_keys::Item;
use mcrs_minecraft_item_stack::NameLookup;
use mcrs_minecraft_item_stack::NameTable;
use mcrs_minecraft_item_stack::Prototypes;
use mcrs_minecraft_item_stack::StackView;
use mcrs_minecraft_item_stack::StackWithTable;
use mcrs_minecraft_item_table::ItemTable;

use crate::item_model_asset::ChargeType;

type TableView<'a> = StackWithTable<'a, ItemTable>;

pub trait ModelStackExt {
    fn typed_value(&self, kind: DataComponentType) -> Option<&Builtin>;

    fn has(&self, kind: DataComponentType) -> bool;

    fn has_non_default(&self, kind: DataComponentType) -> bool;

    fn max_stack_size(&self) -> f32;

    fn max_damage(&self) -> i32;

    fn damage_value(&self) -> i32;

    fn is_damaged(&self) -> bool;

    fn next_damage_will_break(&self) -> bool;

    fn has_foil(&self) -> bool;

    fn bundle_weight(&self) -> f32;

    fn charge_type(&self) -> ChargeType;
}

impl ModelStackExt for TableView<'_> {
    fn typed_value(&self, kind: DataComponentType) -> Option<&Builtin> {
        match patch_entry(self, kind) {
            Some(PatchEntry::Value(value)) => Some(value),
            Some(
                PatchEntry::Removal(_)
                | PatchEntry::Undecoded(_)
                | PatchEntry::UndecodedRemoval(_)
                | PatchEntry::UndecodedWire(_)
                | PatchEntry::Custom(_),
            ) => None,
            None => prototype_value(self, BuiltinKey::from_location(kind.location())?),
        }
    }

    fn has(&self, kind: DataComponentType) -> bool {
        match patch_entry(self, kind) {
            Some(PatchEntry::Removal(_) | PatchEntry::UndecodedRemoval(_)) => false,
            Some(
                PatchEntry::Value(_)
                | PatchEntry::Undecoded(_)
                | PatchEntry::UndecodedWire(_)
                | PatchEntry::Custom(_),
            ) => true,
            None => BuiltinKey::from_location(kind.location())
                .is_some_and(|key| prototype_value(self, key).is_some()),
        }
    }

    fn has_non_default(&self, kind: DataComponentType) -> bool {
        match patch_entry(self, kind) {
            Some(PatchEntry::Value(value)) => prototype_value(self, value.key()) != Some(value),
            Some(
                PatchEntry::Undecoded(_) | PatchEntry::UndecodedWire(_) | PatchEntry::Custom(_),
            ) => true,
            Some(PatchEntry::Removal(_) | PatchEntry::UndecodedRemoval(_)) | None => false,
        }
    }

    fn max_stack_size(&self) -> f32 {
        self.get::<MaxStackSize>().map_or(1.0, |max| max.0 as f32)
    }

    fn max_damage(&self) -> i32 {
        self.get::<MaxDamage>().map_or(0, |max| max.0)
    }

    fn damage_value(&self) -> i32 {
        let damage = self.get::<Damage>().map_or(0, |damage| damage.0);
        damage.min(self.max_damage()).max(0)
    }

    fn is_damaged(&self) -> bool {
        is_damageable(self) && self.damage_value() > 0
    }

    fn next_damage_will_break(&self) -> bool {
        is_damageable(self) && self.damage_value() >= self.max_damage().saturating_sub(1)
    }

    fn has_foil(&self) -> bool {
        if let Some(EnchantmentGlintOverride(foil)) = self.get::<EnchantmentGlintOverride>() {
            return *foil;
        }
        if is_item(self, Item::Compass) && self.has(DataComponentType::LodestoneTracker) {
            return true;
        }
        self.get::<Enchantments>()
            .is_some_and(|enchantments| !enchantments.entries().is_empty())
    }

    fn bundle_weight(&self) -> f32 {
        let Some(BundleContents(contents)) = self.get::<BundleContents>() else {
            return 0.0;
        };
        contents
            .iter()
            .map(|child| {
                let child = TableView::of_template(child, self.table());
                let weight = if child.has(DataComponentType::BundleContents) {
                    child.bundle_weight() + 1.0 / 16.0
                } else if child.get::<Bees>().is_some_and(|bees| !bees.0.is_empty()) {
                    1.0
                } else {
                    1.0 / child.max_stack_size()
                };
                child.count() as f32 * weight
            })
            .sum()
    }

    fn charge_type(&self) -> ChargeType {
        let projectiles = self
            .get::<ChargedProjectiles>()
            .map_or(&[][..], |projectiles| &projectiles.0[..]);
        if projectiles.is_empty() {
            ChargeType::None
        } else if projectiles.iter().any(|projectile| {
            is_item(
                &TableView::of_template(projectile, self.table()),
                Item::FireworkRocket,
            )
        }) {
            ChargeType::Rocket
        } else {
            ChargeType::Arrow
        }
    }
}

fn is_item(view: &TableView<'_>, item: Item) -> bool {
    view.table().name(NameTable::Item, view.kind().0) == Some(item.location())
}

fn is_damageable(view: &TableView<'_>) -> bool {
    view.has(DataComponentType::MaxDamage)
        && view.has(DataComponentType::Damage)
        && !view.has(DataComponentType::Unbreakable)
}

fn patch_entry<'a>(view: &TableView<'a>, kind: DataComponentType) -> Option<&'a PatchEntry> {
    let builtin = BuiltinKey::from_location(kind.location());
    view.template().patch().iter().find(|entry| {
        let by_name = match entry {
            PatchEntry::Undecoded(value) => value.name.as_location() == kind.location(),
            PatchEntry::UndecodedRemoval(name) => name.as_location() == kind.location(),
            PatchEntry::UndecodedWire(value) => value.component().0 == kind.id().number(),
            PatchEntry::Value(_) | PatchEntry::Removal(_) | PatchEntry::Custom(_) => false,
        };
        by_name || (builtin.is_some() && entry.builtin_key() == builtin)
    })
}

fn prototype_value<'a>(view: &TableView<'a>, key: BuiltinKey) -> Option<&'a Builtin> {
    let prototype = view.table().prototype(view.kind())?;
    prototype
        .components()
        .iter()
        .find(|component| component.key() == key)
}
