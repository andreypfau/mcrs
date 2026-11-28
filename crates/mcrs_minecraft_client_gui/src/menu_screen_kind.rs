use bevy::ecs::system::EntityCommands;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use mcrs_minecraft_engine_inventory_menu::Menus;
use mcrs_minecraft_game_mode::Abilities;
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::ShowsFigure;
use mcrs_minecraft_inventory_client::CreativeScreen;
use mcrs_minecraft_inventory_client::shows_inventory_menu;

use crate::container_screen::ContainerScreen;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuScreenKind {
    Container,
    Creative,
}

impl MenuScreenKind {
    #[must_use]
    pub fn of(menus: &Menus, abilities: Option<&Abilities>) -> Self {
        if shows_inventory_menu(menus) && abilities.is_some_and(|abilities| abilities.instant_build)
        {
            Self::Creative
        } else {
            Self::Container
        }
    }

    pub fn open(self, mut menu: EntityCommands) {
        match self {
            Self::Container => menu.try_insert(ContainerScreen),
            Self::Creative => menu.try_insert(CreativeScreen),
        };
    }

    pub fn swap_to(self, mut menu: EntityCommands) {
        self.open(menu.reborrow());
        match self {
            Self::Container => menu.try_remove::<CreativeScreen>(),
            Self::Creative => menu.try_remove::<ContainerScreen>(),
        };
    }

    pub fn close(mut menu: EntityCommands) {
        menu.try_remove::<(ContainerScreen, CreativeScreen, ScreenEntry, ShowsFigure)>();
    }
}

type ScreenKinds = (Entity, Has<CreativeScreen>);
type AnyKind = Or<(With<ContainerScreen>, With<CreativeScreen>)>;

#[derive(SystemParam)]
pub(crate) struct MenuScreens<'w, 's> {
    screens: Query<'w, 's, ScreenKinds, AnyKind>,
}

impl MenuScreens<'_, '_> {
    pub(crate) fn shown(&self, menus: &Menus) -> Option<MenuScreenKind> {
        let (_, creative) = self.screens.get(menus.open()?).ok()?;
        Some(if creative {
            MenuScreenKind::Creative
        } else {
            MenuScreenKind::Container
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.screens.is_empty()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
        self.screens.iter().map(|(screen, _)| screen)
    }
}
