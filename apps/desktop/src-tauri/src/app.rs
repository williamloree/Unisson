//! État de l'application : paramètres, moteur audio et session réseau.

use parking_lot::Mutex;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;
use unisson_audio::{AudioEngine, Controls, InputMode, Mixer};
use unisson_client::{
    connect, ConnectError, ConnectOptions, Connection, DisconnectReason, Event, ServerView,
};
use unisson_protocol::{
    ChannelId, ChannelInfo, ClientMessage, Credentials, RejectReason, Role, ServerMessage,
    SessionId, UserInfo, Welcome,
};

use crate::ptt::PushToTalk;
use crate::settings::{AudioSettings, Settings};

/// Délais successifs entre deux tentatives de reconnexion.
const RECONNECT_DELAYS: [u64; 6] = [1, 2, 4, 8, 15, 30];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
}

#[derive(Default)]
struct Session {
    /// Incrémenté à chaque connexion/déconnexion pour invalider les tâches obsolètes.
    generation: u64,
    status: Status,
    server_id: Option<String>,
    conn: Option<Arc<Connection>>,
    view: Option<ServerView>,
    error: Option<String>,
    attempt: u32,
    /// Gardé en mémoire uniquement, le temps de la session, pour se reconnecter.
    password: Option<String>,
    last_channel: Option<ChannelId>,
}

/// État complet envoyé à l'interface à chaque changement.
#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub status: Status,
    pub server_id: Option<String>,
    pub server_name: Option<String>,
    pub motd: Option<String>,
    pub fingerprint: Option<String>,
    pub me: Option<SessionId>,
    pub role: Option<Role>,
    pub channels: Vec<ChannelInfo>,
    pub users: Vec<UserInfo>,
    pub muted: bool,
    pub deafened: bool,
    pub can_speak: bool,
    pub error: Option<String>,
    pub attempt: u32,
    pub audio_running: bool,
    pub ptt_available: bool,
}

/// Mesures envoyées ~12 fois par seconde.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Activity {
    pub speaking: Vec<SessionId>,
    pub level_db: f32,
    pub transmitting: bool,
    pub rtt_ms: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectFailure {
    /// `unknown_certificate`, `certificate_mismatch`, `credentials`, `rejected`, `error`, `cancelled`.
    pub kind: &'static str,
    pub message: String,
    pub fingerprint: Option<String>,
    pub expected: Option<String>,
}

impl ConnectFailure {
    fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            fingerprint: None,
            expected: None,
        }
    }
}

pub struct App {
    handle: AppHandle,
    settings_path: PathBuf,
    pub settings: Mutex<Settings>,
    engine: Mutex<AudioEngine>,
    controls: Arc<Controls>,
    mixer: Arc<Mutex<Mixer>>,
    session: Mutex<Session>,
    ptt: PushToTalk,
    /// Test du micro en cours (retour local).
    testing: Mutex<bool>,
}

impl App {
    pub fn new(handle: AppHandle, settings_path: PathBuf) -> Arc<Self> {
        let settings = Settings::load(&settings_path);
        let engine = AudioEngine::new();
        let controls = engine.controls().clone();
        let mixer = engine.mixer().clone();
        let ptt = PushToTalk::spawn(controls.clone());
        let app = Arc::new(Self {
            handle,
            settings_path,
            settings: Mutex::new(settings),
            engine: Mutex::new(engine),
            controls,
            mixer,
            session: Mutex::new(Session::default()),
            ptt,
            testing: Mutex::new(false),
        });
        let audio = app.settings.lock().audio.clone();
        app.apply_audio_controls(&audio);
        {
            let s = app.settings.lock();
            app.controls.set_muted(s.self_muted || s.self_deafened);
            app.controls.set_deafened(s.self_deafened);
        }
        app
    }

    pub fn save_settings(&self) {
        if let Err(e) = self.settings.lock().save(&self.settings_path) {
            tracing::error!(error = %e, "enregistrement des paramètres impossible");
            self.notice("error", "Impossible d'enregistrer les paramètres");
        }
    }

