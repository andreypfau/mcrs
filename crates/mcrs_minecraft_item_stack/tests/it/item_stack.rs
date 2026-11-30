use std::sync::LazyLock;

use mcrs_minecraft_item_component::Builtin;
use mcrs_minecraft_item_component::Count;
use mcrs_minecraft_item_component::Damage;
use mcrs_minecraft_item_component::ItemTemplate;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_component::Rarity;
use mcrs_minecraft_item_component::RepairCost;
use mcrs_minecraft_item_stack::ItemStack;
use mcrs_minecraft_item_stack::Prototype;
use mcrs_test_alloc::allocations;

static TABLE: LazyLock<[Prototype; 2]> = LazyLock::new(|| {
    [
        Prototype::new(Box::new([
            Builtin::Rarity(Rarity::Rare),
            Builtin::Damage(Damage(0)),
        ])),
        Prototype::new(Box::new([])),
    ]
});

fn count(count: u8) -> Count {
    Count::new(count).expect("the test counts are not zero")
}

fn stack(kind: u16, items: u8) -> ItemStack {
    ItemStack::new(Kind(kind), count(items))
}

#[test]
fn stk_eq_001_a_patch_that_restates_the_prototype_has_the_same_components_as_no_patch() {
    let restated = ItemTemplate::new(Kind(0), count(1)).set(Rarity::Rare);
    let restated = ItemStack::normalize(restated, &TABLE[..]);
    assert!(restated.same_components(&stack(0, 1)));
}

#[test]
fn stacks_compare_by_item_then_components_then_count() {
    let table = &TABLE[..];
    let cases: [(&str, ItemStack, ItemStack, [bool; 3]); 8] = [
        (
            "a set of the prototype value",
            stack(0, 1).set(Rarity::Rare, table),
            stack(0, 1),
            [true, true, true],
        ),
        (
            "a removal of a type that the prototype does not have",
            stack(0, 1).unset::<RepairCost>(table),
            stack(0, 1),
            [true, true, true],
        ),
        (
            "a removal of a prototype component",
            stack(0, 1).unset::<Rarity>(table),
            stack(0, 1),
            [true, false, false],
        ),
        (
            "a set back to the prototype value after a change",
            stack(0, 1).set(Damage(3), table).set(Damage(0), table),
            stack(0, 1),
            [true, true, true],
        ),
        (
            "different values of one type",
            stack(0, 1).set(Damage(1), table),
            stack(0, 1).set(Damage(2), table),
            [true, false, false],
        ),
        (
            "a value against a removal of one type",
            stack(1, 1).set(Damage(0), table),
            stack(1, 1).unset::<Damage>(table),
            [true, false, false],
        ),
        (
            "different counts",
            stack(0, 1),
            stack(0, 64),
            [true, true, false],
        ),
        (
            "different items",
            stack(0, 1),
            stack(1, 1),
            [false, false, false],
        ),
    ];
    for (name, left, right, expected) in cases {
        let compared = [
            left.same_item(&right),
            left.same_components(&right),
            left.exact(&right),
        ];
        assert_eq!(compared, expected, "{name}");
    }
}

#[test]
fn a_copy_of_a_stack_with_an_empty_patch_allocates_nothing() {
    let held = stack(0, 1);
    let before = allocations();
    let copy = held.clone();
    let allocated = allocations() - before;
    assert!(copy.exact(&held), "a copy is the same stack");
    assert_eq!(allocated, 0);
}
