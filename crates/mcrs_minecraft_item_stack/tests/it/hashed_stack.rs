use std::collections::BTreeMap;

use mcrs_minecraft_fixtures::fixture;
use mcrs_minecraft_item_component::ComponentType;
use mcrs_minecraft_item_component::CustomName;
use mcrs_minecraft_item_component::Damage;
use mcrs_minecraft_item_component::ItemTemplate;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_component::MapDecorations;
use mcrs_minecraft_item_component::RepairCost;
use mcrs_minecraft_item_component::Unbreakable;
use mcrs_minecraft_item_stack::HashError;
use mcrs_minecraft_item_stack::HashScratch;
use mcrs_minecraft_item_stack::HashedComponent;
use mcrs_minecraft_item_stack::HashedStack;
use mcrs_minecraft_item_stack::NameLookup;
use mcrs_minecraft_item_stack::NameTable;
use mcrs_minecraft_item_stack::WireError;
use mcrs_minecraft_item_stack::WireStackWithLength;
use mcrs_minecraft_item_stack::hash_stack;
use mcrs_minecraft_item_stack::matches_hashed;
use mcrs_minecraft_resource::ResourceLocation;
use mcrs_minecraft_text::Text;
use mcrs_minecraft_wire::Decode;
use mcrs_minecraft_wire::Encode;
use mcrs_minecraft_wire::ErrorKind;
use mcrs_test_alloc::allocations;
use serde::Deserialize;

use crate::common::COMPONENT_TYPES;
use crate::common::GoldenSet;
use crate::common::golden_cases;
use crate::common::stack;
use crate::common::unhex;
use crate::common::var_int;

const AIR: u16 = 0;
const STONE: u16 = 1;
const APPLE: u16 = 1030;
const DIAMOND_SWORD: u16 = 1073;
const DAMAGE_TYPE: ComponentType = ComponentType(3);
const UNBREAKABLE_TYPE: ComponentType = ComponentType(4);
const CUSTOM_NAME_TYPE: ComponentType = ComponentType(6);
const REPAIR_COST_TYPE: ComponentType = ComponentType(19);

struct Names;

impl Names {
    fn entries(table: NameTable) -> impl Iterator<Item = (u16, &'static str)> {
        let listed: &'static [(u16, &'static str)] = match table {
            NameTable::Item => &[
                (AIR, "air"),
                (STONE, "stone"),
                (APPLE, "apple"),
                (DIAMOND_SWORD, "diamond_sword"),
            ],
            NameTable::Enchantment => &[(33, "sharpness"), (40, "unbreaking")],
            NameTable::Attribute => &[(1, "armor"), (3, "attack_damage"), (30, "scale")],
            NameTable::Block => &[(1, "stone"), (9, "dirt")],
            NameTable::SoundEvent => &[
                (50, "item.armor.equip_generic"),
                (52, "item.armor.equip_iron"),
                (653, "entity.item.break"),
                (999, "item.shears.snip"),
            ],
            NameTable::EntityType => &[(103, "pig"), (156, "zombie")],
            NameTable::Instrument => &[(4, "ponder_goat_horn")],
            NameTable::Potion => &[(13, "swiftness")],
            NameTable::PaintingVariant => &[(0, "alban"), (1, "aztec"), (24, "kebab")],
            _ => &[],
        };
        let indexed: &'static [&'static str] = match table {
            NameTable::BlockTag => &["mineable/pickaxe"],
            NameTable::ComponentType => &COMPONENT_TYPES,
            NameTable::MapDecorationType => &["player", "red_x", "target_x", "banner_red"],
            NameTable::EntityTypeTag => &["skeletons"],
            NameTable::MobEffect => &["speed", "slowness", "haste"],
            NameTable::Potion => &["water"],
            NameTable::TrimMaterial => &["amethyst"],
            NameTable::TrimPattern => &["bolt", "coast"],
            _ => &[],
        };
        (listed.iter().copied()).chain((0..).zip(indexed.iter().copied()))
    }
}

