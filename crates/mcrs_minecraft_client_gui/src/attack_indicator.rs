use bevy::math::IVec2;
use bevy::prelude::*;
use mcrs_minecraft_attack_cooldown::AttackCounter;
use mcrs_minecraft_attack_cooldown::attack_delay;
use mcrs_minecraft_client_world::GuiTick;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_entity_attribute::AttributeInstances;
use mcrs_minecraft_entity_attribute::attribute_keys::Attribute;

use crate::aim::Aim;

pub(crate) const INDICATOR_FULL: IVec2 = IVec2::splat(16);
pub(crate) const INDICATOR_BAR: IVec2 = IVec2::new(16, 4);
pub(crate) const INDICATOR_LEFT_OF_CENTRE: i32 = 8;
pub(crate) const INDICATOR_BELOW_CENTRE: i32 = 9;
const PROGRESS_STEPS: f32 = 17.0;
const FULL_SPRITE_DELAY_LIMIT: f32 = 5.0;

const NO_OFFSET: f32 = 0.0;
const FULLY_CHARGED: AttackCharge = AttackCharge {
    counter: AttackCounter { reset_at: 0 },
    now: u64::MAX,
    speed: 4.0,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AttackCharge {
    counter: AttackCounter,
    now: u64,
    speed: f64,
}

impl AttackCharge {
    pub(crate) fn of(
        counter: Option<&AttackCounter>,
        attributes: Option<&AttributeInstances>,
        tick: Option<&GuiTick>,
    ) -> AttackCharge {
        let speed = attributes.and_then(|attributes| attributes.value(Attribute::AttackSpeed));
        let (Some(counter), Some(speed)) = (counter, speed) else {
            return FULLY_CHARGED;
        };
        AttackCharge {
            counter: *counter,
            now: tick.map_or(0, |tick| tick.0),
            speed,
        }
    }

    fn charge(self) -> f32 {
        self.counter.strength(self.now, self.speed, NO_OFFSET)
    }

    fn charged_a_tick_ago(self) -> bool {
        self.counter
            .strength(self.now.saturating_sub(1), self.speed, NO_OFFSET)
            >= 1.0
    }

    fn delay(self) -> f32 {
        attack_delay(self.speed)
    }
}

pub(crate) fn charging(
    players: Query<(Option<&AttackCounter>, Option<&AttributeInstances>), With<Player>>,
    tick: Option<Res<GuiTick>>,
) -> bool {
    players.iter().any(|(counter, attributes)| {
        !AttackCharge::of(counter, attributes, tick.as_deref()).charged_a_tick_ago()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Indicator {
    Hidden,
    Full,
    Bar { progress: i32 },
}

pub(crate) fn attack_indicator(attack: AttackCharge, aim: Aim) -> Indicator {
    let charge = attack.charge();
    let charged = charge >= 1.0;
    if charged && aim == Aim::LivingInReach && attack.delay() > FULL_SPRITE_DELAY_LIMIT {
        Indicator::Full
    } else if charged {
        Indicator::Hidden
    } else {
        Indicator::Bar {
            progress: (charge * PROGRESS_STEPS).floor() as i32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SWORD: f32 = 12.5;
    const HAND: f32 = 5.0;

    #[test]
    fn the_indicator_follows_the_charge_and_the_aim() {
        let attack = |ticks, delay: f32| AttackCharge {
            counter: AttackCounter { reset_at: 0 },
            now: ticks,
            speed: 20.0 / f64::from(delay),
        };
        let cases: [(&str, AttackCharge, Aim, Indicator); 7] = [
            (
                "an empty bar after a reset",
                attack(0, SWORD),
                Aim::Other,
                Indicator::Bar { progress: 0 },
            ),
            (
                "half a sword",
                attack(6, SWORD),
                Aim::Other,
                Indicator::Bar { progress: 8 },
            ),
            (
                "a sword one tick before the charge",
                attack(12, SWORD),
                Aim::LivingInReach,
                Indicator::Bar { progress: 16 },
            ),
            (
                "a hand at 0.8",
                attack(4, HAND),
                Aim::Other,
                Indicator::Bar { progress: 13 },
            ),
            (
                "a charged hand on a living entity",
                attack(5, HAND),
                Aim::LivingInReach,
                Indicator::Hidden,
            ),
            (
                "a charged sword on a living entity",
                attack(13, SWORD),
                Aim::LivingInReach,
                Indicator::Full,
            ),
            (
                "a charged sword with a miss",
                attack(13, SWORD),
                Aim::Other,
                Indicator::Hidden,
            ),
        ];
        for (name, attack, aim, expected) in cases {
            assert_eq!(attack_indicator(attack, aim), expected, "{name}");
        }
    }
}
