use crate::item::harness::WireCodec;
use mcrs_minecraft_core::codec::Bounded;
use mcrs_minecraft_engine_registries::RegistryNames;
use mcrs_minecraft_engine_registries::test_item_table;
use mcrs_minecraft_game_registries::registry_load::test_registries;
use mcrs_minecraft_item::data_component_type_keys::DataComponentType;
use mcrs_minecraft_item_component::ComponentType;
use mcrs_minecraft_item_component::ItemTemplate;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_component::PatchEntry;
use mcrs_minecraft_item_stack::HashScratch;
use mcrs_minecraft_item_stack::HashedComponent;
use mcrs_minecraft_item_stack::HashedStack;
use mcrs_minecraft_item_stack::WireError;
use mcrs_minecraft_item_stack::WireStackWithLength;
use mcrs_minecraft_item_stack::hash_stack;
use mcrs_minecraft_item_stack::matches_hashed;
use mcrs_minecraft_item_stack::read_wire;
use mcrs_minecraft_protocol::{Decode, Encode, VarInt};
use mcrs_minecraft_protocol_game::item::{
    ComponentPatch, CreativeSlotLock, CustomName, Damage, ItemComponentValue, Lore, MaxStackSize,
    Template, Text, Unbreakable, hash_ops,
};
use mcrs_minecraft_registries::Named;

use crate::item::harness::{custom_data, hex, json_of, lookup, named, read_json};
use mcrs_minecraft_item_key::item_keys::Item;

const PATCH_WIRE: &str = "07020110000a03000178000186a00800046e616d6500046d637273000b010800046c696e65060800056e616d656403070414130d";
const PATCH_DELIMITED_WIRE: &str = "070201011000170a03000178000186a00800046e616d6500046d637273000b08010800046c696e6506080800056e616d656403010704001400130d";
const HASHED_WIRE: &str = "060be39a13ec04c574b4c8016971cc99039915c56e06d2ee6d5e0044739cf202130d";
const TEMPLATE_WIRE: &str = "9a080306020110000a03000178000186a00800046e616d6500046d637273000b010800046c696e65060800056e616d6564030704130d";
const PARSED_PATCH_WIRE: &str = "02010110000a03000178000186a00800046e616d6500046d6372730003";

fn patch(with_transient: bool) -> ComponentPatch {
    let mut patch = ComponentPatch::EMPTY;
    patch.set(MaxStackSize(Bounded(16)));
    patch.set(custom_data());
    patch.set(Lore::new(vec![Text::text("line")]));
    patch.set(CustomName(Text::text("named")));
    patch.set(Damage(Bounded(7)));
    patch.set(Unbreakable);
    if with_transient {
        patch.set(CreativeSlotLock);
    }
    patch.remove(DataComponentType::RepairCost);
    patch.remove(DataComponentType::Enchantments);
    patch
}

fn wire(value: &impl WireCodec) -> Vec<u8> {
    let mut out = Vec::new();
    value.encode_checked(&lookup(), &mut out).unwrap();
    out
}

#[test]
fn a_patch_matches_the_vanilla_stream_codec() {
    let patch = patch(true);
    let bytes = hex(PATCH_WIRE);
    assert_eq!(wire(&patch), bytes);
    let mut r = &bytes[..];
    assert_eq!(
        ComponentPatch::decode_checked(&lookup(), &mut r).unwrap(),
        patch
    );
    assert!(r.is_empty());
}

fn sword_with_length(patch: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    VarInt(1).encode(&mut bytes).unwrap();
    sword().encode(&mut bytes).unwrap();
    bytes.extend(hex(patch));
    bytes
}

#[test]
fn the_length_prefixed_stack_reads_the_vanilla_stream_codec() {
    let items = test_item_table();
    let names = RegistryNames::new(test_registries(), &items);
    let bytes = sword_with_length(PATCH_DELIMITED_WIRE);
    let mut input = bytes.as_slice();
    let frame = WireStackWithLength::decode(&mut input).unwrap();
    assert!(input.is_empty(), "{} bytes are left", input.len());
    let mut encoded = Vec::new();
    frame.encode(&mut encoded).unwrap();
    assert_eq!(encoded, bytes);

    let read = frame.read(&names).unwrap().unwrap();
    let lock = ComponentType(DataComponentType::CreativeSlotLock as u16);
    let (locks, rest): (Vec<&PatchEntry>, Vec<&PatchEntry>) = read.patch().iter().partition(
        |entry| matches!(entry, PatchEntry::UndecodedWire(value) if value.component() == lock),
    );
    assert_eq!(locks.len(), 1, "{locks:?}");
    let expected = sword_stack(&names, false).unwrap().unwrap();
    assert_eq!(read.kind, expected.kind);
    assert_eq!(read.count, expected.count);
    assert_eq!(rest, expected.patch().iter().collect::<Vec<_>>());

    let written = WireStackWithLength::write(Some(&read), &names).unwrap();
    assert_eq!(written.read(&names), Ok(Some(read)));
    assert_eq!(sorted_entries(written.bytes()), sorted_entries(&bytes));
}

