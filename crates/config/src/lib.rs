//! Configuration du serveur.
//!
//! Source : un fichier TOML (voir [`TEMPLATE`]), puis surcharges par variables
//! d'environnement `UNISSON_*`. Les chemins relatifs sont résolus par rapport
//! au dossier du fichier de configuration.

use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use unisson_protocol::{Role, DEFAULT_PORT};

/// Fichier de configuration commenté écrit par `unisson-server init`.
pub const TEMPLATE: &str = include_str!("template.toml");

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("impossible de lire {path} : {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} : {message}")]
    Parse { path: PathBuf, message: String },
    #[error("variable d'environnement {name} invalide : {message}")]
    Env { name: &'static str, message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    pub server: ServerSection,
    pub auth: AuthSection,
    pub voice: VoiceSection,
    pub media: MediaSection,
    pub limits: LimitsSection,
    pub tls: TlsSection,
    pub log: LogSection,
    /// Dossier contenant le fichier de configuration (non sérialisé).
    #[serde(skip)]
    pub base_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerSection {
    pub name: String,
    pub bind: String,
    pub motd: String,
    pub data_dir: PathBuf,
    pub max_clients: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthSection {
    /// Crée automatiquement un compte à la première connexion d'un nom inconnu.
    pub allow_registration: bool,
    /// Mot de passe exigé pour s'inscrire (vide : aucun).
    pub registration_password: String,
    /// Rôle des comptes créés par inscription.
    pub default_role: Role,
    /// Durée de validité des jetons de reconnexion, en jours.
    pub token_lifetime_days: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VoiceSection {
    /// Débit Opus maximal annoncé aux clients (bits/s).
    pub max_bitrate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MediaSection {
    /// Autorise l'envoi d'images dans les salons textuels.
    pub images: bool,
    /// Taille maximale d'une image, en Mio.
    pub max_upload_mb: u32,
    /// Téléversements par personne et par minute.
    pub uploads_per_minute: u32,
}

impl Default for MediaSection {
    fn default() -> Self {
        Self {
            images: true,
            max_upload_mb: 8,
            uploads_per_minute: 10,
        }
    }
}

impl MediaSection {
    pub fn max_upload_bytes(&self) -> u64 {
        u64::from(self.max_upload_mb) * 1024 * 1024
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsSection {
    pub max_clients_per_ip: usize,
    pub auth_failures_per_minute: u32,
    pub control_messages_per_second: u32,
    pub voice_packets_per_second: u32,
    pub max_channels: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TlsSection {
    /// Certificat PEM. Vide : certificat auto-signé généré dans `data_dir/tls`.
    pub cert: Option<PathBuf>,
    pub key: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LogSection {
    /// Filtre de journalisation (`error`, `warn`, `info`, `debug`, ou syntaxe `tracing`).
    pub level: String,
    /// Dossier des journaux. Vide : `data_dir/logs`.
    pub dir: Option<PathBuf>,
    /// Rotation : `daily`, `hourly` ou `never`.
    pub rotation: String,
    /// Nombre de fichiers conservés après rotation.
    pub max_files: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            server: ServerSection::default(),
            auth: AuthSection::default(),
            voice: VoiceSection::default(),
            media: MediaSection::default(),
            limits: LimitsSection::default(),
            tls: TlsSection::default(),
            log: LogSection::default(),
            base_dir: PathBuf::from("."),
        }
    }
}

impl Default for ServerSection {
    fn default() -> Self {
        Self {
            name: "Serveur Unisson".into(),
            bind: format!("0.0.0.0:{DEFAULT_PORT}"),
            motd: String::new(),
            data_dir: PathBuf::from("data"),
            max_clients: 200,
        }
    }
}

impl Default for AuthSection {
    fn default() -> Self {
        Self {
            allow_registration: true,
            registration_password: String::new(),
            default_role: Role::Member,
            token_lifetime_days: 30,
        }
    }
}

impl Default for VoiceSection {
    fn default() -> Self {
        Self { max_bitrate: 64_000 }
    }
}

impl Default for LimitsSection {
    fn default() -> Self {
        Self {
            max_clients_per_ip: 8,
            auth_failures_per_minute: 10,
            control_messages_per_second: 20,
            voice_packets_per_second: 120,
            max_channels: 200,
        }
    }
}

impl Default for LogSection {
    fn default() -> Self {
        Self {
            level: "info".into(),
            dir: None,
            rotation: "daily".into(),
            max_files: 14,
        }
    }
}

/// Problème détecté par [`ServerConfig::validate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub severity: Severity,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl ServerConfig {
    /// Charge un fichier puis applique les variables d'environnement.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let mut config = Self::from_toml(&text).map_err(|message| ConfigError::Parse {
            path: path.to_path_buf(),
            message,
        })?;
        let base = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        config.base_dir = std::path::absolute(base).unwrap_or_else(|_| base.to_path_buf());
        config.apply_env(|name| std::env::var(name).ok())?;
        Ok(config)
    }

    pub fn from_toml(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// Surcharges supportées : `UNISSON_BIND`, `UNISSON_SERVER_NAME`,
    /// `UNISSON_DATA_DIR`, `UNISSON_LOG_LEVEL`, `UNISSON_MAX_CLIENTS`,
    /// `UNISSON_ALLOW_REGISTRATION`, `UNISSON_REGISTRATION_PASSWORD`.
    pub fn apply_env(
        &mut self,
        get: impl Fn(&'static str) -> Option<String>,
    ) -> Result<(), ConfigError> {
        if let Some(v) = get("UNISSON_BIND") {
            self.server.bind = v;
        }
        if let Some(v) = get("UNISSON_SERVER_NAME") {
            self.server.name = v;
        }
        if let Some(v) = get("UNISSON_DATA_DIR") {
            self.server.data_dir = PathBuf::from(v);
        }
        if let Some(v) = get("UNISSON_LOG_LEVEL") {
            self.log.level = v;
        }
        if let Some(v) = get("UNISSON_MAX_CLIENTS") {
            self.server.max_clients = v.parse().map_err(|_| ConfigError::Env {
                name: "UNISSON_MAX_CLIENTS",
                message: "nombre entier attendu".into(),
            })?;
        }
        if let Some(v) = get("UNISSON_ALLOW_REGISTRATION") {
            self.auth.allow_registration = match v.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "oui" => true,
                "0" | "false" | "no" | "non" => false,
                _ => {
                    return Err(ConfigError::Env {
                        name: "UNISSON_ALLOW_REGISTRATION",
                        message: "true ou false attendu".into(),
                    })
                }
            };
        }
        if let Some(v) = get("UNISSON_REGISTRATION_PASSWORD") {
            self.auth.registration_password = v;
        }
        Ok(())
    }

    fn resolve(&self, p: &Path) -> PathBuf {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.base_dir.join(p)
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        self.resolve(&self.server.data_dir)
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir().join("unisson.db")
    }

    pub fn log_dir(&self) -> PathBuf {
        match &self.log.dir {
            Some(dir) if !dir.as_os_str().is_empty() => self.resolve(dir),
            _ => self.data_dir().join("logs"),
        }
    }

    /// Images envoyées dans les salons textuels.
    pub fn media_dir(&self) -> PathBuf {
        self.data_dir().join("media")
    }

    pub fn run_dir(&self) -> PathBuf {
        self.data_dir().join("run")
    }

    pub fn status_path(&self) -> PathBuf {
        self.run_dir().join("status.json")
    }

    /// Chemins (certificat, clé) effectivement utilisés.
    pub fn tls_paths(&self) -> (PathBuf, PathBuf) {
        match (&self.tls.cert, &self.tls.key) {
            (Some(c), Some(k)) if !c.as_os_str().is_empty() && !k.as_os_str().is_empty() => {
                (self.resolve(c), self.resolve(k))
            }
            _ => {
                let dir = self.data_dir().join("tls");
                (dir.join("cert.pem"), dir.join("key.pem"))
            }
        }
    }

    /// Le certificat est-il auto-généré (et donc créable par le serveur) ?
    pub fn tls_self_signed(&self) -> bool {
        !matches!((&self.tls.cert, &self.tls.key), (Some(c), Some(k)) if !c.as_os_str().is_empty() && !k.as_os_str().is_empty())
    }

    pub fn bind_addr(&self) -> Result<SocketAddr, String> {
        self.server
            .bind
            .parse()
            .map_err(|_| format!("adresse d'écoute invalide « {} » (ex. 0.0.0.0:{DEFAULT_PORT})", self.server.bind))
    }

    /// Vérifie la cohérence de la configuration sans effet de bord.
    pub fn validate(&self) -> Vec<Issue> {
        let mut issues = Vec::new();
        let mut error = |m: String| {
            issues.push(Issue {
                severity: Severity::Error,
                message: m,
            })
        };
        if let Err(e) = self.bind_addr() {
            error(e);
        }
        if self.server.name.trim().is_empty() {
            error("server.name ne peut pas être vide".into());
        }
        if self.server.max_clients == 0 {
            error("server.max_clients doit être supérieur à 0".into());
        }
        if !(6_000..=510_000).contains(&self.voice.max_bitrate) {
            error("voice.max_bitrate doit être compris entre 6000 et 510000".into());
        }
        if !(1..=100).contains(&self.media.max_upload_mb) {
            error("media.max_upload_mb doit être compris entre 1 et 100".into());
        }
        if self.media.uploads_per_minute == 0 {
            error("media.uploads_per_minute doit être supérieur à 0".into());
        }
        if self.limits.max_clients_per_ip == 0 {
            error("limits.max_clients_per_ip doit être supérieur à 0".into());
        }
        if self.limits.voice_packets_per_second < 50 {
            error("limits.voice_packets_per_second doit être au moins 50 (une trame toutes les 20 ms)".into());
        }
        if self.limits.control_messages_per_second == 0 {
            error("limits.control_messages_per_second doit être supérieur à 0".into());
        }
        if self.limits.max_channels == 0 {
            error("limits.max_channels doit être supérieur à 0".into());
        }
        if !matches!(self.log.rotation.as_str(), "daily" | "hourly" | "never") {
            error(format!(
                "log.rotation « {} » invalide (daily, hourly ou never)",
                self.log.rotation
            ));
        }
        match (&self.tls.cert, &self.tls.key) {
            (Some(c), Some(k)) if !c.as_os_str().is_empty() && !k.as_os_str().is_empty() => {
                for p in [c, k] {
                    let p = self.resolve(p);
                    if !p.exists() {
                        error(format!("fichier TLS introuvable : {}", p.display()));
                    }
                }
            }
            (Some(c), None) | (None, Some(c)) if !c.as_os_str().is_empty() => {
                error("tls.cert et tls.key doivent être renseignés ensemble".into());
            }
            _ => {}
        }
        if self.auth.default_role == Role::Admin {
            issues.push(Issue {
                severity: Severity::Warning,
                message: "auth.default_role = \"admin\" : toute personne qui s'inscrit sera administratrice".into(),
            });
        }
        if self.auth.allow_registration && self.auth.registration_password.is_empty() {
            issues.push(Issue {
                severity: Severity::Warning,
                message: "inscription ouverte sans mot de passe : n'importe qui connaissant l'adresse peut créer un compte".into(),
            });
        }
        issues
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_is_valid() {
        let config = ServerConfig::from_toml(TEMPLATE).expect("template parse");
        let errors: Vec<_> = config
            .validate()
            .into_iter()
            .filter(|i| i.severity == Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(config.server.bind, "0.0.0.0:9987");
    }

    #[test]
    fn unknown_keys_are_rejected() {
        assert!(ServerConfig::from_toml("[server]\nnmae = \"x\"").is_err());
    }

    #[test]
    fn env_overrides() {
        let mut config = ServerConfig::default();
        config
            .apply_env(|name| match name {
                "UNISSON_BIND" => Some("127.0.0.1:1234".into()),
                "UNISSON_ALLOW_REGISTRATION" => Some("non".into()),
                _ => None,
            })
            .unwrap();
        assert_eq!(config.server.bind, "127.0.0.1:1234");
        assert!(!config.auth.allow_registration);
        assert!(config
            .apply_env(|name| (name == "UNISSON_MAX_CLIENTS").then(|| "abc".into()))
            .is_err());
    }

    #[test]
    fn relative_paths_follow_config_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[server]\ndata_dir = \"donnees\"\n").unwrap();
        let config = ServerConfig::load(&path).unwrap();
        assert_eq!(config.data_dir(), dir.path().join("donnees"));
        assert_eq!(config.tls_paths().0, dir.path().join("donnees/tls/cert.pem"));
    }

    #[test]
    fn detects_invalid_values() {
        let config =
            ServerConfig::from_toml("[server]\nbind = \"nope\"\n[log]\nrotation = \"weekly\"").unwrap();
        assert_eq!(
            config
                .validate()
                .iter()
                .filter(|i| i.severity == Severity::Error)
                .count(),
            2
        );
    }
}
