//! Boucle principale : connexions QUIC, authentification, salons et relais audio.

use anyhow::{Context, Result};
use bytes::Bytes;
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tracing::{debug, error, info, warn};
use unisson_config::ServerConfig;
use unisson_protocol::{
    close_code, encode_frame, read_frame, relay_datagram, validate_channel_name, validate_username,
    ChannelId, ChannelInfo, ChannelKind, ClientMessage, Credentials, ErrorCode, RejectReason,
    Role, ServerMessage, SessionId, UserInfo, Welcome, ALPN, MAX_ATTACHMENTS, MAX_HISTORY_PAGE,
    MAX_MESSAGE_CHARS, MAX_VOICE_PAYLOAD, PROTOCOL_VERSION, VOICE_UP_HEADER,
};

use crate::auth;
use crate::db::{Db, UserRecord};
use crate::limits::{AuthLimiter, TokenBucket};
use crate::permissions::{allowed, Action};
use crate::status::{self, Status};
use crate::tls;
use crate::unix_now;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(20);
const OUTBOX_CAPACITY: usize = 512;
const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);

/// Serveur démarré. [`RunningServer::shutdown`] l'arrête proprement.
pub struct RunningServer {
    pub local_addr: SocketAddr,
    pub fingerprint: String,
    shutdown: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

impl RunningServer {
    pub async fn shutdown(self) {
        let _ = self.shutdown.send(true);
        let _ = self.task.await;
    }

    /// Permet de déclencher l'arrêt depuis une autre tâche (signal système, par exemple).
    pub fn shutdown_handle(&self) -> watch::Sender<bool> {
        self.shutdown.clone()
    }

    /// Attend la fin du serveur.
    pub async fn wait(self) {
        let _ = self.task.await;
    }
}

struct Session {
    user: UserInfo,
    user_id: i64,
    ip: IpAddr,
    conn: quinn::Connection,
    outbox: mpsc::Sender<Arc<[u8]>>,
    can_speak: bool,
}

#[derive(Default)]
struct State {
    sessions: HashMap<SessionId, Session>,
    channels: BTreeMap<ChannelId, ChannelInfo>,
    next_session: SessionId,
}

impl State {
    fn send_to(&self, session: SessionId, msg: &ServerMessage) {
        if let Some(s) = self.sessions.get(&session) {
            if let Ok(frame) = encode_frame(msg) {
                push(s, frame.into());
            }
        }
    }

    fn broadcast(&self, msg: &ServerMessage) {
        let Ok(frame) = encode_frame(msg) else { return };
        let frame: Arc<[u8]> = frame.into();
        for s in self.sessions.values() {
            push(s, frame.clone());
        }
    }

    /// Diffuse aux personnes autorisées à lire le salon.
    fn broadcast_readers(&self, channel: &ChannelInfo, msg: &ServerMessage) {
        let Ok(frame) = encode_frame(msg) else { return };
        let frame: Arc<[u8]> = frame.into();
        for s in self.sessions.values() {
            if allowed(s.user.role, Action::Join(channel)) {
                push(s, frame.clone());
            }
        }
    }

