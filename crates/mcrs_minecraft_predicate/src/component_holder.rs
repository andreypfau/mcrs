use mcrs_minecraft_item_component::AttackAnimation;
use mcrs_minecraft_item_component::AttackRange;
use mcrs_minecraft_item_component::AttributeModifiers;
use mcrs_minecraft_item_component::BannerPatterns;
use mcrs_minecraft_item_component::Bees;
use mcrs_minecraft_item_component::BlockState;
use mcrs_minecraft_item_component::Builtin;
use mcrs_minecraft_item_component::BundleContents;
use mcrs_minecraft_item_component::ChargedProjectiles;
use mcrs_minecraft_item_component::Container;
use mcrs_minecraft_item_component::ContainerLoot;
use mcrs_minecraft_item_component::CustomData;
use mcrs_minecraft_item_component::CustomModelData;
use mcrs_minecraft_item_component::CustomName;
use mcrs_minecraft_item_component::Damage;
use mcrs_minecraft_item_component::DyedColor;
use mcrs_minecraft_item_component::EnchantmentGlintOverride;
use mcrs_minecraft_item_component::Enchantments;
use mcrs_minecraft_item_component::FireworkExplosion;
use mcrs_minecraft_item_component::Fireworks;
use mcrs_minecraft_item_component::Food;
use mcrs_minecraft_item_component::Instrument;
use mcrs_minecraft_item_component::InteractAnimation;
use mcrs_minecraft_item_component::ItemComponent;
use mcrs_minecraft_item_component::ItemModel;
use mcrs_minecraft_item_component::ItemName;
use mcrs_minecraft_item_component::LodestoneTracker;
use mcrs_minecraft_item_component::Lore;
use mcrs_minecraft_item_component::MapDecorations;
use mcrs_minecraft_item_component::MapId;
use mcrs_minecraft_item_component::MaxDamage;
use mcrs_minecraft_item_component::MaxStackSize;
use mcrs_minecraft_item_component::OminousBottleAmplifier;
use mcrs_minecraft_item_component::PaintingVariant;
use mcrs_minecraft_item_component::PiercingWeapon;
use mcrs_minecraft_item_component::PotionContents;
use mcrs_minecraft_item_component::Profile;
use mcrs_minecraft_item_component::Rarity;
use mcrs_minecraft_item_component::RepairCost;
use mcrs_minecraft_item_component::StoredEnchantments;
use mcrs_minecraft_item_component::SuspiciousStewEffects;
use mcrs_minecraft_item_component::Tool;
use mcrs_minecraft_item_component::TooltipDisplay;
use mcrs_minecraft_item_component::Trim;
use mcrs_minecraft_item_component::Unbreakable;
use mcrs_minecraft_item_stack::StackView;
use mcrs_minecraft_item_stack::StackWithTable;
use mcrs_minecraft_item_table::ItemTable;

use mcrs_minecraft_item::data_component_type_keys::DataComponentType;

#[derive(Clone, Copy, Debug)]
pub(crate) enum ComponentHolder<'a> {
    Empty,
    Stack(StackWithTable<'a, ItemTable>),
}

