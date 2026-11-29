use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::LazyLock;

use mcrs_minecraft_fixtures::vanilla_dir;
use mcrs_minecraft_item_component::AttributeModifiers;
use mcrs_minecraft_item_component::BannerPatterns;
use mcrs_minecraft_item_component::Bees;
use mcrs_minecraft_item_component::BlockState;
use mcrs_minecraft_item_component::BlockStateProperty;
use mcrs_minecraft_item_component::BundleContents;
use mcrs_minecraft_item_component::ChargedProjectiles;
use mcrs_minecraft_item_component::Container;
use mcrs_minecraft_item_component::Damage;
use mcrs_minecraft_item_component::EnchantmentGlintOverride;
use mcrs_minecraft_item_component::Enchantments;
use mcrs_minecraft_item_component::Equippable;
use mcrs_minecraft_item_component::Fireworks;
use mcrs_minecraft_item_component::Food;
use mcrs_minecraft_item_component::Instrument;
use mcrs_minecraft_item_component::InstrumentId;
use mcrs_minecraft_item_component::ItemModel;
use mcrs_minecraft_item_component::ItemName;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_component::Lore;
use mcrs_minecraft_item_component::MapDecorations;
use mcrs_minecraft_item_component::MaxDamage;
use mcrs_minecraft_item_component::MaxStackSize;
use mcrs_minecraft_item_component::Neutral;
use mcrs_minecraft_item_component::OminousBottleAmplifier;
use mcrs_minecraft_item_component::PaintingVariant;
use mcrs_minecraft_item_component::PotionContents;
use mcrs_minecraft_item_component::Rarity;
use mcrs_minecraft_item_component::RegistryValue;
use mcrs_minecraft_item_component::RepairCost;
use mcrs_minecraft_item_component::StoredEnchantments;
use mcrs_minecraft_item_component::SuspiciousStewEffects;
use mcrs_minecraft_item_component::Tool;
use mcrs_minecraft_item_component::TooltipDisplay;
use mcrs_minecraft_item_component::Unbreakable;
use mcrs_minecraft_item_stack::NameLookup;
use mcrs_minecraft_item_stack::NameTable;
use mcrs_minecraft_item_stack::Prototype;
use mcrs_minecraft_item_stack::Prototypes;
use mcrs_minecraft_item_table::BakedItems;
use mcrs_minecraft_item_table::DefinitionFile;
use mcrs_minecraft_item_table::bake;
use mcrs_minecraft_resource::ResourceLocation;
use serde::Deserialize;

const ITEMS: u16 = 1686;
const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/mcrs");

#[derive(Deserialize)]
struct Registry {
    entries: HashMap<String, Entry>,
}

#[derive(Deserialize)]
struct Entry {
    protocol_id: u16,
}

struct Registries {
    tables: HashMap<NameTable, HashMap<String, u16>>,
}

impl Registries {
    fn load() -> Self {
        let report = fs::read(Path::new(ASSETS).join("reports/registries.json"))
            .expect("the registry report is in the assets");
        let mut report: HashMap<String, Registry> =
            serde_json::from_slice(&report).expect("the registry report is JSON");
        let mut static_table = |registry: &str| -> HashMap<String, u16> {
            report
                .remove(registry)
                .expect("the report has the registry")
                .entries
                .into_iter()
                .map(|(name, entry)| (name, entry.protocol_id))
                .collect()
        };
        let tables = HashMap::from([
            (NameTable::Attribute, static_table("minecraft:attribute")),
            (NameTable::Block, static_table("minecraft:block")),
            (
                NameTable::ComponentType,
                static_table("minecraft:data_component_type"),
            ),
            (
                NameTable::Enchantment,
                pack_table(&vanilla_dir().join("enchantment")),
            ),
            (
                NameTable::BlockTag,
                pack_table(&vanilla_dir().join("tags/block")),
            ),
            (NameTable::SoundEvent, static_table("minecraft:sound_event")),
            (NameTable::EntityType, static_table("minecraft:entity_type")),
            (NameTable::MobEffect, static_table("minecraft:mob_effect")),
            (NameTable::Potion, static_table("minecraft:potion")),
            (
                NameTable::Instrument,
                pack_table(&vanilla_dir().join("instrument")),
            ),
            (
                NameTable::TrimMaterial,
                pack_table(&vanilla_dir().join("trim_material")),
            ),
            (
                NameTable::TrimPattern,
                pack_table(&vanilla_dir().join("trim_pattern")),
            ),
            (
                NameTable::EntityTypeTag,
                pack_table(&vanilla_dir().join("tags/entity_type")),
            ),
        ]);
        Self { tables }
    }
}

