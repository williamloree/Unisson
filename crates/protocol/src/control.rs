use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Identifiant d'une session (connexion) attribué par le serveur.
pub type SessionId = u32;
/// Identifiant persistant d'un salon.
pub type ChannelId = i64;

/// Rôle d'un compte. L'ordre est significatif : `Guest < Member < Admin`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Guest,
    Member,
    Admin,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Guest => "guest",
            Role::Member => "member",
            Role::Admin => "admin",
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Role {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "guest" => Ok(Role::Guest),
            "member" => Ok(Role::Member),
            "admin" => Ok(Role::Admin),
            other => Err(format!("rôle inconnu « {other} » (guest, member, admin)")),
        }
    }
}

/// Moyen d'authentification présenté dans [`ClientMessage::Hello`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Credentials {
    Password { password: String },
    /// Jeton de reconnexion délivré par un précédent [`ServerMessage::Welcome`].
    Token { token: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// Premier message obligatoire de toute connexion.
    Hello {
        protocol: u32,
        client: String,
        username: String,
        credentials: Credentials,
        /// Mot de passe d'inscription du serveur, si l'inscription en exige un.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        server_password: Option<String>,
        /// Demande un jeton pour se reconnecter sans mot de passe.
        #[serde(default)]
        remember: bool,
    },
    JoinChannel {
        channel: ChannelId,
    },
    LeaveChannel,
    SetSelfState {
        muted: bool,
        deafened: bool,
    },
    CreateChannel {
        name: String,
        #[serde(default)]
        kind: ChannelKind,
    },
    DeleteChannel {
        channel: ChannelId,
    },
    Kick {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Ping {
        nonce: u64,
    },
    /// Publie un message dans un salon textuel. Les pièces jointes sont des
    /// identifiants obtenus par téléversement (voir [`StreamRequest::Upload`]).
    SendMessage {
        channel: ChannelId,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<String>,
    },
    /// Demande l'historique : les `limit` messages précédant `before` (ou les plus récents).
    FetchMessages {
        channel: ChannelId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<MessageId>,
        limit: u32,
    },
    DeleteMessage {
        id: MessageId,
    },
}

/// Identifiant persistant d'un message.
pub type MessageId = i64;

/// Taille maximale d'un message texte (caractères).
pub const MAX_MESSAGE_CHARS: usize = 4000;
/// Nombre maximal de pièces jointes par message.
pub const MAX_ATTACHMENTS: usize = 6;
/// Nombre maximal de messages par page d'historique.
pub const MAX_HISTORY_PAGE: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelKind {
    #[default]
    Voice,
    Text,
}

impl ChannelKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ChannelKind::Voice => "voice",
            ChannelKind::Text => "text",
        }
    }
}

impl FromStr for ChannelKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "voice" | "vocal" => Ok(ChannelKind::Voice),
            "text" | "texte" => Ok(ChannelKind::Text),
            other => Err(format!("type de salon inconnu « {other} » (voice, text)")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelInfo {
    pub id: ChannelId,
    pub name: String,
    #[serde(default)]
    pub kind: ChannelKind,
    pub position: i64,
    /// Rôle minimal pour rejoindre (vocal) ou lire (textuel) le salon.
    pub join_role: Role,
    /// Rôle minimal pour y parler (vocal) ou écrire (textuel).
    pub speak_role: Role,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub filename: String,
    pub mime: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: MessageId,
    pub channel: ChannelId,
    pub author: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    /// Horodatage Unix en secondes.
    pub created_at: i64,
}

/// Premier message d'un flux de transfert (hors flux de contrôle).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamRequest {
    /// Suivi de `size` octets bruts. Réponse : [`StreamResponse::Uploaded`].
    Upload {
        filename: String,
        mime: String,
        size: u64,
    },
    /// Réponse : [`StreamResponse::Media`] suivi des octets.
    Download { id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamResponse {
    Uploaded { attachment: Attachment },
    Media { mime: String, size: u64 },
    Error { code: ErrorCode, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserInfo {
    pub session: SessionId,
    pub username: String,
    pub role: Role,
    pub channel: Option<ChannelId>,
    pub self_muted: bool,
    pub self_deafened: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectReason {
    ProtocolMismatch,
    InvalidCredentials,
    RegistrationClosed,
    InvalidUsername,
    ServerFull,
    TooManyAttempts,
    Malformed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    PermissionDenied,
    NotFound,
    InvalidRequest,
    RateLimited,
    LimitReached,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub session: SessionId,
    pub server_name: String,
    pub motd: String,
    pub role: Role,
    /// Jeton de reconnexion, présent si `remember` était demandé.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Débit Opus maximal accepté par le serveur (bits/s).
    pub max_bitrate: u32,
    pub channels: Vec<ChannelInfo>,
    pub users: Vec<UserInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Welcome(Welcome),
    Rejected {
        reason: RejectReason,
        message: String,
    },
    ChannelCreated {
        channel: ChannelInfo,
    },
    ChannelDeleted {
        channel: ChannelId,
    },
    UserConnected {
        user: UserInfo,
    },
    UserDisconnected {
        session: SessionId,
    },
    UserMoved {
        session: SessionId,
        channel: Option<ChannelId>,
    },
    UserState {
        session: SessionId,
        self_muted: bool,
        self_deafened: bool,
    },
    Error {
        code: ErrorCode,
        message: String,
    },
    Kicked {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Pong {
        nonce: u64,
    },
    MessageCreated {
        message: ChatMessage,
    },
    MessageDeleted {
        channel: ChannelId,
        id: MessageId,
    },
    MessageHistory {
        channel: ChannelId,
        messages: Vec<ChatMessage>,
        /// Des messages plus anciens existent.
        has_more: bool,
    },
}

/// Codes de fermeture QUIC applicatifs.
pub mod close_code {
    pub const NORMAL: u32 = 0;
    pub const SHUTDOWN: u32 = 1;
    pub const KICKED: u32 = 2;
    pub const REJECTED: u32 = 3;
    pub const PROTOCOL_ERROR: u32 = 4;
    pub const REPLACED: u32 = 5;
    pub const TOO_SLOW: u32 = 6;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_json() {
        let msg = ClientMessage::Hello {
            protocol: 1,
            client: "test".into(),
            username: "alice".into(),
            credentials: Credentials::Password {
                password: "pw".into(),
            },
            server_password: None,
            remember: true,
        };
        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains("\"type\":\"hello\""));
        assert_eq!(serde_json::from_str::<ClientMessage>(&json).unwrap(), msg);
    }

    #[test]
    fn role_order() {
        assert!(Role::Guest < Role::Member);
        assert!(Role::Member < Role::Admin);
        assert_eq!("ADMIN".parse::<Role>().unwrap(), Role::Admin);
    }
}