impl ComponentHolder<'_> {
    pub(crate) fn get<T: ItemComponent>(&self) -> Option<&T> {
        match self {
            Self::Empty => None,
            Self::Stack(view) => view.get(),
        }
    }

    pub(crate) fn has(self, kind: DataComponentType) -> bool {
        match kind {
            DataComponentType::MaxStackSize => self.get::<MaxStackSize>().is_some(),
            DataComponentType::MaxDamage => self.get::<MaxDamage>().is_some(),
            DataComponentType::Damage => self.get::<Damage>().is_some(),
            DataComponentType::Unbreakable => self.get::<Unbreakable>().is_some(),
            DataComponentType::CustomName => self.get::<CustomName>().is_some(),
            DataComponentType::ItemName => self.get::<ItemName>().is_some(),
            DataComponentType::ItemModel => self.get::<ItemModel>().is_some(),
            DataComponentType::Lore => self.get::<Lore>().is_some(),
            DataComponentType::Rarity => self.get::<Rarity>().is_some(),
            DataComponentType::Enchantments => self.get::<Enchantments>().is_some(),
            DataComponentType::AttributeModifiers => self.get::<AttributeModifiers>().is_some(),
            DataComponentType::TooltipDisplay => self.get::<TooltipDisplay>().is_some(),
            DataComponentType::RepairCost => self.get::<RepairCost>().is_some(),
            DataComponentType::Food => self.get::<Food>().is_some(),
            DataComponentType::Tool => self.get::<Tool>().is_some(),
            DataComponentType::MapId => self.get::<MapId>().is_some(),
            DataComponentType::MapDecorations => self.get::<MapDecorations>().is_some(),
            DataComponentType::Profile => self.get::<Profile>().is_some(),
            DataComponentType::DyedColor => self.get::<DyedColor>().is_some(),
            DataComponentType::CustomModelData => self.get::<CustomModelData>().is_some(),
            DataComponentType::EnchantmentGlintOverride => {
                self.get::<EnchantmentGlintOverride>().is_some()
            }
            DataComponentType::BlockState => self.get::<BlockState>().is_some(),
            DataComponentType::LodestoneTracker => self.get::<LodestoneTracker>().is_some(),
            DataComponentType::Trim => self.get::<Trim>().is_some(),
            DataComponentType::PotionContents => self.get::<PotionContents>().is_some(),
            DataComponentType::CustomData => self.get::<CustomData>().is_some(),
            DataComponentType::SuspiciousStewEffects => {
                self.get::<SuspiciousStewEffects>().is_some()
            }
            DataComponentType::OminousBottleAmplifier => {
                self.get::<OminousBottleAmplifier>().is_some()
            }
            DataComponentType::Instrument => self.get::<Instrument>().is_some(),
            DataComponentType::BannerPatterns => self.get::<BannerPatterns>().is_some(),
            DataComponentType::Bees => self.get::<Bees>().is_some(),
            DataComponentType::BundleContents => self.get::<BundleContents>().is_some(),
            DataComponentType::ChargedProjectiles => self.get::<ChargedProjectiles>().is_some(),
            DataComponentType::Container => self.get::<Container>().is_some(),
            DataComponentType::ContainerLoot => self.get::<ContainerLoot>().is_some(),
            DataComponentType::FireworkExplosion => self.get::<FireworkExplosion>().is_some(),
            DataComponentType::Fireworks => self.get::<Fireworks>().is_some(),
            DataComponentType::StoredEnchantments => self.get::<StoredEnchantments>().is_some(),
            DataComponentType::PaintingVariant => self.get::<PaintingVariant>().is_some(),
            DataComponentType::AttackRange => self.get::<AttackRange>().is_some(),
            DataComponentType::PiercingWeapon => self.get::<PiercingWeapon>().is_some(),
            DataComponentType::AttackAnimation => self.get::<AttackAnimation>().is_some(),
            DataComponentType::InteractAnimation => self.get::<InteractAnimation>().is_some(),
            _ => false,
        }
    }

    pub(crate) fn has_equal(self, expected: &Builtin) -> bool {
        match expected {
            Builtin::MaxStackSize(value) => self.get() == Some(value),
            Builtin::MaxDamage(value) => self.get() == Some(value),
            Builtin::Damage(value) => self.get() == Some(value),
            Builtin::Unbreakable(value) => self.get() == Some(value),
            Builtin::CustomName(value) => self.get() == Some(value),
            Builtin::ItemName(value) => self.get() == Some(value),
            Builtin::ItemModel(value) => self.get() == Some(value),
            Builtin::Lore(value) => self.get() == Some(value),
            Builtin::Rarity(value) => self.get() == Some(value),
            Builtin::Enchantments(value) => self.get() == Some(value),
            Builtin::AttributeModifiers(value) => self.get() == Some(value),
            Builtin::TooltipDisplay(value) => self.get() == Some(value),
            Builtin::RepairCost(value) => self.get() == Some(value),
            Builtin::Food(value) => self.get() == Some(value),
            Builtin::Tool(value) => self.get() == Some(value),
            Builtin::MapId(value) => self.get() == Some(value),
            Builtin::MapDecorations(value) => self.get() == Some(value),
            Builtin::Profile(value) => self.get() == Some(value),
            Builtin::DyedColor(value) => self.get() == Some(value),
            Builtin::CustomModelData(value) => self.get() == Some(value),
            Builtin::EnchantmentGlintOverride(value) => self.get() == Some(value),
            Builtin::BlockState(value) => self.get() == Some(value),
            Builtin::LodestoneTracker(value) => self.get() == Some(value),
            Builtin::Trim(value) => self.get() == Some(value),
            Builtin::PotionContents(value) => self.get() == Some(value),
            Builtin::CustomData(value) => self.get() == Some(value),
            Builtin::SuspiciousStewEffects(value) => self.get() == Some(value),
            Builtin::OminousBottleAmplifier(value) => self.get() == Some(value),
            Builtin::Instrument(value) => self.get() == Some(value),
            Builtin::BannerPatterns(value) => self.get() == Some(value),
            Builtin::Bees(value) => self.get() == Some(value),
            Builtin::BundleContents(value) => self.get() == Some(value),
            Builtin::ChargedProjectiles(value) => self.get() == Some(value),
            Builtin::Container(value) => self.get() == Some(value),
            Builtin::ContainerLoot(value) => self.get() == Some(value),
            Builtin::FireworkExplosion(value) => self.get() == Some(value),
            Builtin::Fireworks(value) => self.get() == Some(value),
            Builtin::StoredEnchantments(value) => self.get() == Some(value),
            Builtin::PaintingVariant(value) => self.get() == Some(value),
            Builtin::AttackRange(value) => self.get() == Some(value),
            Builtin::PiercingWeapon(value) => self.get() == Some(value),
            Builtin::AttackAnimation(value) => self.get() == Some(value),
            Builtin::InteractAnimation(value) => self.get() == Some(value),
            _ => false,
        }
    }
}