    pub fn notice(&self, level: &str, message: &str) {
        let _ = self.handle.emit(
            "notice",
            serde_json::json!({ "level": level, "message": message }),
        );
    }

    pub fn snapshot(&self) -> Snapshot {
        let session = self.session.lock();
        let settings = self.settings.lock();
        let view = session.view.as_ref();
        Snapshot {
            status: session.status,
            server_id: session.server_id.clone(),
            server_name: view.map(|v| v.server_name.clone()),
            motd: view.map(|v| v.motd.clone()).filter(|m| !m.is_empty()),
            fingerprint: session.conn.as_ref().map(|c| c.fingerprint.clone()),
            me: view.map(|v| v.session),
            role: view.and_then(|v| v.role),
            channels: view.map(|v| v.channels.clone()).unwrap_or_default(),
            users: view.map(|v| v.users.clone()).unwrap_or_default(),
            muted: settings.self_muted || settings.self_deafened,
            deafened: settings.self_deafened,
            can_speak: view.is_some_and(ServerView::can_speak),
            error: session.error.clone(),
            attempt: session.attempt,
            audio_running: self.engine.lock().is_running(),
            ptt_available: self.ptt.available(),
        }
    }

    pub fn emit_state(&self) {
        let snapshot = self.snapshot();
        // N'émet la voix que dans un salon où l'on a le droit de parler.
        self.controls.set_transmit_allowed(snapshot.can_speak);
        let _ = self.handle.emit("state", snapshot);
    }

    pub fn activity(&self) -> Option<Activity> {
        if !self.engine.lock().is_running() {
            return None;
        }
        let (me, rtt) = {
            let session = self.session.lock();
            (
                session.view.as_ref().map(|v| v.session),
                session.conn.as_ref().map(|c| c.rtt().as_millis() as u32),
            )
        };
        let transmitting = self.controls.transmitting();
        let mut speaking = self.mixer.lock().speaking();
        if let (true, Some(me)) = (transmitting, me) {
            speaking.push(me);
        }
        Some(Activity {
            speaking,
            level_db: self.controls.level_db(),
            transmitting,
            rtt_ms: rtt,
        })
    }

    /// Un périphérique a disparu : on rouvre les périphériques configurés (ou par défaut).
    pub fn recover_devices_if_needed(&self) {
        if !self.controls.take_device_error() {
            return;
        }
        let mut engine = self.engine.lock();
        if !engine.is_running() {
            return;
        }
        self.notice("warning", "Périphérique audio perdu, réouverture…");
        let audio = self.settings.lock().audio.clone();
        let report = engine.start(audio.input_device.as_deref(), audio.output_device.as_deref());
        drop(engine);
        self.report_audio(&report);
    }

    fn report_audio(&self, report: &unisson_audio::StartReport) {
        if let Err(e) = &report.input {
            self.notice("error", &format!("Micro indisponible : {e}"));
        }
        if let Err(e) = &report.output {
            self.notice("error", &format!("Sortie audio indisponible : {e}"));
        }
    }

    pub fn apply_audio_controls(&self, audio: &AudioSettings) {
        let c = &self.controls;
        c.set_mode(audio.mode);
        c.set_vad_threshold_db(audio.vad_threshold_db);
        c.set_noise_suppression(audio.noise_suppression);
        c.set_input_gain(audio.input_gain);
        c.set_output_volume(audio.output_volume);
        let max = self
            .session
            .lock()
            .view
            .as_ref()
            .map(|v| v.max_bitrate)
            .unwrap_or(u32::MAX);
        c.set_bitrate(audio.bitrate.min(max));
        self.ptt
            .configure(audio.mode == InputMode::PushToTalk, &audio.ptt_key);
    }

