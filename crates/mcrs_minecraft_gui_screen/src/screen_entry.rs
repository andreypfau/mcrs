use bevy_ecs::prelude::*;

use crate::Backdrop;
use crate::EscapeRule;
use crate::ScreenStack;
use crate::TopScreen;
use crate::WorldPause;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScreenReplace {
    #[default]
    None,
    Top,
    All,
    At(Entity),
}

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[require(EscapeRule, Backdrop, WorldPause)]
pub struct ScreenEntry {
    pub replace: ScreenReplace,
}

pub(crate) fn enter_stack(
    add: On<Add<ScreenEntry>>,
    entries: Query<&ScreenEntry>,
    mut stack: ResMut<ScreenStack>,
    mut commands: Commands,
) {
    let screen = add.event().entity;
    let Ok(entry) = entries.get(screen) else {
        return;
    };
    match entry.replace {
        ScreenReplace::At(target) if stack.index_of(target).is_some() => {
            stack.replace(target, screen);
            commands
                .entity(target)
                .try_remove::<(ScreenEntry, TopScreen)>();
            if stack.top() == Some(screen) {
                commands.entity(screen).try_insert(TopScreen);
            }
            return;
        }
        ScreenReplace::Top => {
            if let Some(old) = stack.pop() {
                commands
                    .entity(old)
                    .try_remove::<(ScreenEntry, TopScreen)>();
            }
        }
        ScreenReplace::All => {
            for old in stack.drain() {
                commands
                    .entity(old)
                    .try_remove::<(ScreenEntry, TopScreen)>();
            }
        }
        ScreenReplace::None | ScreenReplace::At(_) => {}
    }
    if let Some(old) = stack.top() {
        commands.entity(old).try_remove::<TopScreen>();
    }
    stack.push(screen);
    commands.entity(screen).try_insert(TopScreen);
}

pub(crate) fn leave_stack(
    remove: On<Remove<ScreenEntry>>,
    mut stack: ResMut<ScreenStack>,
    mut commands: Commands,
) {
    let screen = remove.event().entity;
    let was_top = stack.top() == Some(screen);
    stack.remove(screen);
    if was_top {
        commands.entity(screen).try_remove::<TopScreen>();
        if let Some(top) = stack.top() {
            commands.entity(top).try_insert(TopScreen);
        }
    }
}

pub fn despawn_without_entry<K: Component>(
    remove: On<Remove<ScreenEntry>>,
    kinds: Query<(), With<K>>,
    mut commands: Commands,
) {
    let screen = remove.event().entity;
    if kinds.contains(screen) {
        commands.entity(screen).try_despawn();
    }
}