    fn users(&self) -> Vec<UserInfo> {
        let mut users: Vec<_> = self.sessions.values().map(|s| s.user.clone()).collect();
        users.sort_by_key(|u| u.session);
        users
    }
}

/// File d'envoi pleine : le client ne lit plus ses messages, on le déconnecte
/// plutôt que de laisser la mémoire grossir.
fn push(session: &Session, frame: Arc<[u8]>) {
    if session.outbox.try_send(frame).is_err() {
        warn!(user = %session.user.username, "client trop lent, déconnexion");
        session
            .conn
            .close(close_code::TOO_SLOW.into(), b"client too slow");
    }
}

pub(crate) struct Shared {
    pub(crate) config: ServerConfig,
    pub(crate) db: Db,
    state: Mutex<State>,
    auth_limiter: Mutex<AuthLimiter>,
    fingerprint: String,
}

impl Shared {
    /// Salon existant, si `role` peut le lire (textuel) ou le rejoindre (vocal).
    pub(crate) fn readable_channel(&self, channel: ChannelId, role: Role) -> Option<ChannelInfo> {
        self.state
            .lock()
            .channels
            .get(&channel)
            .filter(|c| allowed(role, Action::Join(c)))
            .cloned()
    }
}

/// Démarre le serveur : ouvre la base, prépare le certificat et écoute.
pub async fn start(config: ServerConfig) -> Result<RunningServer> {
    let data_dir = config.data_dir();
    std::fs::create_dir_all(&data_dir)
        .with_context(|| format!("création du dossier de données {}", data_dir.display()))?;
    let lock = status::acquire_lock(&config.run_dir())
        .context("création du verrou d'instance")?
        .with_context(|| {
            format!(
                "un autre serveur utilise déjà le dossier de données {}",
                data_dir.display()
            )
        })?;

    let db = Db::open(&config.database_path())?;
    let purged = db.purge_expired_tokens()?;
    if purged > 0 {
        debug!(purged, "jetons expirés supprimés");
    }

    let (cert_path, key_path) = config.tls_paths();
    if config.tls_self_signed() && tls::ensure_self_signed(&cert_path, &key_path)? {
        info!(path = %cert_path.display(), "certificat auto-signé généré");
    }
    let material = tls::load(&cert_path, &key_path)?;

    let bind = config.bind_addr().map_err(anyhow::Error::msg)?;
    let endpoint = quinn::Endpoint::server(server_config(material.certs, material.key)?, bind)
        .with_context(|| format!("écoute sur {bind}"))?;
    let local_addr = endpoint.local_addr()?;

    let mut state = State {
        next_session: 1,
        ..Default::default()
    };
    for channel in db.channels()? {
        state.channels.insert(channel.id, channel);
    }

    let shared = Arc::new(Shared {
        auth_limiter: Mutex::new(AuthLimiter::new(config.limits.auth_failures_per_minute)),
        config,
        db,
        state: Mutex::new(state),
        fingerprint: material.fingerprint.clone(),
    });

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    info!(
        addr = %local_addr,
        name = %shared.config.server.name,
        fingerprint = %shared.fingerprint,
        "serveur démarré"
    );
    let task = tokio::spawn(async move {
        run(shared, endpoint, shutdown_rx).await;
        drop(lock);
    });

    Ok(RunningServer {
        local_addr,
        fingerprint: material.fingerprint,
        shutdown: shutdown_tx,
        task,
    })
}

fn server_config(
    certs: Vec<rustls::pki_types::CertificateDer<'static>>,
    key: rustls::pki_types::PrivateKeyDer<'static>,
) -> Result<quinn::ServerConfig> {
    // `ring` plutôt qu'`aws-lc-rs` : compilation sans CMake ni NASM (voir docs/decisions/0001).
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .context("certificat ou clé TLS invalide")?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    tls.max_early_data_size = 0;

    let crypto = quinn::crypto::rustls::QuicServerConfig::try_from(tls)?;
    let mut config = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    let mut transport = quinn::TransportConfig::default();
    transport
        .max_idle_timeout(Some(IDLE_TIMEOUT.try_into()?))
        .keep_alive_interval(Some(Duration::from_secs(5)))
        // Un flux de contrôle + quelques transferts d'images simultanés.
        .max_concurrent_bidi_streams(4u8.into())
        .max_concurrent_uni_streams(0u8.into())
        .datagram_receive_buffer_size(Some(256 * 1024))
        .datagram_send_buffer_size(1024 * 1024);
    config.transport_config(Arc::new(transport));
    Ok(config)
}

async fn run(shared: Arc<Shared>, endpoint: quinn::Endpoint, mut shutdown: watch::Receiver<bool>) {
    let status_path = shared.config.status_path();
    let started_at = unix_now();
    let mut tasks = JoinSet::new();
    let mut status_tick = tokio::time::interval(Duration::from_secs(status::REFRESH_SECS as u64));
    let mut purge_tick = tokio::time::interval(Duration::from_secs(3600));
    purge_tick.tick().await;

    loop {
        tokio::select! {
            incoming = endpoint.accept() => {
                let Some(incoming) = incoming else { break };
                let shared = shared.clone();
                let shutdown = shutdown.clone();
                tasks.spawn(async move { handle_incoming(shared, incoming, shutdown).await });
            }
            _ = status_tick.tick() => {
                let (clients, channels) = {
                    let state = shared.state.lock();
                    (state.sessions.len(), state.channels.len())
                };
                let s = Status {
                    pid: std::process::id(),
                    version: env!("CARGO_PKG_VERSION").into(),
                    name: shared.config.server.name.clone(),
                    bind: endpoint.local_addr().map(|a| a.to_string()).unwrap_or_default(),
                    started_at,
                    updated_at: unix_now(),
                    clients,
                    channels,
                    fingerprint: shared.fingerprint.clone(),
                };
                if let Err(e) = status::write(&status_path, &s) {
                    warn!(error = %e, "écriture du fichier d'état impossible");
                }
            }
            _ = purge_tick.tick() => {
                if let Err(e) = shared.db.purge_expired_tokens() {
                    warn!(error = %e, "purge des jetons impossible");
                }
                // Images téléversées mais jamais envoyées.
                match shared.db.purge_orphan_media(86_400) {
                    Ok(files) => crate::media::remove_files(&shared.config, &files),
                    Err(e) => warn!(error = %e, "purge des images impossible"),
                }
            }
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() { break; }
            }
        }
    }

