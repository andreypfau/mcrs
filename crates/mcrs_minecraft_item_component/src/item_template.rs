use alloc::vec::Vec;

use crate::Count;
use crate::ItemComponent;
use crate::Kind;
use crate::PatchEntry;
use crate::patch_edit;

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct ItemTemplate {
    pub kind: Kind,
    pub count: Count,
    pub(crate) patch: Vec<PatchEntry>,
}

impl ItemTemplate {
    #[must_use]
    pub fn new(kind: Kind, count: Count) -> Self {
        Self {
            kind,
            count,
            patch: Vec::new(),
        }
    }

    #[must_use]
    pub fn set<T: ItemComponent>(mut self, value: T) -> Self {
        patch_edit::set(&mut self.patch, value);
        self
    }

    #[must_use]
    pub fn unset<T: ItemComponent>(mut self) -> Self {
        patch_edit::unset::<T>(&mut self.patch);
        self
    }

    #[must_use]
    pub fn patch(&self) -> &[PatchEntry] {
        &self.patch
    }

    #[doc(hidden)]
    #[must_use]
    pub fn with_entry(mut self, entry: PatchEntry) -> Self {
        self.put_entry(entry);
        self
    }

    pub fn put_entry(&mut self, entry: PatchEntry) {
        patch_edit::put_entry(&mut self.patch, entry);
    }

    pub fn retain(&mut self, keep: impl FnMut(&PatchEntry) -> bool) {
        self.patch.retain(keep);
    }
}
