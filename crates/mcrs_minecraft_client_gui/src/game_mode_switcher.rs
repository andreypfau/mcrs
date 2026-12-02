use bevy::math::IVec2;
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};
use mcrs_minecraft_game_mode::{GameMode, PlayerGameMode, PreviousGameMode};
use mcrs_minecraft_item_component::Count;
use mcrs_minecraft_item_component::Kind;
use mcrs_minecraft_item_icon::Overlays;
use mcrs_minecraft_item_key::item_keys::Item;
use mcrs_minecraft_item_stack::ItemStack;
use mcrs_minecraft_item_stack::NameLookup;
use mcrs_minecraft_item_stack::NameTable;
use mcrs_minecraft_item_table::ItemTable;
use mcrs_minecraft_network::client::{ClientConnection, ClientNetworkSystems};
use mcrs_minecraft_protocol::WritePacket;
use mcrs_minecraft_protocol_game::serverbound::ServerboundChangeGameMode;
use mcrs_minecraft_protocol_game::text::{Color, IntoText, Text};

use crate::cursor_grab::grab;
use mcrs_minecraft_client_world::chat::ChatMessage;
use mcrs_minecraft_client_world::game_mode::PermissionLevel;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_client_world::screen::Screen;
use mcrs_minecraft_font::{ClientLanguage, Font, Span};
use mcrs_minecraft_gui_primitives::ItemIcons;
use mcrs_minecraft_gui_primitives::draw_centered_text;
use mcrs_minecraft_gui_primitives::item_icons_changed;
use mcrs_minecraft_gui_scene::GuiBand;
use mcrs_minecraft_gui_scene::GuiLayer;
use mcrs_minecraft_gui_scene::GuiPhase;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::QuadSink;
use mcrs_minecraft_gui_scene::layer_stale;
use mcrs_minecraft_gui_scene::sprite;
use mcrs_minecraft_gui_scene::{DebugModifier, DebugOverlayToggle};
use mcrs_minecraft_gui_screen::Backdrop;
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::ScreenStack;
use mcrs_minecraft_gui_screen::TopScreen;
use mcrs_minecraft_gui_screen::close_top_screen;
use mcrs_minecraft_gui_screen::despawn_without_entry;

const MODIFIER: KeyCode = KeyCode::F3;
const SWITCH: KeyCode = KeyCode::F4;
const SWITCH_KEY_NAME: &str = "key.keyboard.f4";

const ICONS: [GameMode; 4] = [
    GameMode::Creative,
    GameMode::Survival,
    GameMode::Adventure,
    GameMode::Spectator,
];
const ICON_ITEMS: [Item; ICONS.len()] = [
    Item::GrassBlock,
    Item::IronSword,
    Item::BuriedTreasureMap,
    Item::EnderEye,
];
const SLOT_SIZE: i32 = 26;
const ICON_INSET: i32 = 5;
const SLOT_AREA_PADDED: i32 = 31;
const ALL_SLOTS_WIDTH: i32 = ICONS.len() as i32 * SLOT_AREA_PADDED - 5;
const WHITE: u32 = 0xFFFF_FFFF;
const AQUA: u32 = 0xFF55_FFFF;

pub fn next(mode: GameMode) -> GameMode {
    let at = ICONS.iter().position(|&icon| icon == mode).unwrap_or(0);
    ICONS.get((at + 1) % ICONS.len()).copied().unwrap_or(mode)
}

pub fn default_selected(current: GameMode, previous: Option<GameMode>) -> GameMode {
    previous.unwrap_or(if current == GameMode::Creative {
        GameMode::Survival
    } else {
        GameMode::Creative
    })
}

pub fn open_on(
    mode: Option<(&PlayerGameMode, &PreviousGameMode)>,
    permission: Option<&PermissionLevel>,
) -> Option<GameMode> {
    let (current, previous) = mode?;
    (*permission? >= PermissionLevel::GAMEMASTERS).then(|| default_selected(current.0, previous.0))
}