    info!("arrêt du serveur…");
    endpoint.close(close_code::SHUTDOWN.into(), b"server shutting down");
    let _ = tokio::time::timeout(SHUTDOWN_GRACE, async {
        while tasks.join_next().await.is_some() {}
    })
    .await;
    tasks.abort_all();
    let _ = tokio::time::timeout(SHUTDOWN_GRACE, endpoint.wait_idle()).await;
    status::remove(&status_path);
    info!("serveur arrêté");
}

async fn handle_incoming(
    shared: Arc<Shared>,
    incoming: quinn::Incoming,
    shutdown: watch::Receiver<bool>,
) {
    let remote = incoming.remote_address();
    if shared.auth_limiter.lock().is_blocked(remote.ip()) {
        debug!(%remote, "connexion refusée : trop d'échecs d'authentification");
        incoming.refuse();
        return;
    }
    let connecting = match incoming.accept() {
        Ok(c) => c,
        Err(e) => {
            debug!(%remote, error = %e, "connexion refusée");
            return;
        }
    };
    let conn = match tokio::time::timeout(HANDSHAKE_TIMEOUT, connecting).await {
        Ok(Ok(conn)) => conn,
        Ok(Err(e)) => {
            debug!(%remote, error = %e, "échec de la poignée de main");
            return;
        }
        Err(_) => {
            debug!(%remote, "poignée de main trop longue");
            return;
        }
    };
    if let Err(e) = handle_connection(shared, conn.clone(), remote, shutdown).await {
        debug!(%remote, error = %e, "connexion terminée sur erreur");
        conn.close(close_code::PROTOCOL_ERROR.into(), b"protocol error");
    }
}

struct Authenticated {
    user: UserRecord,
    token: Option<String>,
}

