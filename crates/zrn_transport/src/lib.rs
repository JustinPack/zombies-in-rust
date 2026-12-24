//! `zrn_transport`: split out of the former single-file main.rs.

// Re-export dependency modules so the original `crate::<module>` paths keep resolving.
#[allow(unused_imports)]
pub use zrn_network::{network};
#[allow(unused_imports)]
pub use zrn_world::{outbox, player, session, world};

pub mod transport;

// Level-1 threading building blocks (not yet wired in; see THREADING.md).
pub mod pipeline;
