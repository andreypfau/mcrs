use alloc::vec::Vec;

use crate::ItemComponent;
use crate::PatchEntry;

pub(crate) fn set<T: ItemComponent>(patch: &mut Vec<PatchEntry>, value: T) {
    put_entry(patch, value.into_entry());
}

pub(crate) fn unset<T: ItemComponent>(patch: &mut Vec<PatchEntry>) {
    match T::builtin_key() {
        Some(key) => put_entry(patch, PatchEntry::Removal(key)),
        None => {
            let key = T::patch_key();
            if let Ok(index) = patch.binary_search_by(|present| present.key().cmp(&key)) {
                patch.remove(index);
            }
        }
    }
}

pub(crate) fn put_entry(patch: &mut Vec<PatchEntry>, entry: PatchEntry) {
    match patch.binary_search_by(|present| present.key().cmp(&entry.key())) {
        Ok(index) => {
            if let Some(present) = patch.get_mut(index) {
                *present = entry;
            }
        }
        Err(index) => patch.insert(index, entry),
    }
}