async fn handle_connection(
    shared: Arc<Shared>,
    conn: quinn::Connection,
    remote: SocketAddr,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let (mut send, mut recv) = tokio::time::timeout(HANDSHAKE_TIMEOUT, conn.accept_bi())
        .await
        .context("aucun flux de contrôle ouvert")??;
    let hello: ClientMessage = tokio::time::timeout(HANDSHAKE_TIMEOUT, read_frame(&mut recv))
        .await
        .context("Hello non reçu à temps")??
        .context("flux fermé avant Hello")?;

    let ClientMessage::Hello {
        protocol,
        client,
        username,
        credentials,
        server_password,
        remember,
    } = hello
    else {
        reject(&conn, &mut send, RejectReason::Malformed, "le premier message doit être Hello").await;
        return Ok(());
    };

    let auth = authenticate(
        &shared,
        remote.ip(),
        protocol,
        &username,
        credentials,
        server_password,
        remember,
    )
    .await;
    let auth = match auth {
        Ok(a) => a,
        Err((reason, message)) => {
            info!(%remote, user = %username, ?reason, "connexion refusée");
            reject(&conn, &mut send, reason, &message).await;
            return Ok(());
        }
    };

    let (outbox_tx, mut outbox_rx) = mpsc::channel::<Arc<[u8]>>(OUTBOX_CAPACITY);

    // Enregistrement de la session.
    let registered = {
        let mut state = shared.state.lock();
        register(&shared, &mut state, &auth, remote.ip(), &conn, outbox_tx)
    };
    let (session_id, welcome) = match registered {
        Ok(v) => v,
        Err(message) => {
            reject(&conn, &mut send, RejectReason::ServerFull, &message).await;
            return Ok(());
        }
    };
    info!(%remote, user = %auth.user.username, session = session_id, client = %client, "connexion");

    // Le Welcome passe avant toute diffusion déjà en file d'attente.
    send.write_all(&encode_frame(&ServerMessage::Welcome(welcome))?)
        .await?;

    let writer = tokio::spawn(async move {
        while let Some(frame) = outbox_rx.recv().await {
            if send.write_all(&frame).await.is_err() {
                break;
            }
        }
        let _ = send.finish();
    });

    // Lecture du contrôle dans une tâche dédiée : `read_frame` n'est pas
    // annulable sans perte de données dans un `select!`.
    let (control_tx, mut control_rx) = mpsc::channel(32);
    let reader = tokio::spawn(async move {
        loop {
            let frame = read_frame::<_, ClientMessage>(&mut recv).await;
            let done = !matches!(frame, Ok(Some(_)));
            if control_tx.send(frame).await.is_err() || done {
                break;
            }
        }
    });

    let voice = tokio::spawn(voice_loop(shared.clone(), conn.clone(), session_id));

    let mut control_bucket = TokenBucket::new(
        shared.config.limits.control_messages_per_second as f64,
        shared.config.limits.control_messages_per_second * 2,
    );
    let transfers = tokio::spawn(crate::media::transfer_loop(
        shared.clone(),
        conn.clone(),
        auth.user.id,
        auth.user.role,
    ));
    let mut strikes = 0u32;
    let reason = loop {
        tokio::select! {
            frame = control_rx.recv() => match frame {
                Some(Ok(Some(msg))) => {
                    if !control_bucket.try_take() {
                        strikes += 1;
                        if strikes > 100 {
                            conn.close(close_code::PROTOCOL_ERROR.into(), b"flood");
                            break "flood";
                        }
                        shared.state.lock().send_to(session_id, &ServerMessage::Error {
                            code: ErrorCode::RateLimited,
                            message: "trop de requêtes, ralentissez".into(),
                        });
                        continue;
                    }
                    handle_message(&shared, session_id, msg);
                }
                Some(Ok(None)) | None => break "fermeture par le client",
                Some(Err(e)) => {
                    warn!(session = session_id, error = %e, "message de contrôle invalide");
                    conn.close(close_code::PROTOCOL_ERROR.into(), b"invalid control message");
                    break "erreur de protocole";
                }
            },
            _ = conn.closed() => break "connexion perdue",
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    conn.close(close_code::SHUTDOWN.into(), b"server shutting down");
                    break "arrêt du serveur";
                }
            }
        }
    };

    voice.abort();
    reader.abort();
    transfers.abort();
    unregister(&shared, session_id);
    // Laisse le temps au rédacteur de vider sa file (ex. message Kicked).
    let _ = tokio::time::timeout(Duration::from_millis(500), writer).await;
    info!(session = session_id, user = %auth.user.username, reason, "déconnexion");
    Ok(())
}

async fn reject(conn: &quinn::Connection, send: &mut quinn::SendStream, reason: RejectReason, message: &str) {
    if let Ok(frame) = encode_frame(&ServerMessage::Rejected {
        reason,
        message: message.to_string(),
    }) {
        let _ = send.write_all(&frame).await;
        let _ = send.finish();
        // Laisse le message partir avant la fermeture.
        let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
    }
    conn.close(close_code::REJECTED.into(), b"rejected");
}

