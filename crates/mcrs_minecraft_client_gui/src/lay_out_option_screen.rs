use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::time::Real;
use bevy::window::PrimaryWindow;
use mcrs_minecraft_client_options::ClientOptions;
use mcrs_minecraft_client_widget::{GuiExtent, GuiInput, WidgetEvent};

use crate::max_gui_scale::max_gui_scale;
use crate::menu::Menu;
use crate::option_screen::{OptionLayout, OptionScreen};
use mcrs_minecraft_font::{ClientLanguage, Font};
use mcrs_minecraft_gui_scene::GuiPointer;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::gui_clock;
use mcrs_minecraft_gui_screen::ScreenStack;

#[derive(SystemParam)]
pub(crate) struct OptionSource<'w, 's> {
    size: Res<'w, GuiSize>,
    pointer: Res<'w, GuiPointer>,
    options: Res<'w, ClientOptions>,
    language: Res<'w, ClientLanguage>,
    font: Res<'w, Font>,
    time: Res<'w, Time<Real>>,
    window: Single<'w, 's, &'static Window, With<PrimaryWindow>>,
}

impl OptionSource<'_, '_> {
    fn layout(&self) -> OptionLayout<'_> {
        OptionLayout {
            language: &self.language,
            font: &self.font,
            options: &self.options,
            max_gui_scale: max_gui_scale(&self.window),
        }
    }

    fn pointer_input(&self) -> GuiInput {
        GuiInput::new(self.pointer.point())
    }

    fn now(&self) -> u64 {
        gui_clock(&self.time)
    }

    fn extent(&self) -> GuiExtent {
        GuiExtent::new(self.size.width, self.size.height)
    }

    fn rearranges(&self, menu: &Menu, extent: GuiExtent) -> bool {
        menu.widgets.screen() != extent || self.options.is_changed() || self.language.is_changed()
    }
}

fn opener_input(stack: &ScreenStack, menus: &Query<&mut Menu>, screen: Entity) -> Option<GuiInput> {
    let below = stack.index_of(screen)?.checked_sub(1)?;
    let opener = stack.iter().nth(below)?;
    menus.get(opener).ok().map(|menu| menu.widgets.input())
}

pub(crate) fn lay_out_option_screen<K: OptionScreen>(
    screens: Query<Entity, With<K>>,
    mut menus: Query<&mut Menu>,
    stack: Res<ScreenStack>,
    source: OptionSource,
    mut commands: Commands,
    mut events: Local<Vec<WidgetEvent>>,
) {
    let extent = source.extent();
    let layout = source.layout();
    for screen in &screens {
        if let Ok(mut menu) = menus.get_mut(screen) {
            if !source.rearranges(&menu, extent) {
                continue;
            }
            if let Some(built) = K::menu(layout, extent, menu.widgets.input()) {
                menu.rearrange(built);
            }
            continue;
        }
        let input = opener_input(&stack, &menus, screen).unwrap_or_else(|| source.pointer_input());
        let Some(mut built) = K::menu(layout, extent, input) else {
            continue;
        };
        built.widgets.focus_initial(None, source.now(), &mut events);
        events.clear();
        commands.entity(screen).try_insert(built);
    }
}
