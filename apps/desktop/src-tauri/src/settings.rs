//! Paramètres locaux persistants (JSON dans le dossier de configuration de l'application).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use unisson_audio::InputMode;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServerEntry {
    pub id: String,
    pub label: String,
    pub address: String,
    pub username: String,
    /// Empreinte du certificat acceptée par l'utilisateur.
    #[serde(default)]
    pub fingerprint: Option<String>,
    /// Jeton « se souvenir de moi ». Jamais transmis à l'interface.
    #[serde(default)]
    pub token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AudioSettings {
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    pub mode: InputMode,
    /// Code de touche (`KeyboardEvent.code`) ou `Mouse4`/`Mouse5`…
    pub ptt_key: String,
    pub vad_threshold_db: f32,
    pub noise_suppression: bool,
    pub input_gain: f32,
    pub output_volume: f32,
    pub bitrate: u32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            input_device: None,
            output_device: None,
            mode: InputMode::VoiceActivity,
            ptt_key: "KeyV".into(),
            vad_threshold_db: -45.0,
            noise_suppression: true,
            input_gain: 1.0,
            output_volume: 1.0,
            bitrate: unisson_protocol::DEFAULT_BITRATE,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Appearance {
    /// `dark`, `light` ou `system`.
    pub theme: String,
    /// Facteur de taille du texte (0.85 à 1.4).
    pub font_scale: f32,
    /// Réduit les animations.
    pub reduce_motion: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            font_scale: 1.0,
            reduce_motion: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct UserAudio {
    pub volume: f32,
    pub muted: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub servers: Vec<ServerEntry>,
    pub last_server: Option<String>,
    pub audio: AudioSettings,
    pub appearance: Appearance,
    /// Réglages par personne, clé `serveur/nom`.
    pub user_audio: HashMap<String, UserAudio>,
    /// Dernier salon rejoint, par serveur, pour y revenir à la connexion.
    pub last_channels: HashMap<String, i64>,
    pub self_muted: bool,
    pub self_deafened: bool,
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        match std::fs::read(path) {
            Ok(data) => serde_json::from_slice(&data).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "paramètres illisibles, valeurs par défaut utilisées");
                let _ = std::fs::copy(path, path.with_extension("json.bak"));
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp: PathBuf = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(tmp, path)
    }

    pub fn server(&self, id: &str) -> Option<&ServerEntry> {
        self.servers.iter().find(|s| s.id == id)
    }

    pub fn server_mut(&mut self, id: &str) -> Option<&mut ServerEntry> {
        self.servers.iter_mut().find(|s| s.id == id)
    }

    pub fn user_key(server_id: &str, username: &str) -> String {
        format!("{server_id}/{}", username.to_lowercase())
    }

    pub fn view(&self) -> SettingsView {
        SettingsView {
            servers: self
                .servers
                .iter()
                .map(|s| ServerView {
                    id: s.id.clone(),
                    label: s.label.clone(),
                    address: s.address.clone(),
                    username: s.username.clone(),
                    fingerprint: s.fingerprint.clone(),
                    remembered: s.token.is_some(),
                })
                .collect(),
            last_server: self.last_server.clone(),
            audio: self.audio.clone(),
            appearance: self.appearance.clone(),
        }
    }
}

/// Paramètres exposés à l'interface (sans les jetons).
#[derive(Debug, Clone, Serialize)]
pub struct SettingsView {
    pub servers: Vec<ServerView>,
    pub last_server: Option<String>,
    pub audio: AudioSettings,
    pub appearance: Appearance,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerView {
    pub id: String,
    pub label: String,
    pub address: String,
    pub username: String,
    pub fingerprint: Option<String>,
    pub remembered: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_tolerates_missing_fields() {
        let dir = std::env::temp_dir().join(format!("unisson-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let mut s = Settings::default();
        s.servers.push(ServerEntry {
            id: "a".into(),
            label: "Maison".into(),
            address: "127.0.0.1".into(),
            username: "moi".into(),
            fingerprint: None,
            token: Some("secret".into()),
        });
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        assert!(s.view().servers[0].remembered);
        std::fs::write(&path, r#"{"audio":{"ptt_key":"F13"}}"#).unwrap();
        let partial = Settings::load(&path);
        assert_eq!(partial.audio.ptt_key, "F13");
        assert_eq!(partial.audio.vad_threshold_db, -45.0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