async fn authenticate(
    shared: &Shared,
    ip: IpAddr,
    protocol: u32,
    username: &str,
    credentials: Credentials,
    server_password: Option<String>,
    remember: bool,
) -> Result<Authenticated, (RejectReason, String)> {
    let fail = |reason: RejectReason, message: &str| {
        shared.auth_limiter.lock().record_failure(ip);
        Err((reason, message.to_string()))
    };
    let internal = |e: anyhow::Error| {
        error!(error = %e, "erreur interne pendant l'authentification");
        (RejectReason::Malformed, "erreur interne du serveur".to_string())
    };

    if shared.auth_limiter.lock().is_blocked(ip) {
        return Err((
            RejectReason::TooManyAttempts,
            "trop de tentatives, réessayez dans une minute".into(),
        ));
    }
    if protocol != PROTOCOL_VERSION {
        return Err((
            RejectReason::ProtocolMismatch,
            format!("version de protocole {protocol} non prise en charge (serveur : {PROTOCOL_VERSION}), mettez à jour votre client"),
        ));
    }
    if let Err(e) = validate_username(username) {
        return Err((RejectReason::InvalidUsername, e.into()));
    }

    let user = match credentials {
        Credentials::Token { token } => {
            let hash = auth::hash_token(&token);
            match shared.db.find_token_user(&hash).map_err(internal)? {
                Some(u) if u.username.eq_ignore_ascii_case(username) || u.username == username => u,
                _ => return fail(RejectReason::InvalidCredentials, "session expirée, reconnectez-vous avec votre mot de passe"),
            }
        }
        Credentials::Password { password } => {
            match shared.db.find_user(username).map_err(internal)? {
                Some(u) => {
                    let hash = u.password_hash.clone();
                    let ok = tokio::task::spawn_blocking(move || auth::verify_password(&password, &hash))
                        .await
                        .unwrap_or(false);
                    if !ok {
                        return fail(RejectReason::InvalidCredentials, "nom d'utilisateur ou mot de passe incorrect");
                    }
                    u
                }
                None => {
                    let cfg = &shared.config.auth;
                    if !cfg.allow_registration {
                        tokio::task::spawn_blocking(move || auth::dummy_verify(&password)).await.ok();
                        return fail(RejectReason::RegistrationClosed, "compte inconnu et inscriptions fermées sur ce serveur");
                    }
                    if !cfg.registration_password.is_empty()
                        && server_password.as_deref() != Some(cfg.registration_password.as_str())
                    {
                        return fail(RejectReason::InvalidCredentials, "mot de passe d'inscription du serveur manquant ou incorrect");
                    }
                    if let Err(e) = auth::check_password_strength(&password) {
                        return Err((RejectReason::InvalidCredentials, e));
                    }
                    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&password))
                        .await
                        .map_err(|e| internal(e.into()))?
                        .map_err(internal)?;
                    let user = shared
                        .db
                        .create_user(username, &hash, cfg.default_role)
                        .map_err(|_| (RejectReason::InvalidCredentials, "ce nom vient d'être pris, réessayez".to_string()))?;
                    info!(user = %user.username, role = %user.role, "nouveau compte créé par inscription");
                    user
                }
            }
        }
    };

    let token = if remember {
        let token = auth::generate_token();
        let lifetime = i64::from(shared.config.auth.token_lifetime_days.max(1)) * 86_400;
        shared
            .db
            .insert_token(user.id, &auth::hash_token(&token), unix_now() + lifetime)
            .map_err(internal)?;
        Some(token)
    } else {
        None
    };
    if let Err(e) = shared.db.touch_login(user.id) {
        warn!(error = %e, "mise à jour de la dernière connexion impossible");
    }
    Ok(Authenticated { user, token })
}

