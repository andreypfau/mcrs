#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "a test reports a failure by panicking"
)]
#![expect(
    clippy::disallowed_macros,
    clippy::disallowed_types,
    reason = "test input is written as JSON"
)]

mod aquifer;
mod climate_fill;
mod column_bound;
mod density_pins;
#[cfg(all(feature = "jit", feature = "fast"))]
mod jit;
mod vanilla_parity;
