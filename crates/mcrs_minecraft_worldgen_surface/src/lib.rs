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

pub use compile::{MaterialInputs, SurfaceNoise};
pub use eval::{MaterialEval, MaterialScratch, NO_WATER, SettledState};
pub use proto::{MaterialConditionHolder, MaterialRuleHolder};

mcrs_minecraft_registries::resolve_as_is!(
    crate::proto::MaterialRuleHolder,
    crate::proto::MaterialConditionHolder
);
