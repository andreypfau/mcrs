use bevy::ecs::system::EntityCommands;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use mcrs_minecraft_engine_inventory_menu::Menus;
use mcrs_minecraft_game_mode::Abilities;
use mcrs_minecraft_gui_screen::Backdrop;
use mcrs_minecraft_gui_screen::EscapeRule;
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::ScreenReplace;
use mcrs_minecraft_gui_screen::ShowsFigure;
use mcrs_minecraft_gui_screen::TopScreen;
use mcrs_minecraft_inventory_client::CreativeScreen;
use mcrs_minecraft_inventory_client::shows_inventory_menu;

use crate::container_screen::ContainerScreen;
use crate::creative_tab_content::CreativeTabContent;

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
        menu.try_remove::<MenuScreenMarkers>();
    }

    pub(crate) fn require_screen_entries(app: &mut App) {
        if let Err(error) = app
            .try_register_required_components_with::<CreativeScreen, ScreenEntry>(|| ScreenEntry {
                replace: ScreenReplace::All,
            })
            .and_then(|()| {
                app.try_register_required_components_with::<CreativeScreen, EscapeRule>(|| {
                    EscapeRule::Refuse
                })
            })
            .and_then(|()| app.try_register_required_components::<CreativeScreen, ShowsFigure>())
            .and_then(|()| {
                app.try_register_required_components_with::<CreativeScreen, Backdrop>(|| {
                    Backdrop::InGameGradient
                })
            })
        {
            error!("the creative inventory does not require its screen entry: {error}");
        }
    }

    pub(crate) fn on_any_menu(self) -> impl FnMut(MenuScreens) -> bool + Clone {
        move |screens: MenuScreens| screens.any(self)
    }
}

fn kind_of(creative: bool) -> MenuScreenKind {
    if creative {
        MenuScreenKind::Creative
    } else {
        MenuScreenKind::Container
    }
}

pub(crate) type MenuScreenMarkers = (ContainerScreen, CreativeScreen);

type ScreenKinds = (
    Entity,
    Has<ContainerScreen>,
    Has<CreativeScreen>,
    Has<TopScreen>,
);
type AnyKind = Or<(With<ContainerScreen>, With<CreativeScreen>)>;

#[derive(SystemParam)]
pub(crate) struct MenuScreens<'w, 's> {
    screens: Query<'w, 's, ScreenKinds, AnyKind>,
    creative_content: Option<Res<'w, CreativeTabContent>>,
}

impl MenuScreens<'_, '_> {
    pub(crate) fn shown(&self, menus: &Menus) -> Option<MenuScreenKind> {
        let (_, _, creative, _) = self.screens.get(menus.open()?).ok()?;
        Some(kind_of(creative))
    }

    pub(crate) fn on_top(&self, menus: &Menus) -> Option<MenuScreenKind> {
        let (_, _, creative, top) = self.screens.get(menus.open()?).ok()?;
        top.then(|| kind_of(creative))
    }

    pub(crate) fn clicked(&self, menus: &Menus) -> Option<MenuScreenKind> {
        match self.on_top(menus)? {
            MenuScreenKind::Creative if self.creative_content.is_some() => {
                Some(MenuScreenKind::Creative)
            }
            MenuScreenKind::Container | MenuScreenKind::Creative => Some(MenuScreenKind::Container),
        }
    }

    pub(crate) fn swaps(&self, screen: Entity) -> bool {
        matches!(self.screens.get(screen), Ok((_, true, true, _)))
    }

    fn any(&self, kind: MenuScreenKind) -> bool {
        self.screens
            .iter()
            .any(|(_, container, creative, _)| match kind {
                MenuScreenKind::Container => container,
                MenuScreenKind::Creative => creative,
            })
    }

    pub(crate) fn contains(&self, screen: Entity) -> bool {
        self.screens.contains(screen)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.screens.is_empty()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
        self.screens.iter().map(|(screen, ..)| screen)
    }
}

pub(crate) fn leave_stack_with_kind(
    remove: On<Remove<MenuScreenMarkers>>,
    screens: MenuScreens,
    mut commands: Commands,
) {
    let menu = remove.event().entity;
    if !screens.swaps(menu) {
        commands
            .entity(menu)
            .try_remove::<(ScreenEntry, ShowsFigure)>();
    }
}

pub(crate) fn lose_kind_with_entry(
    remove: On<Remove<ScreenEntry>>,
    kinds: Query<(), AnyKind>,
    mut commands: Commands,
) {
    let menu = remove.event().entity;
    if kinds.contains(menu) {
        commands
            .entity(menu)
            .try_remove::<(ContainerScreen, CreativeScreen, ShowsFigure)>();
    }
}

pub(crate) fn any_menu_screen(screens: MenuScreens) -> bool {
    !screens.is_empty()
}
