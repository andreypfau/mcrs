use bevy_ecs::change_detection::DetectChangesMut;
use bevy_ecs::system::Query;
use bevy_ecs::system::ResMut;
use mcrs_minecraft_damage::Vitals;

use crate::vitals_work::VitalsWork;

pub(crate) fn tick_vitals(mut work: ResMut<VitalsWork>, mut vitals: Query<&mut Vitals>) {
    work.0.retain(|&entity| {
        let Ok(mut vitals) = vitals.get_mut(entity) else {
            return false;
        };
        let mut next = *vitals;
        let counting = next.count_down();
        vitals.set_if_neq(next);
        counting
    });
}
