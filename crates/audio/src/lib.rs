//! Moteur audio de Unisson.
//!
//! Chaîne d'émission : micro → mono → rééchantillonnage 48 kHz → gain →
//! débruitage (optionnel) → activation vocale / push-to-talk → Opus → réseau.
//!
//! Chaîne de réception : réseau → tampon de gigue par interlocuteur → décodage
//! Opus (avec FEC et masquage des pertes) → mixage → rééchantillonnage → sortie.
//!
//! Les modules de traitement ([`codec`], [`jitter`], [`mixer`], [`dsp`],
//! [`resample`]) sont indépendants des périphériques et testés unitairement ;
//! [`engine`] les relie aux périphériques via `cpal`.

pub mod codec;
pub mod devices;
pub mod dsp;
pub mod engine;
pub mod jitter;
pub mod mixer;
pub mod resample;

pub use devices::{list_devices, DeviceList};
pub use engine::{AudioEngine, Controls, InputMode, PacketSink, StartReport, LOOPBACK_SESSION};
pub use mixer::Mixer;