    /// Applique de nouveaux réglages audio ; rouvre les périphériques s'ils ont changé.
    pub fn update_audio(&self, audio: AudioSettings) {
        let devices_changed = {
            let mut settings = self.settings.lock();
            let changed = settings.audio.input_device != audio.input_device
                || settings.audio.output_device != audio.output_device;
            settings.audio = audio.clone();
            changed
        };
        self.save_settings();
        self.apply_audio_controls(&audio);
        if devices_changed {
            let mut engine = self.engine.lock();
            if engine.is_running() {
                let report = engine.start(audio.input_device.as_deref(), audio.output_device.as_deref());
                drop(engine);
                self.report_audio(&report);
            }
        }
    }

    fn start_engine(&self) {
        let mut engine = self.engine.lock();
        if engine.is_running() {
            return;
        }
        let audio = self.settings.lock().audio.clone();
        let report = engine.start(audio.input_device.as_deref(), audio.output_device.as_deref());
        drop(engine);
        self.report_audio(&report);
    }

    fn stop_engine_unless_testing(&self) {
        if !*self.testing.lock() {
            self.engine.lock().stop();
        }
    }

    /// Test du micro : on s'entend soi-même ; rien n'est émis pendant ce temps.
    pub fn set_audio_test(&self, enabled: bool) {
        *self.testing.lock() = enabled;
        self.controls.set_loopback(enabled);
        if enabled {
            self.start_engine();
        } else {
            self.mixer.lock().remove(unisson_audio::LOOPBACK_SESSION);
            let connected = self.session.lock().conn.is_some();
            if !connected {
                self.engine.lock().stop();
            }
        }
        self.emit_state();
    }

    /// Connexion active (pour les transferts d'images, hors verrou).
    pub fn connection(&self) -> Result<Arc<Connection>, String> {
        self.session
            .lock()
            .conn
            .clone()
            .ok_or_else(|| "non connecté".to_string())
    }

    pub fn send(&self, msg: ClientMessage) -> Result<(), String> {
        let session = self.session.lock();
        match &session.conn {
            Some(conn) if conn.send(msg) => Ok(()),
            Some(_) => Err("connexion saturée ou fermée".into()),
            None => Err("non connecté".into()),
        }
    }

    pub fn set_self_state(&self, muted: bool, deafened: bool) {
        {
            let mut s = self.settings.lock();
            s.self_muted = muted;
            s.self_deafened = deafened;
        }
        self.save_settings();
        self.controls.set_muted(muted || deafened);
        self.controls.set_deafened(deafened);
        let _ = self.send(ClientMessage::SetSelfState { muted, deafened });
        self.emit_state();
    }

    fn apply_user_audio(&self, server_id: &str, users: &[UserInfo]) {
        let settings = self.settings.lock();
        let mut mixer = self.mixer.lock();
        for u in users {
            if let Some(a) = settings.user_audio.get(&Settings::user_key(server_id, &u.username)) {
                mixer.set_volume(u.session, a.volume);
                mixer.set_muted(u.session, a.muted);
            }
        }
    }

    pub fn set_user_audio(&self, username: &str, volume: f32, muted: bool) {
        let (server_id, sessions) = {
            let session = self.session.lock();
            let Some(server_id) = session.server_id.clone() else { return };
            let sessions: Vec<SessionId> = session
                .view
                .as_ref()
                .map(|v| {
                    v.users
                        .iter()
                        .filter(|u| u.username.eq_ignore_ascii_case(username))
                        .map(|u| u.session)
                        .collect()
                })
                .unwrap_or_default();
            (server_id, sessions)
        };
        {
            let mut mixer = self.mixer.lock();
            for s in sessions {
                mixer.set_volume(s, volume);
                mixer.set_muted(s, muted);
            }
        }
        self.settings.lock().user_audio.insert(
            Settings::user_key(&server_id, username),
            crate::settings::UserAudio {
                volume: volume.clamp(0.0, 2.0),
                muted,
            },
        );
        self.save_settings();
    }