pub fn mode_to_send(
    selected: GameMode,
    mode: Option<&PlayerGameMode>,
    permission: Option<&PermissionLevel>,
) -> Option<GameMode> {
    let mode = mode?;
    (selected != mode.0 && *permission? >= PermissionLevel::GAMEMASTERS).then_some(selected)
}

fn debug_feedback(key: &'static str) -> Text {
    Text::text("")
        .add_child(
            Text::translate("debug.prefix", vec![])
                .color(Color::YELLOW)
                .bold(),
        )
        .add_child(" ".into_text())
        .add_child(Text::translate(key, vec![]))
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[require(
    ScreenEntry,
    Backdrop = Backdrop::None,
    GuiLayer = GuiLayer::new(GuiBand::Screen, 5)
)]
pub struct GameModeSwitcher(pub GameMode);

pub struct GameModeSwitcherPlugin;

impl Plugin for GameModeSwitcherPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ChatMessage>()
            .init_resource::<SwitcherText>()
            .add_observer(despawn_without_entry::<GameModeSwitcher>)
            .add_systems(
                Update,
                switch_game_mode
                    .after(ClientNetworkSystems::Receive)
                    .before(ClientNetworkSystems::Flush)
                    .before(DebugOverlayToggle)
                    .before(close_top_screen),
            )
            .add_systems(
                PostUpdate,
                (
                    close_under_another_screen.before(GuiPhase::Draw).run_if(
                        any_with_component::<GameModeSwitcher>
                            .and_then(not(resource_equals(Screen::None))),
                    ),
                    (
                        rebuild_switcher_text
                            .before(draw)
                            .run_if(resource_exists_and_changed::<ClientLanguage>),
                        draw,
                    )
                        .chain()
                        .in_set(GuiPhase::Draw)
                        .run_if(
                            layer_stale::<GameModeSwitcher>()
                                .or_else(any_match_filter::<Changed<GameModeSwitcher>>)
                                .or_else(any_match_filter::<Added<TopScreen>>)
                                .or_else(resource_exists_and_changed::<ClientLanguage>)
                                .or_else(item_icons_changed())
                                .or_else(resource_changed::<SwitcherText>),
                        ),
                ),
            );
    }
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "builds the debug feedback text only on the key press that cannot open the switcher"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(5))]
fn switch_game_mode(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<Screen>,
    stack: Res<ScreenStack>,
    mut modifier: ResMut<DebugModifier>,
    player: Query<
        (
            Option<(&PlayerGameMode, &PreviousGameMode)>,
            Option<&PermissionLevel>,
        ),
        With<Player>,
    >,
    mut switchers: Query<(Entity, &mut GameModeSwitcher)>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    connection: Option<Single<&mut ClientConnection>>,
    mut chat: MessageWriter<ChatMessage>,
    mut commands: Commands,
) {
    let Ok((mode, permission)) = player.single() else {
        return;
    };
    if let Ok((entity, mut switcher)) = switchers.single_mut() {
        let selected = switcher.0;
        if keys.just_released(MODIFIER) {
            if let Some(send) = mode_to_send(selected, mode.map(|(current, _)| current), permission)
                && let Some(mut connection) = connection
            {
                connection.write_packet(&ServerboundChangeGameMode { mode: send });
            }
            commands.entity(entity).try_despawn();
            grab(&mut cursor, true);
        } else if keys.just_pressed(KeyCode::Escape) {
            grab(&mut cursor, true);
        } else if keys.just_pressed(SWITCH) {
            switcher.set_if_neq(GameModeSwitcher(next(selected)));
        }
        return;
    }
    if *screen != Screen::None
        || !stack.is_empty()
        || !keys.pressed(MODIFIER)
        || !keys.just_pressed(SWITCH)
        || mode.is_none()
    {
        return;
    }
    modifier.set_if_neq(DebugModifier { used: true });
    match open_on(mode, permission) {
        Some(selected) => {
            commands.spawn(GameModeSwitcher(selected));
            grab(&mut cursor, false);
        }
        None => {
            chat.write(ChatMessage::system(debug_feedback("debug.gamemodes.error")));
        }
    }
}

