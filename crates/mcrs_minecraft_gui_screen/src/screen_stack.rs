use alloc::vec::Vec;
use bevy_ecs::prelude::*;

#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct ScreenStack(Vec<Entity>);

impl ScreenStack {
    #[must_use]
    pub fn top(&self) -> Option<Entity> {
        self.0.last().copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
        self.0.iter().copied()
    }

    #[must_use]
    pub fn index_of(&self, screen: Entity) -> Option<usize> {
        self.0.iter().position(|&entry| entry == screen)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn push(&mut self, screen: Entity) {
        self.0.push(screen);
    }

    pub(crate) fn drain(&mut self) -> impl Iterator<Item = Entity> + '_ {
        self.0.drain(..)
    }

    pub(crate) fn pop(&mut self) -> Option<Entity> {
        self.0.pop()
    }

    pub(crate) fn replace(&mut self, target: Entity, screen: Entity) {
        if let Some(slot) = self.0.iter_mut().find(|entry| **entry == target) {
            *slot = screen;
        }
    }

    pub(crate) fn remove(&mut self, screen: Entity) {
        self.0.retain(|&entry| entry != screen);
    }
}
