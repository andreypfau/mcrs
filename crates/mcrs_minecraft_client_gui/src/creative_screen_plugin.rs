use bevy::ecs::system::SystemParam;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::{ButtonState, InputSystems};
use bevy::prelude::*;
use mcrs_minecraft_client_options::ClientOptions;
use mcrs_minecraft_client_world::game_mode::PermissionLevel;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_creative_content::OperatorCondition;
use mcrs_minecraft_creative_report::CreativeReport;
use mcrs_minecraft_game_mode::Abilities;
use mcrs_minecraft_gui_screen::ShowsFigure;
use mcrs_minecraft_gui_screen::TopScreen;
use mcrs_minecraft_inventory_client::CreativeScreen;
use mcrs_minecraft_item_table::ItemTable;
use mcrs_minecraft_menu_geometry::{CreativeGeometry, CreativeTabKind};
use mcrs_minecraft_network::client::ClientNetworkSystems;
use mcrs_minecraft_registries::CurrentRegistries;

use crate::click_state::InventoryClickSystems;
use crate::creative_inventory_clicks::CreativeInventoryClicksPlugin;
use crate::creative_item_tooltip::request_creative_item_tooltip;
use crate::creative_screen_draw::{
    CreativeLayer, CreativeTextTooltip, draw_creative_screen, rebuild_creative_text,
};
use crate::creative_screen_open::open_creative_screen;
use crate::creative_screen_state::{CreativeScreenState, creative_figure};
use crate::creative_stitch_requests::creative_stitch_requests;
use crate::creative_tab_content::CreativeInputs;
use crate::creative_tab_content::CreativeTabContent;
use crate::draw_gate::slot_view_changed;
use crate::figure_points::placed_at;
use crate::loaded_creative_report::LoadedCreativeReport;
use crate::menu_input;
use mcrs_minecraft_font::ClientLanguage;
use mcrs_minecraft_gui_atlas::StitchRequests;
use mcrs_minecraft_gui_primitives::point;
use mcrs_minecraft_gui_scene::GuiPhase;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::layer_stale;
use mcrs_minecraft_gui_scene::spawn_layer;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CreativeContentSystems;

pub struct CreativeScreenPlugin;

impl Plugin for CreativeScreenPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut()
            .get_resource_or_init::<StitchRequests>()
            .extend(creative_stitch_requests());
        app.add_plugins(CreativeInventoryClicksPlugin)
            .insert_resource(LoadedCreativeReport::embedded())
            .init_resource::<CreativeTabContent>()
            .init_resource::<CreativeScreenState>()
            .init_resource::<CreativeTextTooltip>()
            .add_observer(open_creative_screen)
            .add_systems(
                PreUpdate,
                capture_search_keys
                    .after(InputSystems)
                    .run_if(resource_exists::<ButtonInput<KeyCode>>)
                    .run_if(any_with_component::<CreativeScreen>),
            )
            .add_systems(
                Update,
                (
                    rebuild_creative_content.run_if(creative_inputs_changed),
                    follow_creative_content
                        .run_if(resource_changed::<CreativeTabContent>)
                        .run_if(any_with_component::<CreativeScreen>),
                )
                    .chain()
                    .in_set(CreativeContentSystems)
                    .after(ClientNetworkSystems::Receive),
            )
            .configure_sets(Update, CreativeContentSystems.before(InventoryClickSystems))
            .add_systems(
                PostUpdate,
                place_creative_figure.before(GuiPhase::Draw).run_if(
                    resource_exists::<GuiSize>.and_then(
                        any_match_filter::<Added<CreativeScreen>>
                            .or_else(resource_changed::<CreativeScreenState>)
                            .or_else(resource_changed::<GuiSize>),
                    ),
                ),
            )
            .add_systems(
                PostUpdate,
                (
                    rebuild_creative_text
                        .before(draw_creative_screen)
                        .run_if(resource_exists_and_changed::<ClientLanguage>),
                    draw_creative_screen,
                    request_creative_item_tooltip
                        .after(draw_creative_screen)
                        .run_if(resource_exists::<ItemTable>)
                        .run_if(any_with_component::<CreativeScreen>),
                )
                    .chain()
                    .in_set(GuiPhase::Draw)
                    .run_if(
                        layer_stale::<CreativeLayer>()
                            .or_else(any_match_filter::<Added<CreativeScreen>>)
                            .or_else(any_component_removed::<CreativeScreen>)
                            .or_else(any_match_filter::<Added<TopScreen>>)
                            .or_else(any_component_removed::<TopScreen>)
                            .or_else(any_match_filter::<Changed<ShowsFigure>>)
                            .or_else(resource_changed::<CreativeScreenState>)
                            .or_else(resource_changed::<CreativeTabContent>)
                            .or_else(resource_changed::<CreativeTextTooltip>)
                            .or_else(slot_view_changed()),
                    ),
            )
            .add_systems(Startup, spawn_layer::<CreativeLayer>);
    }
}

