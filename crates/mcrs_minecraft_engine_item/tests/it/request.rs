use bevy_ecs::entity::Entity;
use bevy_ecs::message::Messages;
use bevy_ecs::observer::On;
use bevy_ecs::resource::Resource;
use bevy_ecs::system::ResMut;
use bevy_ecs::world::World;
use mcrs_minecraft_engine_item::HolderCommandsExt;
use mcrs_minecraft_engine_item::InSlot;
use mcrs_minecraft_engine_item::Reason;
use mcrs_minecraft_engine_item::Refusal;
use mcrs_minecraft_engine_item::Rejected;
use mcrs_minecraft_engine_item::Request;
use mcrs_minecraft_engine_item::RequestDrop;
use mcrs_minecraft_engine_item::RequestId;
use mcrs_minecraft_engine_item::RequestResult;
use mcrs_minecraft_engine_item::SlotRef;
use mcrs_minecraft_engine_item::Slots;
use mcrs_minecraft_engine_item::StackCommandsExt;
use mcrs_minecraft_item_component::Count;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_component::Rarity;
use mcrs_minecraft_item_stack::ItemStack;

use crate::fixture::LORED;
use crate::fixture::PLAIN;
use crate::fixture::TABLE;
use crate::fixture::app;
use crate::fixture::count;
use crate::fixture::request_id;
use crate::fixture::spawn;
use crate::fixture::value;

fn rare(items: u8) -> ItemStack {
    ItemStack::new(PLAIN, count(items)).set(Rarity::Rare, &*TABLE)
}

pub fn place(world: &mut World, value: ItemStack, holder: Entity, index: u16) -> Entity {
    let stack = spawn(world, value);
    world.commands().entity(stack).put_at(holder, index);
    world.flush();
    stack
}

pub fn request(world: &mut World, holder: Entity, request: Request) -> Vec<RequestResult> {
    world.commands().entity(holder).request(request);
    world.flush();
    world
        .resource_mut::<Messages<RequestResult>>()
        .drain()
        .collect()
}

fn slots(world: &World, holder: Entity) -> Vec<Option<Entity>> {
    world.get::<Slots>(holder).unwrap().iter().collect()
}

fn items(world: &World, stack: Entity) -> Option<u8> {
    world.get::<Count>(stack).map(|count| count.get())
}

#[derive(Debug, PartialEq)]
pub struct Stack {
    entity: Entity,
    items: u8,
    slot: Option<InSlot>,
}

#[derive(Debug, PartialEq)]
pub struct Snapshot {
    stacks: Vec<Stack>,
    slots: Vec<Vec<Option<Entity>>>,
}

pub fn snapshot(world: &mut World) -> Snapshot {
    let mut stacks: Vec<Stack> = world
        .query::<(Entity, &Count, Option<&InSlot>)>()
        .iter(world)
        .map(|(entity, count, slot)| Stack {
            entity,
            items: count.get(),
            slot: slot.copied(),
        })
        .collect();
    stacks.sort_by_key(|stack| stack.entity);
    let mut holders: Vec<(Entity, Vec<Option<Entity>>)> = world
        .query::<(Entity, &Slots)>()
        .iter(world)
        .map(|(holder, slots)| (holder, slots.iter().collect()))
        .collect();
    holders.sort_by_key(|holder| holder.0);
    let slots = holders.into_iter().map(|holder| holder.1).collect();
    Snapshot { stacks, slots }
}

struct Layout {
    player: Entity,
    bare: Entity,
    id: RequestId,
}

impl Layout {
    fn slot(&self, index: u16) -> SlotRef {
        SlotRef {
            holder: self.player,
            index,
        }
    }
}

#[derive(Clone, Copy)]
enum Requester {
    Player,
    Bare,
}

struct Case {
    name: &'static str,
    request: fn(&Layout) -> Request,
    requester: Requester,
    rejected: Rejected,
}

fn rejected(op: usize, reason: Reason) -> Rejected {
    Rejected { op, reason }
}