fn register(
    shared: &Shared,
    state: &mut State,
    auth: &Authenticated,
    ip: IpAddr,
    conn: &quinn::Connection,
    outbox: mpsc::Sender<Arc<[u8]>>,
) -> Result<(SessionId, Welcome), String> {
    // Une même personne ne garde qu'une session : la plus récente remplace l'ancienne.
    let previous: Vec<SessionId> = state
        .sessions
        .values()
        .filter(|s| s.user_id == auth.user.id)
        .map(|s| s.user.session)
        .collect();
    for old in previous {
        if let Some(s) = state.sessions.remove(&old) {
            s.conn.close(close_code::REPLACED.into(), b"connected from another client");
            state.broadcast(&ServerMessage::UserDisconnected { session: old });
        }
    }

    let limits = &shared.config;
    if state.sessions.len() >= limits.server.max_clients {
        return Err("le serveur est complet".into());
    }
    let from_ip = state.sessions.values().filter(|s| s.ip == ip).count();
    if from_ip >= limits.limits.max_clients_per_ip {
        return Err("trop de connexions depuis votre adresse".into());
    }

    let session_id = state.next_session;
    state.next_session = state.next_session.wrapping_add(1).max(1);
    let user = UserInfo {
        session: session_id,
        username: auth.user.username.clone(),
        role: auth.user.role,
        channel: None,
        self_muted: false,
        self_deafened: false,
    };
    state.broadcast(&ServerMessage::UserConnected { user: user.clone() });
    state.sessions.insert(
        session_id,
        Session {
            user,
            user_id: auth.user.id,
            ip,
            conn: conn.clone(),
            outbox,
            can_speak: false,
        },
    );
    let welcome = Welcome {
        session: session_id,
        server_name: shared.config.server.name.clone(),
        motd: shared.config.server.motd.clone(),
        role: auth.user.role,
        token: auth.token.clone(),
        max_bitrate: shared.config.voice.max_bitrate,
        channels: state.channels.values().cloned().collect(),
        users: state.users(),
    };
    Ok((session_id, welcome))
}

fn unregister(shared: &Shared, session: SessionId) {
    let mut state = shared.state.lock();
    if state.sessions.remove(&session).is_some() {
        state.broadcast(&ServerMessage::UserDisconnected { session });
    }
}

