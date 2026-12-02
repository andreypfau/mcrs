use bevy_ecs::system::EntityCommands;
use bevy_ecs::world::EntityWorldMut;
use mcrs_minecraft_engine_item::StackCommandsExt;
use mcrs_minecraft_item_component::Kind;

use crate::Launch;
use crate::launch::Launching;
use crate::launch_sequence::LaunchSequence;

pub trait ItemEntityCommandsExt {
    fn launch(&mut self, launch: Launch) -> &mut Self;
}

impl ItemEntityCommandsExt for EntityCommands<'_> {
    fn launch(&mut self, launch: Launch) -> &mut Self {
        self.drop_at(launch.form.position())
            .queue_silenced(move |mut entity: EntityWorldMut| {
                if entity.contains::<Kind>() {
                    let sequence = entity
                        .get_resource_mut::<LaunchSequence>()
                        .map_or(0, |mut next| next.take());
                    entity.insert((
                        launch.values,
                        Launching {
                            source: launch.source,
                            form: launch.form,
                            sequence,
                        },
                    ));
                }
            })
    }
}
