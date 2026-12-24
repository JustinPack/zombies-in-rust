//! `zrn_world`: split out of the former single-file main.rs.

// Re-export dependency modules so the original `crate::<module>` paths keep resolving.
#[allow(unused_imports)]
pub use zrn_network::{network};

pub mod outbox;
pub mod player;
pub mod session;
pub mod world;