fn sorted_entries(frame: &[u8]) -> (Vec<&[u8]>, Vec<i32>) {
    let mut input = frame;
    let mut next = || VarInt::decode(&mut input).unwrap().0;
    let [_count, _item, values, removals] = [next(), next(), next(), next()];
    let mut entries = Vec::new();
    for _ in 0..values {
        let start = input;
        VarInt::decode(&mut input).unwrap();
        let length = usize::try_from(VarInt::decode(&mut input).unwrap().0).unwrap();
        input = &input[length..];
        entries.push(&start[..start.len() - input.len()]);
    }
    entries.sort();
    let mut removed: Vec<i32> = (0..removals)
        .map(|_| VarInt::decode(&mut input).unwrap().0)
        .collect();
    removed.sort();
    assert!(input.is_empty(), "the frame ends after its removals");
    (entries, removed)
}

#[test]
fn a_parsed_patch_matches_vanilla_in_json_and_on_the_wire() {
    let parsed: ComponentPatch = read_json(
        r#"{"max_stack_size":16,"custom_data":"{x:100000,name:\"mcrs\"}","!minecraft:damage":{}}"#,
    )
    .unwrap();
    assert_eq!(
        json_of(&parsed),
        r#"{"minecraft:max_stack_size":16,"minecraft:custom_data":{"x":100000,"name":"mcrs"},"!minecraft:damage":{}}"#
    );
    assert_eq!(wire(&parsed), hex(PARSED_PATCH_WIRE));
}

fn hash(value: impl Into<ItemComponentValue>) -> i32 {
    let value = value.into();
    hash_ops::hash(&named(&value)).unwrap()
}

#[test]
fn text_free_kinds_hash_like_vanilla() {
    assert_eq!(hash(MaxStackSize(Bounded(16))), 1769065625);
    assert_eq!(hash(custom_data()), 1148427506);
    assert_eq!(hash(Damage(Bounded(7))), -1726626450);
    assert_eq!(hash(Unbreakable), -982207288);
}

#[test]
fn text_kinds_hash_like_vanilla_and_the_hashed_map_matches_its_wire() {
    assert_eq!(hash(Lore::new(vec![Text::text("line")])), -476441620);
    assert_eq!(hash(CustomName(Text::text("named"))), -756126370);
    let items = test_item_table();
    let names = RegistryNames::new(test_registries(), &items);
    let mut scratch = HashScratch::default();
    let stack = sword_stack(&names, false).unwrap().unwrap();
    let hashed = hash_stack(Some(&stack), &names, &mut scratch)
        .unwrap()
        .unwrap();
    let vanilla = HashedStack::decode(&mut &hashed_wire()[..]).unwrap();
    assert_eq!(sorted(&hashed), sorted(&vanilla));
    assert_eq!(
        matches_hashed(Some(&vanilla), Some(&stack), &names, &mut scratch),
        Ok(true)
    );
    assert_eq!(
        sword_stack(&names, true),
        Err(WireError::UnsupportedComponentType(ComponentType(
            DataComponentType::CreativeSlotLock as u16
        )))
    );
    assert_eq!(
        json_of(&Template::new(Item::DiamondSword.id(), 3, patch(false)).unwrap()),
        r#"{"id":"minecraft:diamond_sword","count":3,"components":{"minecraft:max_stack_size":16,"minecraft:custom_data":{"x":100000,"name":"mcrs"},"minecraft:lore":["line"],"minecraft:custom_name":"named","minecraft:damage":7,"minecraft:unbreakable":{},"!minecraft:repair_cost":{},"!minecraft:enchantments":{}}}"#
    );
}

fn sword() -> VarInt {
    VarInt(i32::from(Item::DiamondSword.id().number()))
}

