use bevy_ecs::prelude::*;

use crate::EscapeRule;
use crate::ScreenEntry;
use crate::TopScreen;

pub fn close_top_screen(
    top: Single<(Entity, &EscapeRule), With<TopScreen>>,
    mut commands: Commands,
) {
    let (entity, rule) = *top;
    if *rule == EscapeRule::Close {
        commands
            .entity(entity)
            .try_remove::<(ScreenEntry, TopScreen)>();
    }
}