fn pack_table(root: &Path) -> HashMap<String, u16> {
    let mut names: Vec<String> = Vec::new();
    let mut pending: Vec<PathBuf> = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).expect("the data pack directory exists") {
            let path = entry.expect("the directory entry is readable").path();
            if path.is_dir() {
                pending.push(path);
            } else if let Ok(relative) = path.with_extension("").strip_prefix(root) {
                names.push(format!("minecraft:{}", relative.to_string_lossy()));
            }
        }
    }
    names.sort();
    (0..).zip(names).map(|(id, name)| (name, id)).collect()
}

impl NameLookup for Registries {
    fn id(&self, table: NameTable, name: ResourceLocation<'_>) -> Option<u16> {
        self.tables.get(&table)?.get(&name.to_string()).copied()
    }

    fn name(&self, _: NameTable, _: u16) -> Option<ResourceLocation<'_>> {
        None
    }
}

struct Corpus {
    baked: BakedItems,
    identifiers: Vec<String>,
}

static CORPUS: LazyLock<Corpus> = LazyLock::new(|| {
    let mut files: Vec<(String, Vec<u8>)> = fs::read_dir(Path::new(ASSETS).join("item_definition"))
        .expect("the item definitions are in the assets")
        .map(|entry| {
            let path = entry.expect("the directory entry is readable").path();
            let bytes = fs::read(&path).expect("the definition is readable");
            (path.display().to_string(), bytes)
        })
        .collect();
    files.sort();
    let baked = bake(
        files
            .iter()
            .map(|(name, bytes)| DefinitionFile { name, bytes }),
        &Registries::load(),
    )
    .expect("the item definitions bake");
    let identifiers = (0..ITEMS)
        .map(|id| {
            baked
                .table
                .name(NameTable::Item, id)
                .expect("each item id has a name")
                .to_string()
        })
        .collect();
    Corpus { baked, identifiers }
});

fn prototypes() -> impl Iterator<Item = &'static Prototype> {
    (0..ITEMS).map(|id| {
        CORPUS
            .baked
            .table
            .prototypes()
            .prototype(Kind(id))
            .expect("each item id below the item count has a prototype")
    })
}

fn count(predicate: impl Fn(&Prototype) -> bool) -> usize {
    prototypes()
        .filter(|prototype| predicate(prototype))
        .count()
}

#[test]
fn the_item_ids_of_the_definitions_are_dense_and_name_each_item() {
    let table = CORPUS.baked.table;
    assert!(
        table.prototype(Kind(ITEMS)).is_none(),
        "STK-SHP-001 counts 1686 items"
    );
    for (id, identifier) in (0..ITEMS).zip(&CORPUS.identifiers) {
        let name = ResourceLocation::read(identifier).expect("an item name is an identifier");
        assert_eq!(table.id(NameTable::Item, name), Some(id), "{identifier}");
    }
    let unknown = ResourceLocation::read("minecraft:no_such_item").expect("an identifier");
    assert_eq!(table.id(NameTable::Item, unknown), None);
    assert_eq!(table.id(NameTable::Block, unknown), None);
}