impl NameLookup for Names {
    fn id(&self, table: NameTable, name: ResourceLocation<'_>) -> Option<u16> {
        if name.namespace() != "minecraft" {
            return None;
        }
        Self::entries(table)
            .find(|(_, path)| *path == name.path())
            .map(|(id, _)| id)
    }

    fn name(&self, table: NameTable, id: u16) -> Option<ResourceLocation<'_>> {
        let (_, path) = Self::entries(table).find(|(entry, _)| *entry == id)?;
        ResourceLocation::new("minecraft", path).ok()
    }
}

fn hashed(stack: Option<&ItemTemplate>) -> Option<HashedStack> {
    hash_stack(stack, &Names, &mut HashScratch::default()).expect("the test stack has a hash")
}

struct Recorded {
    case: String,
    kind: String,
    wire: String,
    hash: i32,
}

#[derive(Deserialize)]
struct PlainGolden {
    values: Vec<PlainValue>,
}

#[derive(Deserialize)]
struct PlainValue {
    kind: String,
    input: Option<String>,
    wire: Option<String>,
    hash: Option<i32>,
}

const PLAIN_KINDS: [&str; 24] = [
    "max_stack_size",
    "max_damage",
    "damage",
    "unbreakable",
    "rarity",
    "repair_cost",
    "attack_animation",
    "interact_animation",
    "map_id",
    "map_decorations",
    "profile",
    "dyed_color",
    "custom_model_data",
    "enchantment_glint_override",
    "block_state",
    "lodestone_tracker",
    "trim",
    "potion_contents",
    "custom_data",
    "suspicious_stew_effects",
    "ominous_bottle_amplifier",
    "instrument",
    "stored_enchantments",
    "painting/variant",
];

const LOW_BITS_ON_THE_WIRE: &str = r#"{"target":{"dimension":"mcrs:custom","pos":[0,4096,-1]}}"#;

fn plain_cases() -> Vec<Recorded> {
    let golden: PlainGolden =
        serde_json::from_str(&fixture("item_plain").text()).expect("the golden is JSON");
    golden
        .values
        .into_iter()
        .filter(|value| PLAIN_KINDS.contains(&value.kind.as_str()))
        .filter(|value| value.input.as_deref() != Some(LOW_BITS_ON_THE_WIRE))
        .filter_map(|value| {
            Some(Recorded {
                case: value.input?,
                kind: value.kind,
                wire: value.wire?,
                hash: value.hash?,
            })
        })
        .collect()
}

fn record_cases() -> Vec<Recorded> {
    golden_cases(GoldenSet::All)
        .into_iter()
        .map(|golden| Recorded {
            case: golden.case.to_owned(),
            kind: golden.kind.to_owned(),
            wire: golden.wire,
            hash: golden.hash,
        })
        .collect()
}

fn registry_ref_cases() -> Vec<Recorded> {
    const KINDS: [&str; 6] = [
        "enchantments",
        "attribute_modifiers",
        "tool",
        "equippable",
        "potion_contents",
        "suspicious_stew_effects",
    ];
    let golden = fixture("item_registry_refs").text();
    let mut cases = Vec::new();
    let mut sample: Option<(String, String)> = None;
    let mut wire: Option<String> = None;
    for line in golden.lines() {
        if let Some(rest) = line.strip_prefix("sample minecraft:") {
            let (kind, input) = rest.split_once(' ').expect("a sample has an input");
            sample = KINDS
                .contains(&kind)
                .then(|| (kind.to_owned(), input.to_owned()));
            wire = None;
        } else if let Some(hex) = line.strip_prefix("  wire ") {
            wire = Some(hex.to_owned());
        } else if let Some(hash) = line.strip_prefix("  hash ")
            && let Some((kind, input)) = &sample
        {
            cases.push(Recorded {
                case: input.clone(),
                kind: kind.clone(),
                wire: wire.take().expect("the sample has its wire form"),
                hash: hash.parse().expect("the hash is a number"),
            });
        }
    }
    cases
}

fn component_type(kind: &str) -> ComponentType {
    let id = COMPONENT_TYPES
        .iter()
        .position(|name| *name == kind)
        .expect("the kind has a type id");
    ComponentType(u16::try_from(id).expect("the type id fits"))
}