fn close_under_another_screen(
    switchers: Query<Entity, With<GameModeSwitcher>>,
    mut commands: Commands,
) {
    for switcher in &switchers {
        commands.entity(switcher).try_despawn();
    }
}

type IconStacks = [Option<ItemStack>; ICONS.len()];

fn icon_stacks(table: &ItemTable) -> IconStacks {
    ICON_ITEMS.map(|item| {
        let id = table.id(NameTable::Item, item.location())?;
        Some(ItemStack::new(Kind(id), Count::new(1)?))
    })
}

pub fn draw(
    font: Option<Res<Font>>,
    language: Option<Res<ClientLanguage>>,
    table: Option<Res<ItemTable>>,
    icons: ItemIcons,
    mut stacks: Local<IconStacks>,
    text: Res<SwitcherText>,
    size: Res<GuiSize>,
    mut switchers: Query<(&GameModeSwitcher, &mut GuiLayer)>,
) {
    if let Some(table) = table.filter(DetectChanges::is_changed) {
        *stacks = icon_stacks(&table);
    }
    for (switcher, mut layer) in &mut switchers {
        layer.redraw();
        if let (Some(font), Some(_)) = (font.as_deref(), language.as_deref()) {
            draw_switcher(&mut layer, *size, switcher.0, font, &text, &icons, &stacks);
        }
    }
}

#[derive(Resource, Default)]
pub struct SwitcherText {
    names: Vec<(GameMode, Vec<Span>)>,
    hint: Vec<Span>,
}

pub fn rebuild_switcher_text(language: Res<ClientLanguage>, mut text: ResMut<SwitcherText>) {
    text.names.clear();
    for mode in ICONS {
        let name = vec![Span::new(language.get(mode.translation_key()), WHITE)];
        text.names.push((mode, name));
    }
    let key = vec![Span::new(language.get(SWITCH_KEY_NAME), AQUA)];
    let hint = language.translate("debug.gamemodes.select_next", WHITE, &[key]);
    text.map_unchanged(|text| &mut text.hint).set_if_neq(hint);
}