fn sword_stack(
    names: &RegistryNames<'_>,
    with_transient: bool,
) -> Result<Option<ItemTemplate>, WireError> {
    let mut bytes = Vec::new();
    VarInt(1).encode(&mut bytes).unwrap();
    sword().encode(&mut bytes).unwrap();
    bytes.extend(wire(&patch(with_transient)));
    read_wire(&mut bytes.as_slice(), names)
}

fn hashed_wire() -> Vec<u8> {
    let mut bytes = Vec::new();
    sword().encode(&mut bytes).unwrap();
    VarInt(1).encode(&mut bytes).unwrap();
    bytes.extend(hex(HASHED_WIRE));
    bytes
}

fn sorted(stack: &HashedStack) -> (Vec<(ComponentType, i32)>, Vec<ComponentType>) {
    let mut values: Vec<(ComponentType, i32)> = (stack.values.iter())
        .map(|value| (value.component, value.hash))
        .collect();
    values.sort();
    let mut removals = stack.removals.clone();
    removals.sort();
    (values, removals)
}

fn component(kind: DataComponentType, hash: i32) -> HashedComponent {
    HashedComponent {
        component: ComponentType(kind as u16),
        hash,
    }
}

#[test]
fn the_hashed_map_wire_is_the_vanilla_layout() {
    let bytes = hashed_wire();
    let hashed = HashedStack::decode(&mut &bytes[..]).unwrap();
    let expected = HashedStack {
        kind: Kind(Item::DiamondSword.id().number()),
        count: 1,
        values: vec![
            component(DataComponentType::MaxStackSize, 1769065625),
            component(DataComponentType::CustomData, 1148427506),
            component(DataComponentType::Lore, -476441620),
            component(DataComponentType::CustomName, -756126370),
            component(DataComponentType::Damage, -1726626450),
            component(DataComponentType::Unbreakable, -982207288),
        ],
        removals: vec![
            ComponentType(DataComponentType::RepairCost as u16),
            ComponentType(DataComponentType::Enchantments as u16),
        ],
    };
    assert_eq!(hashed.kind, expected.kind);
    assert_eq!(hashed.count, expected.count);
    assert_eq!(sorted(&hashed), sorted(&expected));
    let mut out = Vec::new();
    hashed.encode(&mut out).unwrap();
    assert_eq!(out, bytes);
}

#[test]
fn a_template_matches_the_vanilla_stream_codec_and_json() {
    let lookup = lookup();
    let template = Template::new(Item::DiamondSword.id(), 3, patch(false)).unwrap();
    let mut out = Vec::new();
    template.encode_checked(&lookup, &mut out).unwrap();
    let mut expected = Vec::new();
    VarInt(i32::from(Item::DiamondSword.id().number()))
        .encode(&mut expected)
        .unwrap();
    expected.extend_from_slice(&hex(TEMPLATE_WIRE)[2..]);
    assert_eq!(out, expected);
    assert_eq!(
        Template::decode_checked(&lookup, &mut &out[..]).unwrap(),
        template
    );
}

#[test]
fn a_mob_effect_instance_matches_vanilla_with_show_icon_resolved() {
    use mcrs_minecraft_protocol_game::item::MobEffectInstance;

    for (input, json, snbt, expected_hash) in [
        (
            r#"{"id":"minecraft:speed","amplifier":1,"duration":100}"#,
            r#"{"id":"minecraft:speed","amplifier":1,"duration":100,"show_icon":true}"#,
            "{amplifier:1b,duration:100,id:\"minecraft:speed\",show_icon:1b}",
            1513404545,
        ),
        (
            r#"{"id":"minecraft:speed","duration":100}"#,
            r#"{"id":"minecraft:speed","duration":100,"show_icon":true}"#,
            "{duration:100,id:\"minecraft:speed\",show_icon:1b}",
            112340837,
        ),
    ] {
        let effect: MobEffectInstance<Named> = serde_json::from_str(input).unwrap();
        assert_eq!(serde_json::to_string(&effect).unwrap(), json);
        let explicit: MobEffectInstance<Named> = serde_json::from_str(json).unwrap();
        assert_eq!(effect, explicit);
        let mut nbt = mcrs_minecraft_nbt::to_nbt_compound(&effect).unwrap();
        nbt.child_tags.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(mcrs_minecraft_snbt::write_compound(&nbt), snbt);
        assert_eq!(hash_ops::hash(&effect).unwrap(), expected_hash);
    }
}