fn stack_with(component: ComponentType, wire: &str) -> ItemTemplate {
    let value = unhex(wire);
    let type_id = u8::try_from(component.0).expect("the type ids of the test are small");
    let mut frame = vec![0x01, 0x01, 0x01, 0x00, type_id];
    frame.extend(var_int(value.len()));
    frame.extend(value);
    WireStackWithLength::decode(&mut frame.as_slice())
        .expect("the game wrote a valid component")
        .read(&Names)
        .expect("the game wrote a valid component")
        .expect("the stack is not empty")
}

struct SeenProfile {
    stack: ItemTemplate,
    wire: String,
}

#[test]
fn a_component_has_the_hash_that_the_game_recorded() {
    let mut scratch = HashScratch::default();
    let mut compared: Vec<String> = Vec::new();
    let mut profiles: Vec<SeenProfile> = Vec::new();
    let cases = plain_cases()
        .into_iter()
        .chain(record_cases())
        .chain(registry_ref_cases());
    for case in cases {
        let component = component_type(&case.kind);
        let stack = stack_with(component, &case.wire);
        let label = format!("{} {}", case.kind, case.case);
        if case.kind == "profile" {
            let cached_by_the_game = profiles
                .iter()
                .any(|seen| seen.stack == stack && seen.wire != case.wire);
            profiles.push(SeenProfile {
                stack: stack.clone(),
                wire: case.wire.clone(),
            });
            if cached_by_the_game {
                continue;
            }
        }
        let hashed = hash_stack(Some(&stack), &Names, &mut scratch)
            .expect("a decoded component has a hash")
            .expect("the stack is not empty");
        assert_eq!(
            hashed.values,
            [HashedComponent {
                component,
                hash: case.hash,
            }],
            "{label}"
        );
        compared.push(case.kind);
    }
    for kind in [
        "max_stack_size",
        "max_damage",
        "damage",
        "unbreakable",
        "item_model",
        "rarity",
        "enchantments",
        "attribute_modifiers",
        "tooltip_display",
        "repair_cost",
        "food",
        "tool",
        "piercing_weapon",
        "attack_animation",
        "interact_animation",
        "map_id",
        "map_decorations",
        "profile",
        "equippable",
        "dyed_color",
        "custom_model_data",
        "enchantment_glint_override",
        "lodestone_tracker",
        "trim",
        "potion_contents",
        "custom_data",
        "suspicious_stew_effects",
        "ominous_bottle_amplifier",
        "instrument",
    ] {
        assert!(
            compared.iter().any(|compared| compared == kind),
            "the goldens lost each case of {kind}"
        );
    }
    assert!(compared.len() >= 50, "the goldens lost cases: {compared:?}");
}

#[test]
fn the_map_decorations_of_a_map_prototype_hash_as_the_empty_map() {
    let recorded: BTreeMap<String, i32> = serde_json::from_str(&fixture("hash_ops").text())
        .expect("the fixture is a map of case names to hashes");
    let stack = stack(STONE, 1).set(MapDecorations::new([]).expect("no key repeats"));
    let hashed = hashed(Some(&stack)).expect("the stack is not empty");
    assert_eq!(
        hashed.values,
        [HashedComponent {
            component: component_type("map_decorations"),
            hash: recorded["empty_map"],
        }]
    );
}

