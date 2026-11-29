use bevy::prelude::*;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_engine_inventory_menu::Menus;
use mcrs_minecraft_gui_primitives::point;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_screen::Backdrop;
use mcrs_minecraft_gui_screen::EscapeRule;
use mcrs_minecraft_gui_screen::FigurePlacement;
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::ScreenReplace;
use mcrs_minecraft_gui_screen::ShowsFigure;
use mcrs_minecraft_inventory_client::shows_inventory_menu;
use mcrs_minecraft_menu_geometry::MenuGeometry;

use crate::figure_points::placed_at;

pub(crate) const SURVIVAL_FIGURE: FigurePlacement = FigurePlacement {
    rect: IRect {
        min: IVec2::new(26, 8),
        max: IVec2::new(75, 78),
    },
    units_per_block: 30.0,
};

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[require(
    ScreenEntry = ScreenEntry { replace: ScreenReplace::All },
    EscapeRule = EscapeRule::Refuse,
    Backdrop = Backdrop::InGameGradient,
    ShowsFigure
)]
pub struct ContainerScreen;

#[must_use]
pub(crate) fn inventory_window_corner(size: GuiSize) -> IVec2 {
    point(MenuGeometry::INVENTORY.window(size.width, size.height))
}

pub(crate) fn place_container_figure(
    size: Res<GuiSize>,
    player: Query<&Menus, With<Player>>,
    mut screens: Query<(Entity, &mut ShowsFigure), With<ContainerScreen>>,
) {
    let inventory = player
        .single()
        .ok()
        .filter(|menus| shows_inventory_menu(menus))
        .and_then(Menus::open);
    let placement = placed_at(SURVIVAL_FIGURE, inventory_window_corner(*size));
    for (screen, mut figure) in &mut screens {
        figure.set_if_neq(ShowsFigure(
            (inventory == Some(screen)).then_some(placement),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcrs_minecraft_engine_inventory_menu::MenuButtons;
    use mcrs_minecraft_engine_inventory_menu::MenuCommandsExt;
    use mcrs_minecraft_engine_inventory_menu::MenuParts;
    use mcrs_minecraft_engine_item::ItemPlugin;
    use mcrs_minecraft_engine_item::Slots;
    use mcrs_minecraft_inventory_file::PlayerItems;
    use mcrs_minecraft_inventory_menu::MenuLayout;
    use mcrs_minecraft_menu_key::menu_keys::MenuType;
    use mcrs_minecraft_player_holders::PlayerHoldersPlugin;
    use mcrs_minecraft_player_holders::restore_holders;

    fn shown_figure(app: &mut App, player: Entity) -> Option<FigurePlacement> {
        let menu = app.world().get::<Menus>(player).unwrap().open().unwrap();
        app.world_mut().entity_mut(menu).insert(ContainerScreen);
        app.update();
        app.world().get::<ShowsFigure>(menu).unwrap().0
    }

    #[test]
    fn only_the_inventory_menu_shows_the_survival_figure() {
        let mut app = App::new();
        app.insert_resource(GuiSize {
            width: 427,
            height: 240,
            scale: 1,
        })
        .add_plugins((ItemPlugin::default(), PlayerHoldersPlugin))
        .add_systems(Update, place_container_figure);
        let world = app.world_mut();
        let player = world.spawn(Player).id();
        world
            .run_system_cached_with(restore_holders, (player, PlayerItems::default()))
            .unwrap();
        world.flush();

        assert_eq!(
            shown_figure(&mut app, player),
            Some(FigurePlacement {
                rect: IRect::new(151, 45, 200, 115),
                units_per_block: 30.0,
            }),
            "the figure rectangle of the experiment"
        );

        let world = app.world_mut();
        let chest = world.spawn(Slots::new(27)).id();
        world.commands().entity(player).open_menu(
            MenuLayout::of(MenuType::Generic9x3).unwrap(),
            MenuParts::new([chest, player]).unwrap(),
            MenuButtons::default(),
        );
        world.flush();
        assert_eq!(shown_figure(&mut app, player), None);
    }
}
