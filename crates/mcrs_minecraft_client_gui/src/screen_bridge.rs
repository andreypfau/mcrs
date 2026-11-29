use bevy::prelude::*;
use mcrs_minecraft_client_widget::WidgetKind;
use mcrs_minecraft_client_world::screen::Screen;
use mcrs_minecraft_gui_screen::Backdrop;
use mcrs_minecraft_gui_screen::BackdropInset;
use mcrs_minecraft_gui_screen::EscapeRule;
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::ScreenReplace;

use crate::menu::Menu;

const ERROR_GRADIENT_TOP: u32 = 0xFF40_2020;
const ERROR_GRADIENT_BOTTOM: u32 = 0xFF50_1010;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[require(
    ScreenEntry = ScreenEntry { replace: ScreenReplace::All },
    EscapeRule = EscapeRule::Refuse
)]
pub(crate) struct ScreenBridge;

pub(crate) fn close_screen_bridge(
    bridge: Single<Entity, With<ScreenBridge>>,
    mut commands: Commands,
) {
    commands.entity(*bridge).try_despawn();
}

fn bridge_backdrop(screen: Screen) -> Backdrop {
    match screen {
        Screen::Title => Backdrop::Panorama,
        Screen::Message(_) | Screen::LevelLoading => Backdrop::PanoramaOverWorld,
        Screen::WorldListError => Backdrop::Gradient {
            top: ERROR_GRADIENT_TOP,
            bottom: ERROR_GRADIENT_BOTTOM,
        },
        Screen::None
        | Screen::Pause
        | Screen::Death
        | Screen::Options
        | Screen::VideoSettings
        | Screen::AccessibilitySettings(_)
        | Screen::Controls(_)
        | Screen::MouseSettings(_)
        | Screen::SelectWorld
        | Screen::DeleteWorldConfirmation
        | Screen::CreateWorld(_)
        | Screen::Disconnected => Backdrop::Default,
    }
}

fn tab_bar_bottom(menu: &Menu) -> Option<BackdropInset> {
    let bar = menu
        .widgets
        .iter()
        .find(|widget| widget.visible && matches!(widget.kind(), WidgetKind::TabBar(_)))?;
    let rect = bar.rect();
    Some(BackdropInset(rect.y.saturating_add(rect.height)))
}

pub(crate) fn project_bridge_backdrop(
    screen: Res<Screen>,
    bridge: Single<
        (Entity, &mut Backdrop, Option<&Menu>, Option<&BackdropInset>),
        With<ScreenBridge>,
    >,
    mut commands: Commands,
) {
    let (entity, mut backdrop, menu, inset) = bridge.into_inner();
    backdrop.set_if_neq(bridge_backdrop(*screen));
    let next = menu.and_then(tab_bar_bottom);
    if inset == next.as_ref() {
        return;
    }
    match next {
        Some(next) => commands.entity(entity).try_insert(next),
        None => commands.entity(entity).try_remove::<BackdropInset>(),
    };
}

#[cfg(test)]
mod tests {
    mod jar {
        use mcrs_minecraft_client_world::screen::CreateWorldParent;
        use mcrs_minecraft_client_world::world_list::WorldTypes;

        use super::super::*;
        use crate::menu_test_app::{advance, title_app, world_types};

        fn bridge_backdrop_of(app: &mut App) -> (Backdrop, Option<BackdropInset>) {
            let world = app.world_mut();
            world
                .query_filtered::<(&Backdrop, Option<&BackdropInset>), With<ScreenBridge>>()
                .single(world)
                .map(|(backdrop, inset)| (*backdrop, inset.copied()))
                .unwrap()
        }

        #[test]
        fn the_bridge_starts_its_background_below_the_tab_bar_of_the_create_world_screen() {
            let mut app = title_app();
            app.insert_resource(WorldTypes::Ready(world_types()));
            let mut seen = Vec::new();
            for screen in [Screen::CreateWorld(CreateWorldParent::Title), Screen::Title] {
                *app.world_mut().resource_mut::<Screen>() = screen;
                advance(&mut app, 0);
                seen.push(bridge_backdrop_of(&mut app));
            }
            assert_eq!(
                seen,
                [
                    (Backdrop::Default, Some(BackdropInset(24))),
                    (Backdrop::Panorama, None),
                ]
            );
        }
    }
}