    fn options_for(&self, server_id: &str, password: Option<String>) -> Result<ConnectOptions, ConnectFailure> {
        let settings = self.settings.lock();
        let entry = settings
            .server(server_id)
            .ok_or_else(|| ConnectFailure::new("error", "serveur inconnu"))?;
        let credentials = match (password, &entry.token) {
            (Some(password), _) => Credentials::Password { password },
            (None, Some(token)) => Credentials::Token { token: token.clone() },
            (None, None) => return Err(ConnectFailure::new("credentials", "mot de passe requis")),
        };
        let mut options = ConnectOptions::new(entry.address.clone(), entry.username.clone(), credentials);
        options.pinned_fingerprint = entry.fingerprint.clone();
        options.client_name = format!("unisson-desktop/{}", env!("CARGO_PKG_VERSION"));
        Ok(options)
    }

    /// Coupe la session en cours (sans reconnexion).
    pub fn disconnect(&self) {
        let conn = {
            let mut session = self.session.lock();
            session.generation += 1;
            session.status = Status::Disconnected;
            session.attempt = 0;
            session.password = None;
            session.view = None;
            session.error = None;
            session.last_channel = None;
            session.conn.take()
        };
        if let Some(conn) = conn {
            conn.close();
        }
        self.engine.lock().set_sink(None);
        self.mixer.lock().clear();
        self.stop_engine_unless_testing();
        self.emit_state();
    }

    pub async fn connect(
        self: &Arc<Self>,
        server_id: String,
        password: Option<String>,
        server_password: Option<String>,
        remember: bool,
        trust: Option<String>,
    ) -> Result<(), ConnectFailure> {
        self.disconnect();
        let mut options = self.options_for(&server_id, password.clone())?;
        if trust.is_some() {
            options.pinned_fingerprint = trust.clone();
        }
        options.server_password = server_password.filter(|p| !p.is_empty());
        options.remember = remember;
        let used_token = matches!(options.credentials, Credentials::Token { .. });

        let generation = {
            let mut session = self.session.lock();
            session.generation += 1;
            session.status = Status::Connecting;
            session.server_id = Some(server_id.clone());
            session.generation
        };
        self.emit_state();

        let result = connect(options).await;
        if self.session.lock().generation != generation {
            if let Ok((conn, _, _)) = &result {
                conn.close();
            }
            return Err(ConnectFailure::new("cancelled", "connexion annulée"));
        }
        match result {
            Ok((conn, welcome, events)) => {
                {
                    let mut settings = self.settings.lock();
                    settings.last_server = Some(server_id.clone());
                    if let Some(entry) = settings.server_mut(&server_id) {
                        entry.fingerprint = Some(conn.fingerprint.clone());
                        if let Some(token) = &welcome.token {
                            entry.token = Some(token.clone());
                        } else if !remember && !used_token {
                            entry.token = None;
                        }
                    }
                }
                self.save_settings();
                self.on_connected(generation, conn, welcome, events, password);
                Ok(())
            }
            Err(e) => {
                let failure = self.failure(&server_id, e, used_token);
                {
                    let mut session = self.session.lock();
                    session.status = Status::Disconnected;
                    session.error = matches!(failure.kind, "error" | "rejected").then(|| failure.message.clone());
                }
                self.emit_state();
                Err(failure)
            }
        }
    }

    fn failure(&self, server_id: &str, e: ConnectError, used_token: bool) -> ConnectFailure {
        match e {
            ConnectError::UnknownCertificate { fingerprint } => ConnectFailure {
                kind: "unknown_certificate",
                message: "Certificat du serveur inconnu".into(),
                fingerprint: Some(fingerprint),
                expected: None,
            },
            ConnectError::CertificateMismatch { expected, actual } => ConnectFailure {
                kind: "certificate_mismatch",
                message: "Le certificat du serveur a changé".into(),
                fingerprint: Some(actual),
                expected: Some(expected),
            },
            ConnectError::Rejected {
                reason: RejectReason::InvalidCredentials,
                message,
            } => {
                if used_token {
                    if let Some(entry) = self.settings.lock().server_mut(server_id) {
                        entry.token = None;
                    }
                    self.save_settings();
                }
                ConnectFailure::new("credentials", message)
            }
            ConnectError::Rejected { message, .. } => ConnectFailure::new("rejected", message),
            other => ConnectFailure::new("error", other.to_string()),
        }
    }

