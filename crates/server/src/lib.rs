//! Cœur du serveur Unisson.
//!
//! - [`server::start`] démarre un serveur QUIC à partir d'une [`unisson_config::ServerConfig`] ;
//! - [`db`], [`auth`], [`tls`] sont aussi utilisés directement par la CLI d'administration.

pub mod auth;
pub mod db;
pub mod limits;
pub mod media;
pub mod permissions;
pub mod server;
pub mod status;
pub mod tls;

pub use server::{start, RunningServer};

/// Horodatage Unix en secondes.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
