//! Client réseau Unisson.
//!
//! [`connect`] établit la connexion QUIC, vérifie le certificat du serveur
//! (épinglage à la première connexion), s'authentifie et renvoie une
//! [`Connection`] ainsi qu'un flux d'[`Event`]. [`ServerView`] maintient l'état
//! du serveur (salons, participants) à partir des messages reçus.

mod connection;
mod trust;
mod view;

pub use connection::{connect, ConnectError, ConnectOptions, Connection, DisconnectReason, Event, VoiceSender};
pub use view::ServerView;
pub use unisson_protocol as protocol;
