#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "a test reports a failure by panicking"
)]
#![expect(clippy::panic, reason = "a test reports a failure by panicking")]
#![expect(
    clippy::disallowed_types,
    reason = "a round trip compares the JSON value"
)]

mod common;

mod asset;
mod colors;
mod corpus;
mod item_light;
mod oracle;
