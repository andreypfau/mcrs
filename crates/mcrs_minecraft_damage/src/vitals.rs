#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
pub struct Vitals {
    pub health: f32,
    pub absorption: f32,
    pub last_damage: f32,
    pub damage_cooldown: u8,
    pub hurt_time: u8,
    pub death_time: Option<u8>,
}

const _: () = assert!(
    size_of::<Vitals>() == 16,
    "a living entity pays 16 bytes for its health state"
);

impl Vitals {
    #[must_use]
    pub const fn new(health: f32) -> Self {
        Self {
            health,
            absorption: 0.0,
            last_damage: 0.0,
            damage_cooldown: 0,
            hurt_time: 0,
            death_time: None,
        }
    }

    #[must_use]
    pub const fn is_alive(&self) -> bool {
        self.death_time.is_none()
    }

    #[must_use]
    pub const fn has_health(&self) -> bool {
        self.health > 0.0
    }

    #[must_use]
    pub const fn is_counting(&self) -> bool {
        self.hurt_time > 0 || self.damage_cooldown > 0 || !self.is_alive()
    }

    pub fn count_down(&mut self) -> bool {
        self.hurt_time = self.hurt_time.saturating_sub(1);
        self.damage_cooldown = self.damage_cooldown.saturating_sub(1);
        self.death_time = self.death_time.map(|ticks| ticks.saturating_add(1));
        self.is_counting()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_down_steps_each_counter_and_reports_whether_work_remains() {
        let rows = [
            (0, 0, None, 0, 0, None, false),
            (1, 0, None, 0, 0, None, false),
            (0, 1, None, 0, 0, None, false),
            (2, 3, None, 1, 2, None, true),
            (0, 0, Some(0), 0, 0, Some(1), true),
            (0, 0, Some(u8::MAX), 0, 0, Some(u8::MAX), true),
        ];
        for (
            hurt_time,
            damage_cooldown,
            death_time,
            hurt_after,
            cooldown_after,
            death_after,
            counts,
        ) in rows
        {
            let mut vitals = Vitals {
                hurt_time,
                damage_cooldown,
                death_time,
                ..Vitals::new(1.0)
            };
            assert_eq!(vitals.count_down(), counts, "{vitals:?}");
            assert_eq!(
                (vitals.hurt_time, vitals.damage_cooldown, vitals.death_time),
                (hurt_after, cooldown_after, death_after)
            );
        }
    }
}