fn handle_message(shared: &Shared, session_id: SessionId, msg: ClientMessage) {
    let mut state = shared.state.lock();
    let Some(me) = state.sessions.get(&session_id) else { return };
    let role = me.user.role;
    let error = |state: &State, code: ErrorCode, message: &str| {
        state.send_to(
            session_id,
            &ServerMessage::Error {
                code,
                message: message.into(),
            },
        );
    };

    match msg {
        ClientMessage::Hello { .. } => error(&state, ErrorCode::InvalidRequest, "déjà authentifié"),
        ClientMessage::Ping { nonce } => state.send_to(session_id, &ServerMessage::Pong { nonce }),
        ClientMessage::JoinChannel { channel } => {
            let Some(info) = state.channels.get(&channel).cloned() else {
                return error(&state, ErrorCode::NotFound, "salon introuvable");
            };
            if info.kind != ChannelKind::Voice {
                return error(&state, ErrorCode::InvalidRequest, "ce salon est un salon textuel");
            }
            if !allowed(role, Action::Join(&info)) {
                return error(&state, ErrorCode::PermissionDenied, "vous n'avez pas accès à ce salon");
            }
            let can_speak = allowed(role, Action::Speak(&info));
            if let Some(me) = state.sessions.get_mut(&session_id) {
                me.user.channel = Some(channel);
                me.can_speak = can_speak;
            }
            state.broadcast(&ServerMessage::UserMoved {
                session: session_id,
                channel: Some(channel),
            });
        }
        ClientMessage::LeaveChannel => {
            if let Some(me) = state.sessions.get_mut(&session_id) {
                me.user.channel = None;
                me.can_speak = false;
            }
            state.broadcast(&ServerMessage::UserMoved {
                session: session_id,
                channel: None,
            });
        }
        ClientMessage::SetSelfState { muted, deafened } => {
            // Un casque coupé implique un micro coupé.
            let muted = muted || deafened;
            if let Some(me) = state.sessions.get_mut(&session_id) {
                me.user.self_muted = muted;
                me.user.self_deafened = deafened;
            }
            state.broadcast(&ServerMessage::UserState {
                session: session_id,
                self_muted: muted,
                self_deafened: deafened,
            });
        }
        ClientMessage::CreateChannel { name, kind } => {
            if !allowed(role, Action::ManageChannels) {
                return error(&state, ErrorCode::PermissionDenied, "réservé aux administrateurs");
            }
            let name = name.trim().to_string();
            if let Err(e) = validate_channel_name(&name) {
                return error(&state, ErrorCode::InvalidRequest, e);
            }
            if state.channels.len() >= shared.config.limits.max_channels {
                return error(&state, ErrorCode::LimitReached, "nombre maximal de salons atteint");
            }
            match shared.db.create_channel(&name, kind, Role::Guest, Role::Guest) {
                Ok(channel) => {
                    info!(channel = %channel.name, by = session_id, "salon créé");
                    state.channels.insert(channel.id, channel.clone());
                    state.broadcast(&ServerMessage::ChannelCreated { channel });
                }
                Err(e) => {
                    error!(error = %e, "création de salon impossible");
                    error(&state, ErrorCode::InvalidRequest, "création du salon impossible");
                }
            }
        }
        ClientMessage::DeleteChannel { channel } => {
            if !allowed(role, Action::ManageChannels) {
                return error(&state, ErrorCode::PermissionDenied, "réservé aux administrateurs");
            }
            if !state.channels.contains_key(&channel) {
                return error(&state, ErrorCode::NotFound, "salon introuvable");
            }
            let files = shared.db.channel_media(channel).unwrap_or_default();
            if let Err(e) = shared.db.delete_channel(channel) {
                error!(error = %e, "suppression de salon impossible");
                return error(&state, ErrorCode::InvalidRequest, "suppression du salon impossible");
            }
            crate::media::remove_files(&shared.config, &files);
            state.channels.remove(&channel);
            let moved: Vec<SessionId> = state
                .sessions
                .values_mut()
                .filter(|s| s.user.channel == Some(channel))
                .map(|s| {
                    s.user.channel = None;
                    s.can_speak = false;
                    s.user.session
                })
                .collect();
            for session in moved {
                state.broadcast(&ServerMessage::UserMoved { session, channel: None });
            }
            state.broadcast(&ServerMessage::ChannelDeleted { channel });
            info!(channel, by = session_id, "salon supprimé");
        }
        ClientMessage::Kick { session, reason } => {
            if session == session_id {
                return error(&state, ErrorCode::InvalidRequest, "impossible de s'expulser soi-même");
            }
            let Some(target) = state.sessions.get(&session) else {
                return error(&state, ErrorCode::NotFound, "utilisateur introuvable");
            };
            if !allowed(role, Action::Kick { target: target.user.role }) {
                return error(&state, ErrorCode::PermissionDenied, "vous ne pouvez pas expulser cette personne");
            }
            let reason = reason.map(|r| r.chars().take(200).collect::<String>());
            info!(target = %target.user.username, by = session_id, "expulsion");
            state.send_to(session, &ServerMessage::Kicked { reason });
            let conn = target.conn.clone();
            // Laisse le temps au message Kicked d'être envoyé.
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(300)).await;
                conn.close(close_code::KICKED.into(), b"kicked");
            });
        }
        ClientMessage::SendMessage {
            channel,
            text,
            attachments,
        } => {
            let Some(info) = state.channels.get(&channel).cloned() else {
                return error(&state, ErrorCode::NotFound, "salon introuvable");
            };
            if info.kind != ChannelKind::Text {
                return error(&state, ErrorCode::InvalidRequest, "ce salon n'accepte pas de messages");
            }
            if !allowed(role, Action::Join(&info)) || !allowed(role, Action::Speak(&info)) {
                return error(&state, ErrorCode::PermissionDenied, "vous ne pouvez pas écrire dans ce salon");
            }
            let text = text.trim();
            if text.is_empty() && attachments.is_empty() {
                return error(&state, ErrorCode::InvalidRequest, "message vide");
            }
            if text.chars().count() > MAX_MESSAGE_CHARS {
                return error(&state, ErrorCode::InvalidRequest, "message trop long (4000 caractères maximum)");
            }
            if attachments.len() > MAX_ATTACHMENTS {
                return error(&state, ErrorCode::InvalidRequest, "trop de pièces jointes (6 maximum)");
            }
            let (user_id, author) = (me.user_id, me.user.username.clone());
            match shared.db.insert_message(channel, user_id, &author, text, &attachments) {
                Ok(message) => state.broadcast_readers(&info, &ServerMessage::MessageCreated { message }),
                Err(e) => error(&state, ErrorCode::InvalidRequest, &e.to_string()),
            }
        }
        ClientMessage::FetchMessages {
            channel,
            before,
            limit,
        } => {
            let Some(info) = state.channels.get(&channel).cloned() else {
                return error(&state, ErrorCode::NotFound, "salon introuvable");
            };
            if !allowed(role, Action::Join(&info)) {
                return error(&state, ErrorCode::PermissionDenied, "vous n'avez pas accès à ce salon");
            }
            match shared.db.messages(channel, before, limit.clamp(1, MAX_HISTORY_PAGE)) {
                Ok((messages, has_more)) => state.send_to(
                    session_id,
                    &ServerMessage::MessageHistory {
                        channel,
                        messages,
                        has_more,
                    },
                ),
                Err(e) => {
                    error!(error = %e, "lecture de l'historique impossible");
                    error(&state, ErrorCode::InvalidRequest, "historique indisponible");
                }
            }
        }
        ClientMessage::DeleteMessage { id } => {
            let user_id = me.user_id;
            let Ok(Some((channel, author))) = shared.db.message_meta(id) else {
                return error(&state, ErrorCode::NotFound, "message introuvable");
            };
            let Some(info) = state.channels.get(&channel).cloned() else {
                return error(&state, ErrorCode::NotFound, "salon introuvable");
            };
            let own = author == Some(user_id);
            if !allowed(role, Action::Join(&info)) || !(own || allowed(role, Action::ManageChannels)) {
                return error(&state, ErrorCode::PermissionDenied, "vous ne pouvez pas supprimer ce message");
            }
            match shared.db.delete_message(id) {
                Ok(files) => {
                    crate::media::remove_files(&shared.config, &files);
                    state.broadcast_readers(&info, &ServerMessage::MessageDeleted { channel, id });
                }
                Err(e) => {
                    error!(error = %e, "suppression de message impossible");
                    error(&state, ErrorCode::InvalidRequest, "suppression impossible");
                }
            }
        }
    }
}