fn rejected_cases() -> [Case; 10] {
    [
        Case {
            name: "more than 128 operations",
            request: |at| {
                (0..129).fold(Request::new(at.id), |request, _| {
                    request.swap(at.slot(0), at.slot(3))
                })
            },
            requester: Requester::Player,
            rejected: rejected(128, Reason::TooManyOps),
        },
        Case {
            name: "an index past the end, after a valid operation",
            request: |at| {
                Request::new(at.id).split(at.slot(0), at.slot(3), 1).split(
                    at.slot(0),
                    at.slot(4),
                    1,
                )
            },
            requester: Requester::Player,
            rejected: rejected(1, Reason::NoSuchSlot),
        },
        Case {
            name: "a holder without slots",
            request: |at| {
                Request::new(at.id).merge(
                    SlotRef {
                        holder: at.bare,
                        index: 0,
                    },
                    at.slot(3),
                )
            },
            requester: Requester::Bare,
            rejected: rejected(0, Reason::NoSuchSlot),
        },
        Case {
            name: "the same slot",
            request: |at| Request::new(at.id).merge(at.slot(0), at.slot(0)),
            requester: Requester::Player,
            rejected: rejected(0, Reason::SameSlot),
        },
        Case {
            name: "a split of zero",
            request: |at| Request::new(at.id).split(at.slot(0), at.slot(3), 0),
            requester: Requester::Player,
            rejected: rejected(0, Reason::BadCount),
        },
        Case {
            name: "an empty source",
            request: |at| Request::new(at.id).merge(at.slot(3), at.slot(0)),
            requester: Requester::Player,
            rejected: rejected(0, Reason::EmptySource),
        },
        Case {
            name: "more items than the source holds",
            request: |at| Request::new(at.id).split(at.slot(0), at.slot(3), 11),
            requester: Requester::Player,
            rejected: rejected(0, Reason::NotEnough),
        },
        Case {
            name: "a different stack in the target, after a valid operation",
            request: |at| {
                Request::new(at.id)
                    .split(at.slot(0), at.slot(3), 2)
                    .merge(at.slot(3), at.slot(2))
            },
            requester: Requester::Player,
            rejected: rejected(1, Reason::NotEqual),
        },
        Case {
            name: "a count past the maximum stack size",
            request: |at| Request::new(at.id).split(at.slot(0), at.slot(1), 5),
            requester: Requester::Player,
            rejected: rejected(0, Reason::NoRoom),
        },
        Case {
            name: "a drop, before an invalid operation",
            request: |at| {
                Request::new(at.id)
                    .drop(at.slot(0), 4)
                    .merge(at.slot(3), at.slot(0))
            },
            requester: Requester::Player,
            rejected: rejected(1, Reason::EmptySource),
        },
    ]
}

#[test]
fn a_rejected_request_changes_nothing_and_reports_its_reason() {
    for case in rejected_cases() {
        let mut app = app();
        let world = app.world_mut();
        let id = request_id(world);
        let player = world.spawn(Slots::new(4)).id();
        let bare = world.spawn_empty().id();
        place(world, rare(10), player, 0);
        place(world, rare(60), player, 1);
        place(world, ItemStack::new(LORED, count(5)), player, 2);
        let layout = Layout { player, bare, id };
        let holder = match case.requester {
            Requester::Player => player,
            Requester::Bare => bare,
        };
        let before = snapshot(world);

        let results = request(world, holder, (case.request)(&layout));

        assert_eq!(snapshot(world), before, "{}", case.name);
        let expected = RequestResult {
            holder,
            id,
            outcome: Err(Refusal::Rejected(case.rejected)),
        };
        assert_eq!(results, [expected], "{}", case.name);
        let drops = world
            .resource_mut::<Messages<RequestDrop>>()
            .drain()
            .count();
        assert_eq!(drops, 0, "{}", case.name);
    }
}

#[derive(Resource, Default)]
struct Observed(Vec<RequestResult>);

#[test]
fn an_applied_request_moves_merges_splits_and_swaps_and_keeps_the_entities() {
    let mut app = app();
    app.init_resource::<Observed>().add_observer(
        |result: On<RequestResult>, mut observed: ResMut<Observed>| observed.0.push(*result),
    );
    let world = app.world_mut();
    let id = request_id(world);
    let player = world.spawn(Slots::new(5)).id();
    let cursor = world.spawn(Slots::new(1)).id();
    let source = place(world, rare(10), player, 0);
    let full = place(world, rare(60), player, 1);
    let lored = place(world, ItemStack::new(LORED, count(5)), player, 2);
    let merged = place(world, rare(3), player, 4);
    let at = |index| SlotRef {
        holder: player,
        index,
    };
    let cursor_slot = SlotRef {
        holder: cursor,
        index: 0,
    };
    let stacks_before = world.query::<&Kind>().iter(world).count();

    let results = request(
        world,
        player,
        Request::new(id)
            .split(at(0), at(3), 4)
            .merge(at(0), at(1))
            .swap(at(2), cursor_slot)
            .merge(at(4), at(0)),
    );

    let expected = RequestResult {
        holder: player,
        id,
        outcome: Ok(()),
    };
    assert_eq!(results, [expected]);
    assert_eq!(world.resource::<Observed>().0, [expected]);
    let [Some(kept), Some(filled), None, Some(split), None] = slots(world, player)[..] else {
        panic!("slots of the player: {:?}", slots(world, player));
    };
    assert_eq!(
        (kept, filled),
        (source, full),
        "a merge keeps the target entity"
    );
    assert_eq!(
        slots(world, cursor),
        [Some(lored)],
        "a swap moves the entity"
    );
    assert!(
        world.get_entity(merged).is_err(),
        "an emptied source despawns"
    );
    assert_eq!(items(world, source), Some(5));
    assert_eq!(items(world, full), Some(64));
    assert_eq!(items(world, lored), Some(5));
    assert!(
        value(world, split).is_some_and(|stack| stack.exact(&rare(4))),
        "a split copies the components"
    );
    assert_eq!(
        world.query::<&Kind>().iter(world).count(),
        stacks_before,
        "one stack despawned and one split spawned"
    );
}