    fn on_connected(
        self: &Arc<Self>,
        generation: u64,
        conn: Connection,
        welcome: Welcome,
        events: mpsc::Receiver<Event>,
        password: Option<String>,
    ) {
        let conn = Arc::new(conn);
        let view = ServerView::from_welcome(&welcome);
        let saved_channel = {
            let session_server = self.session.lock().server_id.clone().unwrap_or_default();
            self.settings.lock().last_channels.get(&session_server).copied()
        };
        let (server_id, rejoin) = {
            let mut session = self.session.lock();
            // Reconnexion : salon de la session ; sinon, dernier salon mémorisé.
            if session.last_channel.is_none() {
                session.last_channel = saved_channel;
            }
            session.conn = Some(conn.clone());
            session.status = Status::Connected;
            session.attempt = 0;
            session.error = None;
            if password.is_some() {
                session.password = password;
            }
            let rejoin = session
                .last_channel
                .filter(|c| view.channel(*c).is_some());
            session.view = Some(view.clone());
            (session.server_id.clone().unwrap_or_default(), rejoin)
        };

        self.mixer.lock().clear();
        self.apply_user_audio(&server_id, &view.users);
        let audio = self.settings.lock().audio.clone();
        self.apply_audio_controls(&audio);
        self.start_engine();
        let voice = conn.voice_sender();
        self.engine
            .lock()
            .set_sink(Some(Arc::new(move |p| voice.send(&p))));

        let (muted, deafened) = {
            let s = self.settings.lock();
            (s.self_muted, s.self_deafened)
        };
        if muted || deafened {
            conn.send(ClientMessage::SetSelfState { muted, deafened });
        }
        if let Some(channel) = rejoin {
            conn.send(ClientMessage::JoinChannel { channel });
        }
        self.emit_state();

        let app = self.clone();
        tauri::async_runtime::spawn(async move { app.event_loop(generation, events).await });
    }

    async fn event_loop(self: Arc<Self>, generation: u64, mut events: mpsc::Receiver<Event>) {
        while let Some(event) = events.recv().await {
            if self.session.lock().generation != generation {
                return;
            }
            match event {
                Event::Voice(packet) => self.mixer.lock().push(packet),
                Event::Message(msg) => self.on_message(msg),
                Event::Disconnected(reason) => {
                    self.on_disconnected(generation, reason).await;
                    return;
                }
            }
        }
    }

    fn on_message(&self, msg: ServerMessage) {
        match &msg {
            ServerMessage::Error { message, .. } => {
                self.notice("error", message);
                return;
            }
            // La messagerie est gérée par l'interface (cache par salon).
            ServerMessage::MessageCreated { .. }
            | ServerMessage::MessageDeleted { .. }
            | ServerMessage::MessageHistory { .. } => {
                let _ = self.handle.emit("chat", &msg);
                return;
            }
            ServerMessage::Pong { .. } | ServerMessage::Kicked { .. } => return,
            _ => {}
        }
        let mut new_user = None;
        let mut remember_channel = None;
        {
            let mut session = self.session.lock();
            let server_id = session.server_id.clone().unwrap_or_default();
            let Some(view) = session.view.as_mut() else { return };
            view.apply(&msg);
            let me = view.session;
            match &msg {
                ServerMessage::UserConnected { user } => new_user = Some((server_id, user.clone())),
                ServerMessage::UserDisconnected { session: s } => self.mixer.lock().remove(*s),
                ServerMessage::UserMoved { session: s, channel } if *s == me => {
                    session.last_channel = *channel;
                    remember_channel = Some((server_id.clone(), *channel));
                }
                _ => {}
            }
        }
        if let Some((server_id, user)) = new_user {
            self.apply_user_audio(&server_id, &[user]);
        }
        if let Some((server_id, channel)) = remember_channel {
            let changed = {
                let mut settings = self.settings.lock();
                let previous = match channel {
                    Some(c) => settings.last_channels.insert(server_id, c),
                    None => settings.last_channels.remove(&server_id),
                };
                previous != channel
            };
            if changed {
                self.save_settings();
            }
        }
        self.emit_state();
    }

