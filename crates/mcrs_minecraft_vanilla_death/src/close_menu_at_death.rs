use bevy_ecs::message::MessageReader;
use bevy_ecs::query::With;
use bevy_ecs::system::Commands;
use bevy_ecs::system::Query;
use mcrs_minecraft_engine_damage::Died;
use mcrs_minecraft_engine_inventory_menu::MenuCommandsExt;
use mcrs_minecraft_engine_inventory_menu::Menus;
use mcrs_minecraft_engine_item::Slots;
use mcrs_minecraft_engine_player::PlayerBody;
use mcrs_minecraft_engine_world::entity::physics::Transform;
use mcrs_minecraft_engine_world::entity::player::Player;
use mcrs_minecraft_entity_key::EntityUuid;
use mcrs_minecraft_player_holders::PlayerHolders;
use mcrs_minecraft_vanilla_item_entity::ItemEntityCommandsExt;

use crate::drop_held_stacks::menu_rest_launch;

pub(crate) fn close_menu_at_death(
    mut deaths: MessageReader<Died>,
    players: Query<
        (
            &Menus,
            &PlayerHolders,
            &Transform,
            PlayerBody,
            Option<&EntityUuid>,
        ),
        With<Player>,
    >,
    holder_slots: Query<&Slots>,
    mut commands: Commands,
) {
    for death in deaths.read() {
        let Ok((menus, holders, transform, body, uuid)) = players.get(death.target) else {
            continue;
        };
        if menus.open() == menus.iter().next() {
            continue;
        }
        let launch = menu_rest_launch(transform, &body, uuid);
        if let Ok(cursor) = holder_slots.get(holders.cursor) {
            for stack in cursor.occupied() {
                commands.entity(stack).launch(launch);
            }
        }
        commands.entity(death.target).close_menu();
    }
}