#[test]
fn the_prototypes_have_the_counts_of_the_specification() {
    let stack_size = |size: i32| count(|prototype| prototype.get() == Some(&MaxStackSize(size)));
    let rarity = |rarity: Rarity| count(|prototype| prototype.get() == Some(&rarity));
    let has_max_damage = |prototype: &Prototype| prototype.get::<MaxDamage>().is_some();
    let modifiers = |prototype: &Prototype| {
        prototype
            .get::<AttributeModifiers>()
            .map_or(0, |modifiers| modifiers.modifiers.len())
    };
    let cases: [(&str, usize, usize); 20] = [
        (
            "STK-SHP-006 max stack size",
            count(|prototype| prototype.get::<MaxStackSize>().is_some()),
            1686,
        ),
        ("STK-SHP-006 size 64", stack_size(64), 1368),
        ("STK-SHP-006 size 1", stack_size(1), 249),
        ("STK-SHP-006 size 16", stack_size(16), 69),
        ("STK-SHP-007 max damage", count(has_max_damage), 84),
        (
            "STK-SHP-008 damage",
            count(|prototype| prototype.get::<Damage>().is_some()),
            84,
        ),
        (
            "STK-PRO-006 damage 0 and size 1 with max damage",
            count(|prototype| {
                has_max_damage(prototype)
                    && prototype.get() == Some(&Damage(0))
                    && prototype.get() == Some(&MaxStackSize(1))
            }),
            84,
        ),
        (
            "STK-SHP-009 unbreakable",
            count(|prototype| prototype.get::<Unbreakable>().is_some()),
            0,
        ),
        (
            "STK-SHP-011 item name",
            count(|prototype| prototype.get::<ItemName>().is_some()),
            1686,
        ),
        ("STK-SHP-014 common", rarity(Rarity::Common), 1570),
        ("STK-SHP-014 uncommon", rarity(Rarity::Uncommon), 79),
        ("STK-SHP-014 rare", rarity(Rarity::Rare), 18),
        ("STK-SHP-014 epic", rarity(Rarity::Epic), 19),
        (
            "STK-SHP-016 no modifier",
            count(|prototype| modifiers(prototype) == 0),
            1593,
        ),
        (
            "STK-SHP-016 1 to 3 modifiers",
            count(|prototype| (1..=3).contains(&modifiers(prototype))),
            93,
        ),
        (
            "STK-SHP-019 food",
            count(|prototype| prototype.get::<Food>().is_some()),
            44,
        ),
        (
            "STK-SHP-019 can always eat",
            count(|prototype| {
                prototype
                    .get::<Food>()
                    .is_some_and(|food| food.can_always_eat)
            }),
            5,
        ),
        (
            "STK-SHP-020 tool",
            count(|prototype| prototype.get::<Tool>().is_some()),
            38,
        ),
        (
            "STK-PRO-002 the maps have no added decoration",
            count(|prototype| {
                prototype
                    .get::<MapDecorations>()
                    .is_some_and(|decorations| decorations.decorations().is_empty())
            }),
            17,
        ),
        (
            "STK-SHP-028 equippable",
            count(|prototype| prototype.get::<Equippable>().is_some()),
            84,
        ),
    ];
    for (rule, actual, expected) in cases {
        assert_eq!(actual, expected, "{rule}");
    }
}

#[test]
fn the_prototypes_have_the_flat_values_of_the_specification() {
    let cases: [(&str, usize, usize); 12] = [
        (
            "STK-SHP-037 enchantment glint override",
            count(|prototype| prototype.get() == Some(&EnchantmentGlintOverride(true))),
            7,
        ),
        (
            "STK-SHP-041 potion contents",
            count(|prototype| prototype.get() == Some(&PotionContents::default())),
            4,
        ),
        (
            "STK-SHP-044 suspicious stew effects",
            count(|prototype| prototype.get() == Some(&SuspiciousStewEffects(Vec::new()))),
            1,
        ),
        (
            "STK-SHP-045 ominous bottle amplifier",
            count(|prototype| prototype.get() == Some(&OminousBottleAmplifier(0))),
            1,
        ),
        (
            "STK-SHP-052 charged projectiles",
            count(|prototype| prototype.get() == Some(&ChargedProjectiles(Vec::new()))),
            1,
        ),
        (
            "STK-SHP-051 bundle contents",
            count(|prototype| prototype.get() == Some(&BundleContents(Vec::new()))),
            17,
        ),
        (
            "STK-SHP-058 fireworks",
            count(|prototype| {
                prototype.get::<Fireworks>().is_some_and(|fireworks| {
                    fireworks.flight_duration == 1 && fireworks.explosions.is_empty()
                })
            }),
            1,
        ),
        (
            "STK-SHP-059 banner patterns",
            count(|prototype| prototype.get() == Some(&BannerPatterns(Vec::new()))),
            17,
        ),
        (
            "STK-SHP-053 container",
            count(|prototype| {
                prototype
                    .get::<Container>()
                    .is_some_and(|container| container.slots().is_empty())
            }),
            45,
        ),
        (
            "STK-SHP-056 bees",
            count(|prototype| prototype.get() == Some(&Bees(Vec::new()))),
            2,
        ),
        (
            "STK-SHP-060 stored enchantments",
            count(|prototype| {
                prototype
                    .get::<StoredEnchantments>()
                    .is_some_and(|stored| stored.0.entries().is_empty())
            }),
            1,
        ),
        (
            "STK-SHP-061 painting variant",
            count(|prototype| prototype.get::<PaintingVariant>().is_some()),
            0,
        ),
    ];
    for (rule, actual, expected) in cases {
        assert_eq!(actual, expected, "{rule}");
    }
}

