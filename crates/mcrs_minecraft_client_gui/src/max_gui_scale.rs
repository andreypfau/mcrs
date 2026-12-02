use bevy::window::Window;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::window_framebuffer;

pub(crate) fn max_gui_scale(window: &Window) -> u32 {
    GuiSize::auto_scale(window_framebuffer(window))
}