#[test]
fn the_click_that_the_game_wrote_holds_the_hashes_of_the_stack() {
    let golden = fixture("inventory_packets").text();
    let bytes = unhex(
        golden
            .lines()
            .find_map(|line| line.strip_prefix("container_click "))
            .expect("the golden has the packet"),
    );
    let mut input: &[u8] = &bytes;
    let skip = |input: &mut &[u8], count: usize| {
        *input = input.get(count..).expect("the packet has the field");
    };
    skip(&mut input, 7);
    let mut stacks: Vec<(&[u8], Option<HashedStack>)> = Vec::new();
    for slot_field in [2, 2, 0] {
        skip(&mut input, slot_field);
        let before = input;
        let stack =
            Option::<HashedStack>::decode(&mut input).expect("the game wrote a valid hashed stack");
        stacks.push((&before[..before.len() - input.len()], stack));
    }
    assert!(input.is_empty(), "{} bytes are left", input.len());
    for (recorded, stack) in &stacks {
        let mut written = Vec::new();
        stack.encode(&mut written).expect("a read stack writes");
        assert_eq!(written, *recorded);
    }

    let [(_, empty), (_, sword), (_, cursor)] = stacks.as_slice() else {
        panic!("the packet has three hashed stacks");
    };
    let mut scratch = HashScratch::default();
    assert_eq!(
        matches_hashed(empty.as_ref(), None, &Names, &mut scratch),
        Ok(true)
    );
    assert_eq!(
        matches_hashed(
            cursor.as_ref(),
            Some(&stack(APPLE, 1)),
            &Names,
            &mut scratch
        ),
        Ok(true)
    );

    let sword = sword.as_ref().expect("the slot holds the sword");
    let without_name = stack(DIAMOND_SWORD, 1).set(Damage(7)).set(Unbreakable);
    let computed = hashed(Some(&without_name)).expect("the stack is not empty");
    for value in &computed.values {
        assert!(
            sword.values.contains(value),
            "{value:?} is not in the click"
        );
    }
    let types: Vec<ComponentType> = computed
        .values
        .iter()
        .map(|value| value.component)
        .collect();
    assert_eq!(types, [DAMAGE_TYPE, UNBREAKABLE_TYPE]);
    let named = without_name.set(CustomName(Text::text("named")));
    assert_eq!(
        matches_hashed(Some(sword), Some(&named), &Names, &mut scratch),
        Ok(true)
    );
}

#[test]
fn a_hashed_stack_matches_a_stack_by_the_rule_of_the_specification() {
    let held = stack(DIAMOND_SWORD, 1)
        .set(Damage(7))
        .set(Unbreakable)
        .unset::<RepairCost>();
    let claimed = hashed(Some(&held)).expect("the stack is not empty");
    let changed = |change: fn(&mut HashedStack)| {
        let mut claimed = claimed.clone();
        change(&mut claimed);
        Some(claimed)
    };
    let named = held.clone().set(CustomName(Text::text("named")));
    let named_claim = hashed(Some(&named));
    let air_claim = |count: i32| {
        Some(HashedStack {
            kind: Kind(AIR),
            count,
            values: Vec::new(),
            removals: Vec::new(),
        })
    };
    let cases: [(
        &str,
        Option<HashedStack>,
        Option<ItemTemplate>,
        Result<bool, HashError>,
    ); 15] = [
        ("both empty", None, None, Ok(true)),
        ("air claim of count 0", air_claim(0), None, Ok(true)),
        ("air claim of count 1", air_claim(1), None, Ok(false)),
        ("empty and air", None, Some(stack(AIR, 1)), Ok(true)),
        ("empty claim", None, Some(held.clone()), Ok(false)),
        ("empty stack", Some(claimed.clone()), None, Ok(false)),
        ("same", Some(claimed.clone()), Some(held.clone()), Ok(true)),
        (
            "other order",
            changed(|claimed| claimed.values.reverse()),
            Some(held.clone()),
            Ok(true),
        ),
        (
            "other item",
            changed(|claimed| claimed.kind = Kind(STONE)),
            Some(held.clone()),
            Ok(false),
        ),
        (
            "other count",
            changed(|claimed| claimed.count = 2),
            Some(held.clone()),
            Ok(false),
        ),
        (
            "other hash",
            changed(|claimed| claimed.values[0].hash ^= 1),
            Some(held.clone()),
            Ok(false),
        ),
        (
            "no removal",
            changed(|claimed| claimed.removals.clear()),
            Some(held.clone()),
            Ok(false),
        ),
        (
            "extra removal",
            changed(|claimed| claimed.removals.push(CUSTOM_NAME_TYPE)),
            Some(held.clone()),
            Ok(false),
        ),
        (
            "extra value",
            named_claim.clone(),
            Some(held.clone()),
            Ok(false),
        ),
        (
            "text and all else equal",
            named_claim,
            Some(named),
            Ok(true),
        ),
    ];
    let mut scratch = HashScratch::default();
    for (name, claimed, held, expected) in cases {
        assert_eq!(
            matches_hashed(claimed.as_ref(), held.as_ref(), &Names, &mut scratch),
            expected,
            "{name}"
        );
    }
    assert_eq!(claimed.removals, [REPAIR_COST_TYPE]);
    assert_eq!(
        hashed(Some(&stack(AIR, 5))),
        None,
        "an air stack has no hashed stack"
    );
}

