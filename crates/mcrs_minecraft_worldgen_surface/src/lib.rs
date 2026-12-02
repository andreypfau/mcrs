#[rustfmt::skip]
pub mod material_condition_keys;
#[rustfmt::skip]
pub mod material_condition_type_keys;
#[rustfmt::skip]
pub mod material_rule_keys;
#[rustfmt::skip]
pub mod material_rule_type_keys;
#[rustfmt::skip]
pub mod registry_keys;
pub mod compile;
pub mod eval;
mod noise_band;
#[cfg(test)]
mod oracle;
pub mod proto;
mod residual;
mod settled_state;
mod vein_grid;

pub use compile::{MaterialInputs, SurfaceNoise};
pub use eval::{MaterialEval, MaterialScratch, NO_WATER};
pub use proto::{MaterialConditionHolder, MaterialRuleHolder};
pub use settled_state::SettledState;

mcrs_minecraft_registries::resolve_as_is!(
    crate::proto::MaterialRuleHolder,
    crate::proto::MaterialConditionHolder
);