#[derive(SystemParam)]
struct CreativeSession<'w, 's> {
    registries: Option<Res<'w, CurrentRegistries>>,
    items: Option<Res<'w, ItemTable>>,
    language: Option<Res<'w, ClientLanguage>>,
    options: Option<Res<'w, ClientOptions>>,
    player:
        Query<'w, 's, (Option<&'static Abilities>, Option<&'static PermissionLevel>), With<Player>>,
}

impl CreativeSession<'_, '_> {
    fn operator(&self) -> OperatorCondition {
        let Ok((abilities, permission)) = self.player.single() else {
            return OperatorCondition::NotMet;
        };
        let creative = abilities.is_some_and(|abilities| abilities.instant_build);
        let gamemaster = permission.is_some_and(|level| *level >= PermissionLevel::GAMEMASTERS);
        let tab_on = self
            .options
            .as_ref()
            .is_some_and(|options| options.operator_items_tab);
        if creative && gamemaster && tab_on {
            OperatorCondition::Met
        } else {
            OperatorCondition::NotMet
        }
    }

    fn inputs_changed(&self, shown_operator: OperatorCondition) -> bool {
        let (Some(registries), Some(items)) = (&self.registries, &self.items) else {
            return false;
        };
        registries.is_changed()
            || items.is_changed()
            || self
                .language
                .as_ref()
                .is_some_and(|language| language.is_changed())
            || self.operator() != shown_operator
    }

    fn build(&self, report: Option<&CreativeReport>) -> Option<CreativeTabContent> {
        let (Some(registries), Some(items)) = (&self.registries, &self.items) else {
            return None;
        };
        Some(CreativeTabContent::build(CreativeInputs {
            report,
            registries,
            items,
            language: self.language.as_deref(),
            operator: self.operator(),
        }))
    }
}

#[cfg_attr(mcrs_lint, mcrs::event_condition)]
fn creative_inputs_changed(session: CreativeSession, content: Res<CreativeTabContent>) -> bool {
    session.inputs_changed(content.operator())
}

fn rebuild_creative_content(
    session: CreativeSession,
    report: Res<LoadedCreativeReport>,
    mut content: ResMut<CreativeTabContent>,
) {
    if let Some(built) = session.build(report.0.as_ref()) {
        *content = built;
    }
}

pub(crate) fn place_creative_figure(
    size: Res<GuiSize>,
    state: Res<CreativeScreenState>,
    mut screens: Query<&mut ShowsFigure, With<CreativeScreen>>,
) {
    let origin = point(CreativeGeometry::window(size.width, size.height));
    let placement =
        creative_figure(state.selected_tab().kind).map(|placement| placed_at(placement, origin));
    for mut figure in &mut screens {
        figure.set_if_neq(ShowsFigure(placement));
    }
}

fn capture_search_keys(
    screen: Res<CreativeScreenState>,
    mut keyboard: MessageReader<KeyboardInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    if screen.selected_tab().kind != CreativeTabKind::Search {
        keyboard.clear();
        return;
    }
    for key in keyboard.read() {
        if key.state == ButtonState::Pressed {
            menu_input::capture_key(&mut keys, key.key_code);
        }
    }
}

fn follow_creative_content(
    content: Res<CreativeTabContent>,
    mut screen: ResMut<CreativeScreenState>,
) {
    screen.content_changed(&content);
}
