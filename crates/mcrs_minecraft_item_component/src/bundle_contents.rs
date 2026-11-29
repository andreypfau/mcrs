use alloc::vec::Vec;

use crate::ItemTemplate;

#[derive(Clone, Debug, Default, PartialEq, Hash)]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
pub struct BundleContents(pub Vec<ItemTemplate>);
