//! Protocole réseau de Unisson.
//!
//! Une connexion QUIC transporte deux plans séparés :
//! - le **contrôle** sur un flux bidirectionnel fiable : messages JSON préfixés
//!   par leur longueur (u32 big-endian), voir [`ClientMessage`] et [`ServerMessage`] ;
//! - la **voix** en datagrammes QUIC non fiables, voir [`VoiceUp`] et [`VoiceDown`].
//!
//! Le chiffrement est assuré par TLS 1.3 (QUIC). Le format est documenté dans
//! `docs/architecture/protocol.md`.

mod control;
mod framing;
mod voice;

pub use control::*;
pub use framing::{encode_frame, read_frame, write_frame, FrameError};
pub use voice::*;

use sha2::{Digest, Sha256};

/// Version du protocole. Incrémentée à chaque changement incompatible.
pub const PROTOCOL_VERSION: u32 = 1;
/// Identifiant ALPN négocié pendant la poignée de main TLS.
pub const ALPN: &[u8] = b"unisson/1";
/// Port UDP par défaut du serveur.
pub const DEFAULT_PORT: u16 = 9987;
/// Fréquence d'échantillonnage de la voix sur le réseau.
pub const SAMPLE_RATE: u32 = 48_000;
/// Durée d'une trame audio.
pub const FRAME_MS: u32 = 20;
/// Nombre d'échantillons (mono) par trame de 20 ms à 48 kHz.
pub const FRAME_SAMPLES: usize = (SAMPLE_RATE / 1000 * FRAME_MS) as usize;
/// Taille maximale d'un message de contrôle encodé.
pub const MAX_CONTROL_FRAME: usize = 64 * 1024;
/// Taille maximale de la charge utile Opus d'un paquet voix.
pub const MAX_VOICE_PAYLOAD: usize = 1_275;
/// Débit Opus par défaut (bits/s).
pub const DEFAULT_BITRATE: u32 = 40_000;

/// Empreinte SHA-256 d'un certificat (DER), au format `AB:CD:...`.
pub fn certificate_fingerprint(der: &[u8]) -> String {
    let digest = Sha256::digest(der);
    let hex = hex::encode_upper(digest);
    hex.as_bytes()
        .chunks(2)
        .map(|c| std::str::from_utf8(c).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(":")
}

/// Normalise une empreinte saisie par un humain (casse, séparateurs).
pub fn normalize_fingerprint(input: &str) -> String {
    let hex: String = input
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    hex.as_bytes()
        .chunks(2)
        .map(|c| std::str::from_utf8(c).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(":")
}

/// Vérifie un nom d'utilisateur : 2 à 32 caractères, lettres, chiffres, `_`, `-`, `.`.
pub fn validate_username(name: &str) -> Result<(), &'static str> {
    let count = name.chars().count();
    if !(2..=32).contains(&count) {
        return Err("le nom doit contenir entre 2 et 32 caractères");
    }
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err("seuls les lettres, chiffres, « _ », « - » et « . » sont autorisés");
    }
    Ok(())
}

/// Type d'image reconnu d'après ses premiers octets (le type déclaré n'est pas fiable).
/// Seuls PNG, JPEG, GIF et WebP sont acceptés.
pub fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// Nettoie un nom de fichier fourni par un client (affichage uniquement).
pub fn sanitize_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    match cleaned.trim() {
        "" => "image".into(),
        s => s.to_string(),
    }
}

/// Vérifie un nom de salon : 1 à 48 caractères, sans caractère de contrôle.
pub fn validate_channel_name(name: &str) -> Result<(), &'static str> {
    let trimmed = name.trim();
    let count = trimmed.chars().count();
    if !(1..=48).contains(&count) {
        return Err("le nom du salon doit contenir entre 1 et 48 caractères");
    }
    if trimmed.chars().any(char::is_control) {
        return Err("le nom du salon contient des caractères interdits");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_format() {
        let fp = certificate_fingerprint(b"hello");
        assert_eq!(fp.len(), 32 * 3 - 1);
        assert_eq!(normalize_fingerprint(&fp.to_lowercase().replace(':', "")), fp);
    }

    #[test]
    fn usernames() {
        assert!(validate_username("Alice_42").is_ok());
        assert!(validate_username("Élodie.b").is_ok());
        assert!(validate_username("a").is_err());
        assert!(validate_username("bad name").is_err());
        assert!(validate_username(&"x".repeat(33)).is_err());
    }

    #[test]
    fn image_sniffing_and_filenames() {
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(sniff_image(b"\xFF\xD8\xFF\xE0"), Some("image/jpeg"));
        assert_eq!(sniff_image(b"RIFF1234WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff_image(b"<svg>"), None);
        assert_eq!(sanitize_filename("C:\\Users\\x\\photo.png"), "photo.png");
        assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename("  "), "image");
    }

    #[test]
    fn channel_names() {
        assert!(validate_channel_name("Équipe 1").is_ok());
        assert!(validate_channel_name("   ").is_err());
        assert!(validate_channel_name("a\nb").is_err());
    }
}