async fn voice_loop(shared: Arc<Shared>, conn: quinn::Connection, session_id: SessionId) {
    let mut bucket = TokenBucket::new(
        shared.config.limits.voice_packets_per_second as f64,
        shared.config.limits.voice_packets_per_second / 2,
    );
    let mut targets: Vec<quinn::Connection> = Vec::new();
    while let Ok(datagram) = conn.read_datagram().await {
        if datagram.len() < VOICE_UP_HEADER
            || datagram[0] != 1
            || datagram.len() - VOICE_UP_HEADER > MAX_VOICE_PAYLOAD
            || !bucket.try_take()
        {
            continue;
        }
        targets.clear();
        {
            let state = shared.state.lock();
            let Some(me) = state.sessions.get(&session_id) else { break };
            let Some(channel) = me.user.channel else { continue };
            if !me.can_speak || me.user.self_muted {
                continue;
            }
            targets.extend(
                state
                    .sessions
                    .values()
                    .filter(|s| {
                        s.user.session != session_id
                            && s.user.channel == Some(channel)
                            && !s.user.self_deafened
                    })
                    .map(|s| s.conn.clone()),
            );
        }
        if targets.is_empty() {
            continue;
        }
        let out = Bytes::from(relay_datagram(session_id, &datagram));
        for target in &targets {
            // Datagramme non fiable : une perte est compensée côté client.
            let _ = target.send_datagram(out.clone());
        }
    }
}
