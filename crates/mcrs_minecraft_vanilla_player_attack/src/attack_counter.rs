use bevy_ecs::change_detection::DetectChangesMut;
use bevy_ecs::lifecycle::Add;
use bevy_ecs::observer::On;
use bevy_ecs::query::Has;
use bevy_ecs::system::Query;
use bevy_ecs::system::Res;
use mcrs_minecraft_attack_cooldown::AttackCounter;
use mcrs_minecraft_damage::Vitals;
use mcrs_minecraft_engine_player::UnloadedClient;
use mcrs_minecraft_engine_world::birth_clock::BirthClock;
use mcrs_minecraft_game_mode::PlayerGameMode;
use mcrs_minecraft_network::event::Received;
use mcrs_minecraft_protocol_game::serverbound::ServerboundPunch;

use crate::birth_tick::birth_tick;
use crate::ignores_attacks::ignores_attacks;

pub(crate) fn start_counting(
    added: On<Add<AttackCounter>>,
    clock: Option<Res<BirthClock>>,
    mut counters: Query<&mut AttackCounter>,
) {
    if let Ok(mut counter) = counters.get_mut(added.entity) {
        counter.set_if_neq(AttackCounter {
            reset_at: birth_tick(clock.as_deref()),
        });
    }
}

pub(crate) fn reset_on_punch(
    received: On<Received<ServerboundPunch>>,
    clock: Option<Res<BirthClock>>,
    mut players: Query<(
        &mut AttackCounter,
        &PlayerGameMode,
        Option<&Vitals>,
        Has<UnloadedClient>,
    )>,
) {
    if received.packet().is_none() {
        return;
    }
    let Ok((mut counter, mode, vitals, unloaded)) = players.get_mut(received.entity) else {
        return;
    };
    if ignores_attacks(unloaded, mode, vitals) {
        return;
    }
    counter.set_if_neq(AttackCounter {
        reset_at: birth_tick(clock.as_deref()),
    });
}
