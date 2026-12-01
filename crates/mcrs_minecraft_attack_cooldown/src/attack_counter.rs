const TICKS_PER_SECOND: f64 = 20.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
pub struct AttackCounter {
    pub reset_at: u64,
}

impl AttackCounter {
    #[must_use]
    pub fn strength(self, now: u64, attack_speed: f64, offset: f32) -> f32 {
        let ticks = u32::try_from(now.saturating_sub(self.reset_at)).unwrap_or(u32::MAX);
        ((ticks as f32 + offset) / attack_delay(attack_speed)).clamp(0.0, 1.0)
    }
}

#[must_use]
pub fn attack_delay(attack_speed: f64) -> f32 {
    (1.0 / attack_speed * TICKS_PER_SECOND) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT_SPEED: f64 = 4.0;
    const HALF_TICK: f32 = 0.5;

    #[test]
    fn strength_of_counter() {
        let cases = [
            (0, DEFAULT_SPEED, 0.1),
            (4, DEFAULT_SPEED, 0.9),
            (5, DEFAULT_SPEED, 1.0),
            (6, DEFAULT_SPEED, 1.0),
        ];
        for (ticks, attack_speed, expected) in cases {
            let counter = AttackCounter { reset_at: 10 };
            assert_eq!(
                counter.strength(10 + ticks, attack_speed, HALF_TICK),
                expected,
                "ticks {ticks}"
            );
        }
    }
}
