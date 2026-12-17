use bytes::Bytes;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tracing::debug;
use unisson_protocol::{
    close_code, read_frame, write_frame, Attachment, ClientMessage, Credentials, RejectReason,
    ServerMessage, StreamRequest, StreamResponse, VoiceDown, VoiceUp, Welcome, ALPN, DEFAULT_PORT,
    PROTOCOL_VERSION,
};

use crate::trust::{PinVerifier, TrustOutcome};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
pub struct ConnectOptions {
    /// `hôte`, `hôte:port`, `ip:port` ou `[ipv6]:port`.
    pub address: String,
    pub username: String,
    pub credentials: Credentials,
    pub server_password: Option<String>,
    pub remember: bool,
    /// Empreinte mémorisée du certificat. `None` : la connexion échoue avec
    /// [`ConnectError::UnknownCertificate`] pour que l'utilisateur la valide.
    pub pinned_fingerprint: Option<String>,
    /// Accepte tout certificat. Réservé aux tests et aux benchmarks locaux.
    pub insecure_accept_any_certificate: bool,
    pub client_name: String,
}

impl ConnectOptions {
    pub fn new(address: impl Into<String>, username: impl Into<String>, credentials: Credentials) -> Self {
        Self {
            address: address.into(),
            username: username.into(),
            credentials,
            server_password: None,
            remember: false,
            pinned_fingerprint: None,
            insecure_accept_any_certificate: false,
            client_name: format!("unisson-client/{}", env!("CARGO_PKG_VERSION")),
        }
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum ConnectError {
    #[error("adresse invalide : {0}")]
    InvalidAddress(String),
    #[error("serveur injoignable : {0}")]
    Unreachable(String),
    #[error("certificat du serveur inconnu (empreinte {fingerprint})")]
    UnknownCertificate { fingerprint: String },
    #[error("le certificat du serveur a changé : attendu {expected}, reçu {actual}")]
    CertificateMismatch { expected: String, actual: String },
    #[error("{message}")]
    Rejected { reason: RejectReason, message: String },
    #[error("le serveur ne répond pas")]
    Timeout,
    #[error("erreur de protocole : {0}")]
    Protocol(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisconnectReason {
    /// Fermeture demandée par ce client.
    Closed,
    Kicked(Option<String>),
    /// Une autre connexion du même compte a pris le relais.
    Replaced,
    ServerShutdown,
    /// Perte de connexion (réseau, délai dépassé, erreur).
    Lost(String),
}

impl DisconnectReason {
    /// Une reconnexion automatique a-t-elle un sens ?
    pub fn should_reconnect(&self) -> bool {
        matches!(self, DisconnectReason::Lost(_) | DisconnectReason::ServerShutdown)
    }
}

#[derive(Debug)]
pub enum Event {
    Message(ServerMessage),
    Voice(VoiceDown),
    Disconnected(DisconnectReason),
}

/// Émetteur de datagrammes voix, clonable et utilisable depuis un thread audio.
#[derive(Clone)]
pub struct VoiceSender {
    conn: quinn::Connection,
}

impl VoiceSender {
    pub fn send(&self, packet: &VoiceUp) {
        let _ = self.conn.send_datagram(Bytes::from(packet.encode()));
    }
}

pub struct Connection {
    conn: quinn::Connection,
    endpoint: quinn::Endpoint,
    control: mpsc::Sender<ClientMessage>,
    pub fingerprint: String,
    pub remote: SocketAddr,
}

impl Connection {
    /// Envoie un message de contrôle. Renvoie `false` si la connexion est fermée
    /// ou si la file d'envoi est saturée.
    pub fn send(&self, msg: ClientMessage) -> bool {
        self.control.try_send(msg).is_ok()
    }

    pub fn voice_sender(&self) -> VoiceSender {
        VoiceSender {
            conn: self.conn.clone(),
        }
    }

    pub fn send_voice(&self, packet: &VoiceUp) {
        let _ = self.conn.send_datagram(Bytes::from(packet.encode()));
    }

    /// Téléverse une image ; l'identifiant renvoyé s'utilise dans `SendMessage`.
    pub async fn upload(&self, filename: &str, mime: &str, data: &[u8]) -> Result<Attachment, String> {
        let (mut send, mut recv) = self.conn.open_bi().await.map_err(|e| e.to_string())?;
        write_frame(
            &mut send,
            &StreamRequest::Upload {
                filename: filename.to_string(),
                mime: mime.to_string(),
                size: data.len() as u64,
            },
        )
        .await
        .map_err(|e| e.to_string())?;
        send.write_all(data).await.map_err(|e| e.to_string())?;
        let _ = send.finish();
        match read_frame::<_, StreamResponse>(&mut recv).await {
            Ok(Some(StreamResponse::Uploaded { attachment })) => Ok(attachment),
            Ok(Some(StreamResponse::Error { message, .. })) => Err(message),
            Ok(_) => Err("réponse inattendue du serveur".into()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Télécharge une image : type MIME et contenu.
    pub async fn download(&self, id: &str) -> Result<(String, Vec<u8>), String> {
        const MAX: u64 = 100 * 1024 * 1024;
        let (mut send, mut recv) = self.conn.open_bi().await.map_err(|e| e.to_string())?;
        write_frame(&mut send, &StreamRequest::Download { id: id.to_string() })
            .await
            .map_err(|e| e.to_string())?;
        let _ = send.finish();
        match read_frame::<_, StreamResponse>(&mut recv).await {
            Ok(Some(StreamResponse::Media { mime, size })) if size <= MAX => {
                let mut data = vec![0u8; size as usize];
                recv.read_exact(&mut data).await.map_err(|e| e.to_string())?;
                Ok((mime, data))
            }
            Ok(Some(StreamResponse::Error { message, .. })) => Err(message),
            Ok(_) => Err("réponse inattendue du serveur".into()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Temps aller-retour estimé par QUIC.
    pub fn rtt(&self) -> Duration {
        self.conn.rtt()
    }

    /// Paquets perdus et envoyés depuis le début de la connexion.
    pub fn loss_stats(&self) -> (u64, u64) {
        let stats = self.conn.stats();
        (stats.path.lost_packets, stats.path.sent_packets)
    }

    pub fn close(&self) {
        self.conn.close(close_code::NORMAL.into(), b"bye");
    }

    /// Ferme et attend que la fermeture soit transmise au serveur.
    pub async fn close_and_wait(&self) {
        self.close();
        let _ = tokio::time::timeout(Duration::from_secs(2), self.endpoint.wait_idle()).await;
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.conn.close(close_code::NORMAL.into(), b"bye");
    }
}

async fn resolve(address: &str) -> Result<(SocketAddr, String), ConnectError> {
    let address = address.trim();
    if address.is_empty() {
        return Err(ConnectError::InvalidAddress("adresse vide".into()));
    }
    if let Ok(addr) = address.parse::<SocketAddr>() {
        return Ok((addr, "unisson".into()));
    }
    if let Ok(ip) = address.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>() {
        return Ok((SocketAddr::new(ip, DEFAULT_PORT), "unisson".into()));
    }
    let (host, port) = match address.rsplit_once(':') {
        Some((h, p)) => (
            h.to_string(),
            p.parse::<u16>()
                .map_err(|_| ConnectError::InvalidAddress(format!("port invalide « {p} »")))?,
        ),
        None => (address.to_string(), DEFAULT_PORT),
    };
    let addr = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|e| ConnectError::Unreachable(format!("résolution de « {host} » : {e}")))?
        .next()
        .ok_or_else(|| ConnectError::Unreachable(format!("aucune adresse pour « {host} »")))?;
    Ok((addr, host))
}

fn client_config(verifier: Arc<PinVerifier>, provider: Arc<rustls::crypto::CryptoProvider>) -> Result<quinn::ClientConfig, ConnectError> {
    let protocol = |e: String| ConnectError::Protocol(e);
    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| protocol(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls).map_err(|e| protocol(e.to_string()))?;
    let mut config = quinn::ClientConfig::new(Arc::new(crypto));
    let mut transport = quinn::TransportConfig::default();
    transport
        .max_idle_timeout(Some(Duration::from_secs(15).try_into().expect("durée valide")))
        .keep_alive_interval(Some(Duration::from_secs(4)))
        // Le client ouvre les flux ; il n'en accepte aucun.
        .max_concurrent_bidi_streams(0u8.into())
        .max_concurrent_uni_streams(0u8.into())
        .datagram_receive_buffer_size(Some(512 * 1024));
    config.transport_config(Arc::new(transport));
    Ok(config)
}

/// Se connecte et s'authentifie. Les événements suivants (messages, voix,
/// déconnexion) arrivent sur le récepteur renvoyé.
pub async fn connect(
    options: ConnectOptions,
) -> Result<(Connection, Welcome, mpsc::Receiver<Event>), ConnectError> {
    let (remote, server_name) = resolve(&options.address).await?;
    // `ring` plutôt qu'`aws-lc-rs` : compilation sans CMake ni NASM (voir docs/decisions/0001).
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(PinVerifier::new(
        options.pinned_fingerprint.as_deref(),
        options.insecure_accept_any_certificate,
        provider.clone(),
    ));

    let bind: SocketAddr = if remote.is_ipv6() {
        "[::]:0".parse().expect("adresse valide")
    } else {
        "0.0.0.0:0".parse().expect("adresse valide")
    };
    let mut endpoint = quinn::Endpoint::client(bind)
        .map_err(|e| ConnectError::Unreachable(format!("socket UDP : {e}")))?;
    endpoint.set_default_client_config(client_config(verifier.clone(), provider)?);

    let connecting = endpoint
        .connect(remote, &server_name)
        .map_err(|e| ConnectError::InvalidAddress(e.to_string()))?;
    let conn = match tokio::time::timeout(CONNECT_TIMEOUT, connecting).await {
        Err(_) => return Err(ConnectError::Timeout),
        Ok(Ok(conn)) => conn,
        Ok(Err(e)) => {
            return Err(match verifier.outcome.lock().take() {
                Some(TrustOutcome::Unknown { fingerprint }) => {
                    ConnectError::UnknownCertificate { fingerprint }
                }
                Some(TrustOutcome::Mismatch { expected, actual }) => {
                    ConnectError::CertificateMismatch { expected, actual }
                }
                None => match e {
                    quinn::ConnectionError::TimedOut => ConnectError::Timeout,
                    other => ConnectError::Unreachable(other.to_string()),
                },
            })
        }
    };
    let fingerprint = verifier.seen.lock().clone().unwrap_or_default();

    let io = |e: &dyn std::fmt::Display| ConnectError::Protocol(e.to_string());
    let (mut send, mut recv) = conn.open_bi().await.map_err(|e| io(&e))?;
    write_frame(
        &mut send,
        &ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            client: options.client_name.clone(),
            username: options.username.clone(),
            credentials: options.credentials.clone(),
            server_password: options.server_password.clone(),
            remember: options.remember,
        },
    )
    .await
    .map_err(|e| io(&e))?;

    let first = tokio::time::timeout(CONNECT_TIMEOUT, read_frame::<_, ServerMessage>(&mut recv))
        .await
        .map_err(|_| ConnectError::Timeout)?;
    let welcome = match first {
        Ok(Some(ServerMessage::Welcome(w))) => w,
        Ok(Some(ServerMessage::Rejected { reason, message })) => {
            return Err(ConnectError::Rejected { reason, message })
        }
        Ok(Some(other)) => return Err(ConnectError::Protocol(format!("réponse inattendue : {other:?}"))),
        Ok(None) => return Err(ConnectError::Protocol("connexion fermée par le serveur".into())),
        Err(e) => {
            if let Some(reason) = conn.close_reason() {
                return Err(ConnectError::Unreachable(reason.to_string()));
            }
            return Err(io(&e));
        }
    };

    let (events_tx, events_rx) = mpsc::channel(2048);
    let (control_tx, mut control_rx) = mpsc::channel::<ClientMessage>(256);

    // Écriture du contrôle.
    tokio::spawn(async move {
        while let Some(msg) = control_rx.recv().await {
            if write_frame(&mut send, &msg).await.is_err() {
                break;
            }
        }
        let _ = send.finish();
    });

    // Lecture du contrôle, puis notification de la déconnexion.
    {
        let events = events_tx.clone();
        let conn = conn.clone();
        tokio::spawn(async move {
            let mut kicked: Option<Option<String>> = None;
            loop {
                match read_frame::<_, ServerMessage>(&mut recv).await {
                    Ok(Some(msg)) => {
                        if let ServerMessage::Kicked { reason } = &msg {
                            kicked = Some(reason.clone());
                        }
                        if events.send(Event::Message(msg)).await.is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        debug!(error = %e, "lecture du contrôle interrompue");
                        break;
                    }
                }
            }
            let error = conn.closed().await;
            let reason = match kicked {
                Some(reason) => DisconnectReason::Kicked(reason),
                None => map_close(error),
            };
            let _ = events.send(Event::Disconnected(reason)).await;
        });
    }

    // Réception de la voix.
    {
        let events = events_tx;
        let conn = conn.clone();
        tokio::spawn(async move {
            while let Ok(datagram) = conn.read_datagram().await {
                if let Some(packet) = VoiceDown::decode(&datagram) {
                    // File pleine : mieux vaut perdre une trame que bloquer.
                    if let Err(mpsc::error::TrySendError::Closed(_)) =
                        events.try_send(Event::Voice(packet))
                    {
                        break;
                    }
                }
            }
        });
    }

    Ok((
        Connection {
            conn,
            endpoint,
            control: control_tx,
            fingerprint,
            remote,
        },
        welcome,
        events_rx,
    ))
}

fn map_close(error: quinn::ConnectionError) -> DisconnectReason {
    match error {
        quinn::ConnectionError::LocallyClosed => DisconnectReason::Closed,
        quinn::ConnectionError::ApplicationClosed(close) => {
            match u32::try_from(close.error_code.into_inner()).unwrap_or(u32::MAX) {
                close_code::KICKED => DisconnectReason::Kicked(None),
                close_code::REPLACED => DisconnectReason::Replaced,
                close_code::SHUTDOWN => DisconnectReason::ServerShutdown,
                close_code::NORMAL => DisconnectReason::Lost("fermée par le serveur".into()),
                _ => DisconnectReason::Lost(String::from_utf8_lossy(&close.reason).into_owned()),
            }
        }
        quinn::ConnectionError::TimedOut => DisconnectReason::Lost("le serveur ne répond plus".into()),
        other => DisconnectReason::Lost(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn resolves_addresses() {
        assert_eq!(resolve("127.0.0.1:1234").await.unwrap().0.port(), 1234);
        assert_eq!(resolve("127.0.0.1").await.unwrap().0.port(), DEFAULT_PORT);
        assert_eq!(resolve("[::1]:5").await.unwrap().0.port(), 5);
        assert_eq!(resolve("::1").await.unwrap().0.port(), DEFAULT_PORT);
        assert_eq!(resolve("localhost:42").await.unwrap().1, "localhost");
        assert!(resolve("").await.is_err());
        assert!(resolve("host:notaport").await.is_err());
    }
}