#[test]
fn the_reader_refuses_what_the_wire_form_does_not_allow() {
    let too_many = {
        let mut bytes = vec![0x01, 0x01, 0x01, 0x81, 0x02];
        bytes.extend((0..257).flat_map(|_| [0x03, 0, 0, 0, 0]));
        bytes
    };
    let cases: [(&str, Vec<u8>, WireError); 3] = [
        (
            "cut hash",
            vec![0x01, 0x01, 0x01, 0x01, 0x03, 0, 0],
            WireError::UnexpectedEnd,
        ),
        ("257 values", too_many, WireError::TooManyEntries),
        (
            "unknown type",
            vec![0x01, 0x01, 0x01, 0x00, 0x01, 0x7a],
            WireError::UnknownComponentType(122),
        ),
    ];
    for (name, bytes, expected) in cases {
        let read = Option::<HashedStack>::decode(&mut bytes.as_slice()).map_err(wire_error);
        assert_eq!(read, Err(Some(expected)), "{name}");
    }

    let accepted: [(&str, Vec<u8>, HashedStack); 2] = [
        (
            "one value type two times",
            vec![
                0x01, 0x01, 0x01, 0x02, 0x03, 0, 0, 0, 0, 0x03, 0, 0, 0, 1, 0x00,
            ],
            HashedStack {
                kind: Kind(STONE),
                count: 1,
                values: vec![HashedComponent {
                    component: DAMAGE_TYPE,
                    hash: 1,
                }],
                removals: Vec::new(),
            },
        ),
        (
            "one removal type two times",
            vec![0x01, 0x01, 0x01, 0x00, 0x02, 0x13, 0x13],
            HashedStack {
                kind: Kind(STONE),
                count: 1,
                values: Vec::new(),
                removals: vec![REPAIR_COST_TYPE],
            },
        ),
    ];
    for (name, bytes, expected) in accepted {
        let read = Option::<HashedStack>::decode(&mut bytes.as_slice()).map_err(wire_error);
        assert_eq!(read, Ok(Some(expected)), "{name}");
    }

    let mut output = vec![0xAA];
    let repeated = HashedStack {
        kind: Kind(STONE),
        count: 1,
        values: Vec::new(),
        removals: vec![REPAIR_COST_TYPE, REPAIR_COST_TYPE],
    };
    assert_eq!(
        repeated.encode(&mut output).map_err(wire_error),
        Err(Some(WireError::RepeatedComponentType(REPAIR_COST_TYPE)))
    );
    assert_eq!(output, [0xAA], "a failed write leaves the output as it was");
}

#[test]
fn a_match_of_a_name_with_an_entity_hover_allocates_nothing_after_the_warm_up() {
    let name: Text = serde_json::from_str(
        r#"{"text":"named","hover_event":{"action":"show_entity","id":"minecraft:pig","uuid":[1,-2,3,-4]}}"#,
    )
    .expect("the name is a valid text");
    let held = stack(DIAMOND_SWORD, 1).set(CustomName(name));
    let claimed = hashed(Some(&held));
    let mut scratch = HashScratch::default();
    let check =
        |scratch: &mut HashScratch| matches_hashed(claimed.as_ref(), Some(&held), &Names, scratch);
    assert_eq!(check(&mut scratch), Ok(true));

    let before = allocations();
    let matched = check(&mut scratch);
    let allocated = allocations() - before;

    assert_eq!((matched, allocated), (Ok(true), 0));
}

fn wire_error(error: mcrs_minecraft_wire::Error) -> Option<WireError> {
    match error.kind() {
        ErrorKind::UnexpectedEnd => Some(WireError::UnexpectedEnd),
        ErrorKind::Other(error) => error.downcast_ref::<WireError>().copied(),
        _ => None,
    }
}