#[test]
fn a_request_on_a_despawned_holder_does_nothing() {
    let mut app = app();
    let world = app.world_mut();
    let id = request_id(world);
    let player = world.spawn(Slots::new(1)).id();
    world.despawn(player);
    let at = SlotRef {
        holder: player,
        index: 0,
    };

    let results = request(world, player, Request::new(id).merge(at, at));

    assert_eq!(results, []);
}

#[test]
fn set_places_or_copies_a_stack_and_ends_the_stacks_it_replaces() {
    let mut app = app();
    let world = app.world_mut();
    let id = request_id(world);
    let player = world.spawn(Slots::new(4)).id();
    let replaced = place(world, rare(10), player, 0);
    let held = place(world, ItemStack::new(LORED, count(5)), player, 2);
    let emptied = place(world, rare(3), player, 3);
    let unplaced = spawn(world, rare(40));
    let at = |index| SlotRef {
        holder: player,
        index,
    };

    let results = request(
        world,
        player,
        Request::new(id)
            .set(at(0), Some(unplaced), 12)
            .set(at(1), Some(held), 64)
            .set(at(3), None, 0),
    );

    assert_eq!(
        results,
        [RequestResult {
            holder: player,
            id,
            outcome: Ok(()),
        }]
    );
    let [Some(first), Some(copy), Some(kept), None] = slots(world, player)[..] else {
        panic!("slots of the player: {:?}", slots(world, player));
    };
    assert_eq!((first, kept), (unplaced, held));
    assert_ne!(copy, held, "a stack in a slot is copied");
    assert!(value(world, copy).is_some_and(|stack| stack.exact(&ItemStack::new(LORED, count(64)))));
    assert!(value(world, held).is_some_and(|stack| stack.exact(&ItemStack::new(LORED, count(5)))));
    assert!(value(world, first).is_some_and(|stack| stack.exact(&rare(12))));
    assert!(world.get_entity(replaced).is_err(), "a replaced stack ends");
    assert!(world.get_entity(emptied).is_err(), "an emptied stack ends");
    assert_eq!(world.query::<&Kind>().iter(world).count(), 3);
}

#[derive(Debug, PartialEq)]
enum DroppedEntity {
    Source,
    New,
}

#[test]
fn a_drop_takes_its_items_out_of_the_slot_as_one_stack_without_placement() {
    struct DropCase {
        count: u8,
        slot_after: Option<u8>,
        entity: DroppedEntity,
    }
    let cases = [
        DropCase {
            count: 4,
            slot_after: Some(6),
            entity: DroppedEntity::New,
        },
        DropCase {
            count: 10,
            slot_after: None,
            entity: DroppedEntity::Source,
        },
    ];
    for case in cases {
        let mut app = app();
        let world = app.world_mut();
        let id = request_id(world);
        let player = world.spawn(Slots::new(1)).id();
        let source = place(world, rare(10), player, 0);
        let at = SlotRef {
            holder: player,
            index: 0,
        };

        let results = request(world, player, Request::new(id).drop(at, case.count));

        assert_eq!(results.len(), 1, "{}", case.count);
        assert_eq!(results[0].outcome, Ok(()), "{}", case.count);
        let drops: Vec<RequestDrop> = world
            .resource_mut::<Messages<RequestDrop>>()
            .drain()
            .collect();
        let [drop] = drops[..] else {
            panic!("drops of {}: {drops:?}", case.count);
        };
        assert_eq!((drop.holder, drop.id), (player, id), "{}", case.count);
        let entity = if drop.stack == source {
            DroppedEntity::Source
        } else {
            DroppedEntity::New
        };
        assert_eq!(entity, case.entity, "{}", case.count);
        assert!(
            value(world, drop.stack).is_some_and(|stack| stack.exact(&rare(case.count))),
            "{}",
            case.count
        );
        assert_eq!(world.get::<InSlot>(drop.stack), None, "{}", case.count);
        let slot_after = slots(world, player)[0].and_then(|stack| items(world, stack));
        assert_eq!(slot_after, case.slot_after, "{}", case.count);
    }
}

#[test]
fn a_set_then_a_full_drop_of_an_unplaced_stack_drops_that_stack() {
    let mut app = app();
    let world = app.world_mut();
    let id = request_id(world);
    let player = world.spawn(Slots::new(1)).id();
    let unplaced = spawn(world, rare(40));
    let at = SlotRef {
        holder: player,
        index: 0,
    };

    let results = request(
        world,
        player,
        Request::new(id).set(at, Some(unplaced), 12).drop(at, 12),
    );

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].outcome, Ok(()));
    let drops: Vec<RequestDrop> = world
        .resource_mut::<Messages<RequestDrop>>()
        .drain()
        .collect();
    let [drop] = drops[..] else {
        panic!("drops: {drops:?}");
    };
    assert_eq!(drop.stack, unplaced, "the unplaced stack itself drops");
    assert!(value(world, unplaced).is_some_and(|stack| stack.exact(&rare(12))));
    assert_eq!(slots(world, player), [None]);
    assert_eq!(
        world.query::<&Kind>().iter(world).count(),
        1,
        "no stack is left behind"
    );
}