fn draw_switcher(
    layer: &mut GuiLayer,
    size: GuiSize,
    selected: GameMode,
    font: &Font,
    text: &SwitcherText,
    icons: &ItemIcons,
    stacks: &IconStacks,
) {
    let (cx, cy) = (size.width / 2, size.height / 2);
    let mut out = layer.redraw();
    out.push(sprite(
        IVec2::new(cx - 62, cy - SLOT_AREA_PADDED - 27),
        IVec2::new(125, 75),
        "container/gamemode_switcher",
    ));
    let name = text
        .names
        .iter()
        .find(|(mode, _)| *mode == selected)
        .map_or(&[][..], |(_, name)| name.as_slice());
    draw_centered_text(font, cx, cy - SLOT_AREA_PADDED - 20, name, &mut out);
    draw_centered_text(font, cx, cy + 5, &text.hint, &mut out);
    for (index, (&mode, stack)) in ICONS.iter().zip(stacks).enumerate() {
        let at = IVec2::new(
            cx - ALL_SLOTS_WIDTH / 2 + index as i32 * SLOT_AREA_PADDED,
            cy - SLOT_AREA_PADDED,
        );
        layer.push(sprite(
            at,
            IVec2::splat(SLOT_SIZE),
            "gamemode_switcher/slot",
        ));
        if mode == selected {
            layer.push(sprite(
                at,
                IVec2::splat(SLOT_SIZE),
                "gamemode_switcher/selection",
            ));
        }
        if let Some(stack) = stack {
            icons.draw_stack(layer, at + ICON_INSET, stack, Overlays::None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toggle_overlay::toggle_overlay;
    use bevy::input::common_conditions::input_just_released;
    use bevy::window::CursorGrabMode;
    use mcrs_minecraft_gui_scene::DebugOverlay;
    use mcrs_minecraft_gui_screen::GuiScreenPlugin;

    fn key_app(permission: u8) -> App {
        let mut app = App::new();
        app.add_plugins(GuiScreenPlugin)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Screen>()
            .init_resource::<DebugModifier>()
            .init_resource::<DebugOverlay>()
            .add_message::<ChatMessage>()
            .add_systems(
                Update,
                (
                    switch_game_mode,
                    toggle_overlay
                        .run_if(input_just_released(KeyCode::F3))
                        .in_set(DebugOverlayToggle),
                )
                    .chain(),
            );
        app.world_mut().spawn((
            Player,
            PlayerGameMode(GameMode::Survival),
            PreviousGameMode(None),
            PermissionLevel(permission),
        ));
        app.world_mut().spawn((
            PrimaryWindow,
            CursorOptions {
                grab_mode: CursorGrabMode::Locked,
                ..default()
            },
        ));
        app
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }

    fn release(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }

    fn selected(app: &mut App) -> Option<GameMode> {
        let world = app.world_mut();
        let mut switchers = world.query::<&GameModeSwitcher>();
        switchers.iter(world).next().map(|switcher| switcher.0)
    }

    fn overlay(app: &App) -> bool {
        **app.world().resource::<DebugOverlay>()
    }

    #[test]
    fn f3_alone_toggles_the_overlay_on_release() {
        let mut app = key_app(0);
        press(&mut app, KeyCode::F3);
        assert!(!overlay(&app));
        release(&mut app, KeyCode::F3);
        assert!(overlay(&app));
    }

    #[test]
    fn f3_f4_cycles_the_switcher_and_leaves_the_overlay_alone() {
        let mut app = key_app(2);
        press(&mut app, KeyCode::F3);
        press(&mut app, KeyCode::F4);
        assert_eq!(selected(&mut app), Some(GameMode::Creative));
        release(&mut app, KeyCode::F4);
        press(&mut app, KeyCode::F4);
        assert_eq!(selected(&mut app), Some(GameMode::Survival));
        release(&mut app, KeyCode::F3);
        assert_eq!(selected(&mut app), None);
        assert!(app.world().resource::<ScreenStack>().is_empty());
        assert!(!overlay(&app));

        press(&mut app, KeyCode::F3);
        release(&mut app, KeyCode::F3);
        assert!(overlay(&app));
    }

    #[test]
    fn without_permission_f3_f4_reports_instead_of_opening() {
        let mut app = key_app(1);
        press(&mut app, KeyCode::F3);
        press(&mut app, KeyCode::F4);
        release(&mut app, KeyCode::F3);
        assert_eq!(selected(&mut app), None);
        assert!(!overlay(&app));
        assert!(!app.world().resource::<Messages<ChatMessage>>().is_empty());
    }

    mod jar {

        use mcrs_minecraft_item_icon::{IconSources, StackOverlay, resolve};
        use mcrs_minecraft_item_stack::StackWithTable;
        use mcrs_minecraft_model::item_model_asset::DisplayContext;
        use mcrs_minecraft_model::item_model_context::ItemModelContext;
        use mcrs_minecraft_model::resource_set::ResourceSet;
        use mcrs_minecraft_resource::ResourceLocation;

        use super::*;
        use crate::menu_test_app::insert_gui_assets;
        use mcrs_minecraft_gui_primitives::gui_test_assets::{MODELS, TABLE};
        use mcrs_minecraft_gui_scene::GuiQuad;
        use mcrs_minecraft_gui_scene::GuiSize;
        use mcrs_minecraft_gui_scene::SceneIcon;

        fn expected_icon(name: &str) -> SceneIcon {
            let location = ResourceLocation::read(name).unwrap();
            let kind = Kind(TABLE.id(NameTable::Item, location).unwrap());
            let stack = ItemStack::new(kind, Count::new(1).unwrap());
            let view = StackWithTable::new(&stack, &*TABLE);
            let sources = IconSources {
                models: &MODELS,
                registries: None,
            };
            SceneIcon {
                icon: resolve(view, &sources, &ItemModelContext::new(DisplayContext::Gui)),
                overlay: StackOverlay {
                    count: 1,
                    durability: None,
                },
                overlays: Overlays::None,
            }
        }

        #[test]
        fn the_switcher_draws_the_icon_stack_of_each_entry_over_its_slot() {
            let mut app = App::new();
            insert_gui_assets(app.world_mut());
            app.insert_resource(GuiSize {
                width: 427,
                height: 240,
                scale: 1,
            })
            .insert_resource(ClientLanguage::load(ResourceSet::corpus().files()).unwrap())
            .insert_resource(*TABLE)
            .insert_resource(MODELS.clone())
            .init_resource::<SwitcherText>()
            .add_systems(
                Update,
                (
                    rebuild_switcher_text.run_if(resource_exists_and_changed::<ClientLanguage>),
                    draw,
                )
                    .chain(),
            );
            app.world_mut().spawn(GameModeSwitcher(GameMode::Survival));
            app.update();

            let world = app.world_mut();
            let layer = world.query::<&GuiLayer>().single(world).unwrap();
            let items = [
                "minecraft:grass_block",
                "minecraft:iron_sword",
                "minecraft:buried_treasure_map",
                "minecraft:ender_eye",
            ];
            assert_eq!(layer.icons(), items.map(expected_icon));
            let slot = |x: i32, region| sprite(IVec2::new(x, 89), IVec2::splat(26), region);
            let icon = |x: i32, index| GuiQuad::Icon {
                origin: IVec2::new(x + 5, 94),
                index,
            };
            let drawn: Vec<GuiQuad> = layer
                .quads()
                .iter()
                .copied()
                .filter(|quad| match quad {
                    GuiQuad::Sprite { region, .. } => region.starts_with("gamemode_switcher/"),
                    GuiQuad::Icon { .. } => true,
                    _ => false,
                })
                .collect();
            assert_eq!(
                drawn,
                [
                    slot(154, "gamemode_switcher/slot"),
                    icon(154, 0),
                    slot(185, "gamemode_switcher/slot"),
                    slot(185, "gamemode_switcher/selection"),
                    icon(185, 1),
                    slot(216, "gamemode_switcher/slot"),
                    icon(216, 2),
                    slot(247, "gamemode_switcher/slot"),
                    icon(247, 3),
                ]
            );
        }
    }

    fn mode(current: GameMode, previous: Option<GameMode>) -> (PlayerGameMode, PreviousGameMode) {
        (PlayerGameMode(current), PreviousGameMode(previous))
    }

    #[test]
    fn the_switcher_opens_on_the_previous_mode() {
        assert_eq!(
            default_selected(GameMode::Survival, Some(GameMode::Spectator)),
            GameMode::Spectator
        );
        assert_eq!(
            default_selected(GameMode::Creative, None),
            GameMode::Survival
        );
        assert_eq!(
            default_selected(GameMode::Survival, None),
            GameMode::Creative
        );
        assert_eq!(
            default_selected(GameMode::Spectator, None),
            GameMode::Creative
        );
    }

    #[test]
    fn opening_needs_a_joined_game_master() {
        let survival = mode(GameMode::Survival, None);
        assert_eq!(open_on(None, Some(&PermissionLevel(4))), None);
        assert_eq!(open_on(Some((&survival.0, &survival.1)), None), None);
        assert_eq!(
            open_on(Some((&survival.0, &survival.1)), Some(&PermissionLevel(1))),
            None
        );
        assert_eq!(
            open_on(
                Some((&survival.0, &survival.1)),
                Some(&PermissionLevel::GAMEMASTERS)
            ),
            Some(GameMode::Creative)
        );
        assert_eq!(
            open_on(Some((&survival.0, &survival.1)), Some(&PermissionLevel(4))),
            Some(GameMode::Creative)
        );
    }

    #[test]
    fn releasing_sends_only_a_different_mode() {
        let creative = mode(GameMode::Creative, Some(GameMode::Survival));
        let op = PermissionLevel::GAMEMASTERS;
        assert_eq!(
            mode_to_send(GameMode::Creative, Some(&creative.0), Some(&op)),
            None
        );
        assert_eq!(
            mode_to_send(GameMode::Spectator, Some(&creative.0), Some(&op)),
            Some(GameMode::Spectator)
        );
        assert_eq!(
            mode_to_send(
                GameMode::Spectator,
                Some(&creative.0),
                Some(&PermissionLevel(1))
            ),
            None
        );
    }
}
