use std::sync::LazyLock;

use mcrs_minecraft_item_component::Builtin;
use mcrs_minecraft_item_component::Count;
use mcrs_minecraft_item_component::Damage;
use mcrs_minecraft_item_component::ItemComponent;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_component::MaxDamage;
use mcrs_minecraft_item_component::MaxStackSize;
use mcrs_minecraft_item_component::Neutral;
use mcrs_minecraft_item_component::Rarity;
use mcrs_minecraft_item_component::RepairCost;
use mcrs_minecraft_item_stack::ItemStack;
use mcrs_minecraft_item_stack::Prototypes;
use mcrs_minecraft_item_stack::StackView;
use mcrs_minecraft_item_stack::StackWithTable;
use mcrs_minecraft_item_table::ItemTable;

const STONE: Kind = Kind(0);
const SWORD: Kind = Kind(1);
const STICK: Kind = Kind(2);

static TABLE: LazyLock<ItemTable> = LazyLock::new(|| {
    ItemTable::leak([
        vec![
            Builtin::MaxStackSize(MaxStackSize(64)),
            Builtin::Rarity(Rarity::Common),
        ],
        vec![
            Builtin::MaxStackSize(MaxStackSize(1)),
            Builtin::MaxDamage(MaxDamage(250)),
            Builtin::Damage(Damage(0)),
        ],
        vec![Builtin::Rarity(Rarity::Rare)],
    ])
});

fn stack(kind: Kind) -> ItemStack {
    ItemStack::new(kind, Count::new(1).expect("one is a count"))
}

fn get<T: ItemComponent + Clone>(stack: &ItemStack) -> Option<T> {
    StackWithTable::new(stack, &*TABLE).get::<T>().cloned()
}

#[test]
fn the_effective_value_is_the_patch_entry_or_else_the_prototype() {
    let cases: [(&str, ItemStack, Option<Damage>); 5] = [
        ("no patch", stack(SWORD), Some(Damage(0))),
        (
            "an override",
            stack(SWORD).set(Damage(12), &*TABLE),
            Some(Damage(12)),
        ),
        ("a removal", stack(SWORD).unset::<Damage>(&*TABLE), None),
        ("a type the prototype lacks", stack(STICK), None),
        (
            "a value the prototype lacks",
            stack(STICK).set(Damage(3), &*TABLE),
            Some(Damage(3)),
        ),
    ];
    for (name, stack, expected) in cases {
        assert_eq!(get::<Damage>(&stack), expected, "{name}");
    }
    assert_eq!(
        get::<RepairCost>(&stack(STICK)),
        None,
        "a neutral type the prototype lacks"
    );
}

#[test]
fn an_entry_of_another_type_leaves_the_prototype_value() {
    let stack = stack(STONE)
        .set(Damage(4), &*TABLE)
        .unset::<Rarity>(&*TABLE);
    assert_eq!(get::<MaxStackSize>(&stack), Some(MaxStackSize(64)));
}

#[test]
fn a_kind_out_of_range_has_no_prototype_and_no_effective_value() {
    let kind = Kind(3);
    assert!(TABLE.prototype(kind).is_none(), "the table has three kinds");
    assert_eq!(get::<MaxStackSize>(&stack(kind)), None);
}

#[test]
fn a_prototype_value_is_neutral_only_when_it_equals_the_neutral_value() {
    let cases: [(Kind, bool); 3] = [(STONE, true), (SWORD, false), (STICK, false)];
    for (kind, expected) in cases {
        let prototype = TABLE.prototype(kind).expect("the kind is in the table");
        assert_eq!(
            prototype.get::<Rarity>() == Some(Rarity::NEUTRAL),
            expected,
            "{kind:?}"
        );
    }
}