    async fn on_disconnected(self: &Arc<Self>, generation: u64, reason: DisconnectReason) {
        self.engine.lock().set_sink(None);
        self.mixer.lock().clear();
        let server_id = {
            let mut session = self.session.lock();
            session.conn = None;
            session.server_id.clone()
        };
        tracing::info!(?reason, "déconnecté");

        if reason.should_reconnect() {
            if let Some(server_id) = server_id {
                self.reconnect(generation, &server_id).await;
                return;
            }
        }
        let message = match reason {
            DisconnectReason::Kicked(Some(r)) => format!("Vous avez été expulsé : {r}"),
            DisconnectReason::Kicked(None) => "Vous avez été expulsé du serveur".into(),
            DisconnectReason::Replaced => "Session ouverte depuis un autre appareil".into(),
            DisconnectReason::ServerShutdown => "Le serveur s'est arrêté".into(),
            DisconnectReason::Lost(r) => format!("Connexion perdue : {r}"),
            DisconnectReason::Closed => String::new(),
        };
        self.end_session(generation, (!message.is_empty()).then_some(message));
    }

    fn end_session(&self, generation: u64, error: Option<String>) {
        {
            let mut session = self.session.lock();
            if session.generation != generation {
                return;
            }
            session.status = Status::Disconnected;
            session.view = None;
            session.conn = None;
            session.password = None;
            session.attempt = 0;
            session.error = error;
        }
        self.stop_engine_unless_testing();
        self.emit_state();
    }

    /// Reconnexion avec attente croissante. Renvoie `true` en cas de succès.
    async fn reconnect(self: &Arc<Self>, generation: u64, server_id: &str) -> bool {
        for (attempt, delay) in RECONNECT_DELAYS.iter().chain(std::iter::repeat(&30)).enumerate() {
            {
                let mut session = self.session.lock();
                if session.generation != generation {
                    return false;
                }
                session.status = Status::Reconnecting;
                session.attempt = attempt as u32 + 1;
                session.error = Some(format!("Connexion perdue, nouvelle tentative dans {delay} s"));
            }
            self.emit_state();
            tokio::time::sleep(Duration::from_secs(*delay)).await;
            if self.session.lock().generation != generation {
                return false;
            }

            let password = self.session.lock().password.clone();
            let options = match self.options_for(server_id, password.clone()) {
                Ok(o) => o,
                Err(f) => {
                    self.end_session(generation, Some(f.message));
                    return false;
                }
            };
            let used_token = matches!(options.credentials, Credentials::Token { .. });
            match connect(options).await {
                Ok((conn, welcome, events)) => {
                    if self.session.lock().generation != generation {
                        conn.close();
                        return false;
                    }
                    if let Some(token) = &welcome.token {
                        if let Some(e) = self.settings.lock().server_mut(server_id) {
                            e.token = Some(token.clone());
                        }
                        self.save_settings();
                    }
                    self.notice("info", "Reconnecté");
                    self.on_connected(generation, conn, welcome, events, password);
                    return true;
                }
                Err(ConnectError::Unreachable(_) | ConnectError::Timeout) => continue,
                Err(e) => {
                    let failure = self.failure(server_id, e, used_token);
                    self.end_session(generation, Some(failure.message));
                    return false;
                }
            }
        }
        false
    }
}
