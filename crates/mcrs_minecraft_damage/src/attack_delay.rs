const TICKS_PER_SECOND: f64 = 20.0;

#[must_use]
pub fn attack_delay(attack_speed: f64) -> f32 {
    (1.0 / attack_speed * TICKS_PER_SECOND) as f32
}
