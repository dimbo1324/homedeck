//! What every HomeDeck Server service shares.
//!
//! The logical boundaries between services are the subjects of the bus and the contracts
//! in `server/contracts/`; this crate is their Rust side. A service is built from these
//! parts in the same order everywhere:
//!
//! 1. [`logging::service`] — JSON logs that carry identifiers only, never message text;
//! 2. [`env::ServiceEnv::from_env`] and [`config::ServerConfig::load`];
//! 3. [`bus::Bus::connect`] and, for the one service that provisions them, `ensure_streams`;
//! 4. [`health::serve`] for `/healthz` and `/readyz`;
//! 5. [`heartbeat::run`] beside the work;
//! 6. [`shutdown::signal_token`], whose cancellation gives every loop its grace period.

pub mod api;
pub mod bus;
pub mod cache_keys;
pub mod config;
pub mod ctl;
pub mod digest_render;
pub mod env;
pub mod error;
pub mod events;
pub mod gpu_lock;
pub mod health;
pub mod heartbeat;
pub mod http;
pub mod ids;
pub mod links;
pub mod llm;
pub mod logging;
pub mod machine;
pub mod privacy;
pub mod report_render;
pub mod secret;
pub mod selfcheck;
pub mod shutdown;
pub mod spending;
pub mod storage;
pub mod subjects;
pub mod time;
pub mod tree;
pub mod version;

pub use error::{CommonError, Result};
pub use secret::SecretString;
