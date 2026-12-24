//! `zrn_server`: split out of the former single-file main.rs.

// Re-export dependency modules so the original `crate::<module>` paths keep resolving.
#[allow(unused_imports)]
pub use zrn_application::{application, persistence};
#[allow(unused_imports)]
pub use zrn_native_methods::{native_methods};
#[allow(unused_imports)]
pub use zrn_network::{network};
#[allow(unused_imports)]
pub use zrn_simulation::{simulation};
#[allow(unused_imports)]
pub use zrn_terrain::{chunk_record, prepared_terrain};
#[allow(unused_imports)]
pub use zrn_terrain_file::{terrain_file};
#[allow(unused_imports)]
pub use zrn_transport::{transport};
#[allow(unused_imports)]
pub use zrn_world::{outbox, player, session, world};

pub mod server;
