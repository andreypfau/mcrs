use std::borrow::Cow;

use mcrs_minecraft_item_component::{Count, ItemComponent, Kind, MaxStackSize};
use mcrs_minecraft_item_stack::ItemStack;
use mcrs_minecraft_item_stack::StackView;
use mcrs_minecraft_item_stack::StackWithTable;
use mcrs_minecraft_item_table::ItemTable;
use mcrs_minecraft_predicate::{BakedItemPredicate, ItemSubject};

#[derive(Debug, Clone)]
pub(crate) struct WorkStack<'a> {
    item: Option<Cow<'a, ItemStack>>,
    pub(crate) count: i32,
}

impl<'a> WorkStack<'a> {
    pub(crate) fn one(kind: Kind) -> Self {
        Self {
            item: carrier(kind),
            count: 1,
        }
    }

    pub(crate) fn copy(stack: Option<&'a ItemStack>) -> Self {
        match stack {
            Some(stack) => Self {
                item: Some(Cow::Borrowed(stack)),
                count: i32::from(stack.count().get()),
            },
            None => Self {
                item: None,
                count: 0,
            },
        }
    }

    pub(crate) fn count(&self) -> i32 {
        match self.read() {
            Some(_) => self.count,
            None => 0,
        }
    }

    pub(crate) fn read(&self) -> Option<&ItemStack> {
        self.item.as_deref().filter(|_| self.count > 0)
    }

    pub(crate) fn kind(&self) -> Option<Kind> {
        self.read().map(|stack| stack.kind())
    }

    pub(crate) fn passes(&self, filter: &BakedItemPredicate, items: &ItemTable) -> bool {
        match self.read() {
            Some(stack) => filter.matches_count(stack, self.count, items),
            None => filter.matches(ItemSubject::Empty, items),
        }
    }

    pub(crate) fn set<T: ItemComponent + 'static>(&mut self, value: T, items: &ItemTable) {
        let Some(stack) = self.item.take() else {
            return;
        };
        self.item = Some(Cow::Owned(stack.into_owned().set(value, items)));
    }

    pub(crate) fn set_kind(&mut self, kind: Kind, items: &ItemTable) {
        let Some(stack) = self.item.take() else {
            return;
        };
        let mut template = stack.into_owned().into_template();
        template.kind = kind;
        self.item = Some(Cow::Owned(ItemStack::normalize(template, items)));
    }

    pub(crate) fn replace(&mut self, kind: Kind, count: i32) {
        self.item = carrier(kind);
        self.count = count;
    }

    pub(crate) fn discard(&mut self) {
        self.item = None;
        self.count = 0;
    }

    fn max_stack_size(&self, items: &ItemTable) -> u8 {
        let view = self
            .item
            .as_deref()
            .map(|stack| StackWithTable::new(stack, items));
        Count::capacity(view.as_ref().and_then(StackWithTable::get::<MaxStackSize>))
    }

    pub(crate) fn divide(&self, items: &ItemTable, stacks: &mut Vec<Option<ItemStack>>) {
        let Some(source) = self.read() else {
            stacks.push(None);
            return;
        };
        let max = i32::from(self.max_stack_size(items).max(1));
        let mut rest = self.count;
        while rest > 0 {
            let part = rest.min(max);
            let Some(count) = u8::try_from(part).ok().and_then(Count::new) else {
                return;
            };
            let mut stack = source.clone();
            stack.set_count(count);
            stacks.push(Some(stack));
            rest -= part;
        }
    }
}

fn carrier<'a>(kind: Kind) -> Option<Cow<'a, ItemStack>> {
    Count::new(1).map(|one| Cow::Owned(ItemStack::new(kind, one)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcrs_minecraft_item_component::{Builtin, Damage, RepairCost};

    #[test]
    fn stk_pat_004_set_kind_normalizes_the_patch_against_the_new_prototype() {
        let items = ItemTable::leak([
            vec![Builtin::Damage(Damage(0))],
            vec![Builtin::MaxStackSize(MaxStackSize(16))],
        ]);
        let one = Count::new(1).expect("a count above 0");
        let stack = ItemStack::new(Kind(0), one)
            .set(MaxStackSize(16), &items)
            .unset::<Damage>(&items)
            .set(RepairCost(2), &items);
        let mut work = WorkStack::copy(Some(&stack));
        work.set_kind(Kind(1), &items);
        let expected = ItemStack::new(Kind(1), one).set(RepairCost(2), &items);
        assert!(work.read().is_some_and(|stack| stack.exact(&expected)));
    }

    #[test]
    fn stk_cnt_007_divide_places_every_item_for_a_maximum_stack_size_above_99() {
        let items = ItemTable::leak([Vec::new()]);
        let one = Count::new(1).expect("a count above 0");
        for (size, total, expected) in [
            (200, 150, vec![99, 51]),
            (255, 99, vec![99]),
            (16, 40, vec![16, 16, 8]),
            (0, 3, vec![1, 1, 1]),
        ] {
            let stack = ItemStack::new(Kind(0), one).set(MaxStackSize(size), &items);
            let mut work = WorkStack::copy(Some(&stack));
            work.count = total;
            let mut stacks = Vec::new();
            work.divide(&items, &mut stacks);
            let counts: Vec<u8> = stacks
                .iter()
                .flatten()
                .map(|stack| stack.count().get())
                .collect();
            assert_eq!(counts, expected, "size {size}");
        }
    }
}