#[test]
fn the_flat_prototypes_name_their_block_state_properties_and_their_instrument() {
    let property = |name: &str, value: &str| BlockStateProperty {
        name: name.to_owned(),
        value: value.to_owned(),
    };
    let states = [
        (property("copper_golem_pose", "standing"), 8),
        (property("honey_level", "0"), 2),
        (property("level", "15"), 1),
        (property("mode", "start"), 1),
    ];
    for (expected, items) in states {
        let actual = count(|prototype| {
            prototype
                .get::<BlockState>()
                .is_some_and(|state| state.properties() == [expected.clone()])
        });
        assert_eq!(
            actual, items,
            "STK-SHP-038 {}={}",
            expected.name, expected.value
        );
    }

    let ponder = Registries::load()
        .id(
            NameTable::Instrument,
            ResourceLocation::new("minecraft", "ponder_goat_horn").expect("a valid name"),
        )
        .expect("the pack has the instrument");
    let horns = count(|prototype| {
        prototype.get::<Instrument>()
            == Some(&Instrument(RegistryValue::Reference(InstrumentId(ponder))))
    });
    assert_eq!(horns, 1, "STK-SHP-046");
}

#[test]
fn each_prototype_has_the_neutral_value_of_each_neutral_type() {
    for (prototype, identifier) in prototypes().zip(&CORPUS.identifiers) {
        assert!(
            prototype.get::<Rarity>().is_some(),
            "STK-SHP-014: {identifier}"
        );
        assert!(
            prototype.get::<AttributeModifiers>().is_some(),
            "STK-SHP-016: {identifier}"
        );
        assert!(
            prototype.get::<RepairCost>() == Some(RepairCost::NEUTRAL),
            "STK-SHP-018: {identifier}"
        );
        assert!(
            prototype.get::<Lore>() == Some(Lore::NEUTRAL),
            "STK-SHP-013: {identifier}"
        );
        assert!(
            prototype.get::<Enchantments>() == Some(Enchantments::NEUTRAL),
            "STK-SHP-015: {identifier}"
        );
        assert!(
            prototype.get::<TooltipDisplay>() == Some(TooltipDisplay::NEUTRAL),
            "STK-SHP-017: {identifier}"
        );
        let model = prototype
            .get::<ItemModel>()
            .map(|model| model.get().to_string());
        assert_eq!(model.as_ref(), Some(identifier), "STK-SHP-012");
    }
}

macro_rules! typed_paths {
    ($($name:ident => $path:literal),* $(,)?) => {
        &[$($path),*]
    };
}

#[test]
fn the_bake_skips_no_type_that_the_item_stack_types() {
    const TYPED: &[&str] = mcrs_minecraft_item_component::for_each_builtin!(typed_paths);
    let typed_but_skipped: Vec<String> = CORPUS
        .baked
        .skipped
        .iter()
        .map(|skipped| skipped.component.to_string())
        .filter(|component| {
            component
                .strip_prefix("minecraft:")
                .is_some_and(|path| TYPED.contains(&path))
        })
        .collect();
    assert_eq!(typed_but_skipped, Vec::<String>::new());
}
