use bevy::ecs::system::SystemParam;
use bevy::math::IVec2;
use bevy::prelude::*;
use mcrs_minecraft_item_component::ItemStack;
use mcrs_minecraft_item_icon::{IconMeshes, IconSources, ItemIcon, Overlays, StackOverlay};
use mcrs_minecraft_item_table::ItemTable;
use mcrs_minecraft_model::item_model_bake::ItemModels;
use mcrs_minecraft_model::stack_view::StackView;
use mcrs_minecraft_registries::CurrentRegistries;

use crate::slot_icon::SlotIcon;
use mcrs_minecraft_gui_scene::GuiLayer;
use mcrs_minecraft_gui_scene::SceneIcon;

#[derive(SystemParam)]
pub struct ItemIcons<'w> {
    models: Option<Res<'w, ItemModels>>,
    table: Option<Res<'w, ItemTable>>,
    registries: Option<Res<'w, CurrentRegistries>>,
    meshes: Option<Res<'w, IconMeshes>>,
}

impl ItemIcons<'_> {
    pub fn draw_stack(
        &self,
        layer: &mut GuiLayer,
        origin: IVec2,
        stack: &ItemStack,
        overlays: Overlays,
    ) {
        let (Some(models), Some(table)) = (self.models.as_deref(), self.table.as_deref()) else {
            return;
        };
        let view = StackView::new(stack, table);
        let sources = IconSources {
            models,
            registries: self.registries.as_deref().map(|registries| &**registries),
        };
        let SlotIcon { icon, overlay } = SlotIcon::of(view, &sources);
        Self::draw_icon(layer, origin, icon, overlay, overlays);
    }

    pub fn draw_icon(
        layer: &mut GuiLayer,
        origin: IVec2,
        icon: ItemIcon,
        overlay: StackOverlay,
        overlays: Overlays,
    ) {
        layer.push_icon(
            origin,
            SceneIcon {
                icon,
                overlay,
                overlays,
            },
        );
    }

    pub fn meshes(&self) -> Option<&IconMeshes> {
        self.meshes.as_deref()
    }
}

pub fn build_icon_meshes(models: Res<ItemModels>, mut commands: Commands) {
    commands.insert_resource(IconMeshes::build(&models));
}

pub fn item_icons_changed() -> impl SystemCondition<()> {
    resource_exists_and_changed::<ItemTable>
        .or_else(resource_exists_and_changed::<CurrentRegistries>)
        .or_else(resource_exists_and_changed::<ItemModels>)
        .or_else(resource_exists_and_changed::<IconMeshes>)
}
