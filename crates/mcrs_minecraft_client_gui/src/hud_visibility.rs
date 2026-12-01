use bevy::input::common_conditions::input_just_pressed;
use bevy::prelude::*;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HudVisibility {
    #[default]
    Shown,
    Hidden,
}

impl HudVisibility {
    fn toggle(&mut self) {
        *self = match self {
            Self::Shown => Self::Hidden,
            Self::Hidden => Self::Shown,
        };
    }
}

pub struct HudVisibilityPlugin;

impl Plugin for HudVisibilityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HudVisibility>()
            .add_systems(Update, toggle_hud.run_if(input_just_pressed(KeyCode::F1)));
    }
}

pub(crate) fn hud_hidden(hud: Option<&HudVisibility>) -> bool {
    hud == Some(&HudVisibility::Hidden)
}

fn toggle_hud(mut hud: ResMut<HudVisibility>) {
    hud.toggle();
}
