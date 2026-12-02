use bevy::prelude::*;
use mcrs_minecraft_attack_cooldown::AttackCounter;
use mcrs_minecraft_engine_item::Selected;
use mcrs_minecraft_engine_item::Slots;
use mcrs_minecraft_game_mode::GameMode;
use mcrs_minecraft_game_mode::PlayerGameMode;
use mcrs_minecraft_inventory_client::HandInput;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_player_holders::HandAction;

use crate::gui_tick::GuiTick;
use crate::local_player::LocalPlayerTick;
use crate::player::Player;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LastMainHandKind(Option<Kind>);

pub struct AttackCounterPlugin;

impl Plugin for AttackCounterPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(start_counting).add_systems(
            FixedUpdate,
            (
                reset_on_drop
                    .run_if(on_message::<HandInput>)
                    .before(LocalPlayerTick),
                reset_on_main_hand_change.after(LocalPlayerTick),
            ),
        );
    }
}

pub(crate) fn reset(mut counter: Mut<AttackCounter>, tick: Option<&GuiTick>) {
    counter.set_if_neq(AttackCounter {
        reset_at: tick.map_or(0, |tick| tick.0),
    });
}

fn start_counting(
    added: On<Add<AttackCounter>>,
    tick: Option<Res<GuiTick>>,
    mut counters: Query<&mut AttackCounter>,
) {
    if let Ok(mut counter) = counters.get_mut(added.entity) {
        reset(counter.reborrow(), tick.as_deref());
    }
}

fn reset_on_drop(
    mut inputs: MessageReader<HandInput>,
    tick: Option<Res<GuiTick>>,
    mut players: Query<(&mut AttackCounter, Option<&PlayerGameMode>), With<Player>>,
) {
    for input in inputs.read() {
        if !matches!(input.action, HandAction::DropOne | HandAction::DropStack) {
            continue;
        }
        let Ok((mut counter, mode)) = players.get_mut(input.viewer) else {
            continue;
        };
        if mode.is_some_and(|mode| mode.0 == GameMode::Spectator) {
            continue;
        }
        reset(counter.reborrow(), tick.as_deref());
    }
}

fn reset_on_main_hand_change(
    tick: Option<Res<GuiTick>>,
    mut players: Populated<
        (
            &mut AttackCounter,
            &mut LastMainHandKind,
            Option<&Slots>,
            Option<&Selected>,
        ),
        With<Player>,
    >,
    kinds: Query<&Kind>,
) {
    for (mut counter, mut last, slots, selected) in &mut players {
        let held = slots
            .zip(selected)
            .and_then(|(slots, selected)| slots.get(usize::from(selected.0)))
            .and_then(|stack| kinds.get(stack).ok().copied());
        if last.0 != held {
            last.0 = held;
            reset(counter.reborrow(), tick.as_deref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GuiTickPlugin;
    use mcrs_minecraft_engine_item::HolderCommandsExt;
    use mcrs_minecraft_engine_registries::test_item_table;
    use mcrs_minecraft_item_component::Count;
    use mcrs_minecraft_item_stack::ItemStack;

    fn tick(app: &mut App) {
        app.world_mut().run_schedule(FixedUpdate);
    }

    fn ticks(app: &App, player: Entity) -> u32 {
        let now = app.world().resource::<GuiTick>().0;
        let reset_at = app.world().get::<AttackCounter>(player).unwrap().reset_at;
        u32::try_from(now - reset_at).unwrap()
    }

    fn drop_one(app: &mut App, player: Entity) {
        app.world_mut().write_message(HandInput {
            viewer: player,
            action: HandAction::DropOne,
        });
    }

    #[test]
    fn atk_str_002_the_client_counter_counts_ticks_and_resets_on_a_drop_and_a_main_hand_change() {
        let mut app = App::new();
        app.add_plugins((GuiTickPlugin, AttackCounterPlugin))
            .add_message::<HandInput>()
            .insert_resource(test_item_table());
        for _ in 0..3 {
            tick(&mut app);
        }
        let world = app.world_mut();
        let player = world.spawn((Player, Selected(0))).id();
        let stone = ItemStack::new(Kind(1), Count::new(1).unwrap());
        world
            .commands()
            .entity(player)
            .load_inventory(vec![Some(stone), None]);
        world.flush();
        assert_eq!(ticks(&app, player), 0, "a new player starts at 0");

        tick(&mut app);
        assert_eq!(
            ticks(&app, player),
            0,
            "the first item resets after the increase"
        );
        tick(&mut app);
        tick(&mut app);
        assert_eq!(ticks(&app, player), 2);

        app.world_mut().get_mut::<Selected>(player).unwrap().0 = 1;
        tick(&mut app);
        assert_eq!(ticks(&app, player), 0, "an empty hand is another item type");

        tick(&mut app);
        drop_one(&mut app, player);
        tick(&mut app);
        assert_eq!(ticks(&app, player), 1, "a drop resets before the increase");

        app.world_mut()
            .entity_mut(player)
            .insert(PlayerGameMode(GameMode::Spectator));
        drop_one(&mut app, player);
        tick(&mut app);
        assert_eq!(ticks(&app, player), 2, "a spectator drops nothing");
    }
}
