//! Client desktop Unisson (Tauri 2).
//!
//! Le cœur réseau et audio est en Rust ; l'interface Svelte pilote l'application
//! via les commandes ci-dessous et reçoit les événements `state`, `activity`
//! et `notice`.

mod app;
mod ptt;
mod settings;

use app::{App, ConnectFailure, Snapshot};
use serde::Deserialize;
use settings::{Appearance, AudioSettings, ServerEntry, SettingsView};
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager, State};
use unisson_audio::DeviceList;
use unisson_protocol::{
    validate_channel_name, validate_username, Attachment, ChannelId, ChannelKind, ClientMessage,
    MessageId, SessionId,
};

type AppState<'a> = State<'a, Arc<App>>;

#[tauri::command]
fn get_state(app: AppState<'_>) -> Snapshot {
    app.snapshot()
}

#[tauri::command]
fn get_settings(app: AppState<'_>) -> SettingsView {
    app.settings.lock().view()
}

#[tauri::command]
fn list_audio_devices() -> DeviceList {
    unisson_audio::list_devices()
}

#[derive(Deserialize)]
struct ServerForm {
    id: Option<String>,
    label: String,
    address: String,
    username: String,
}

#[tauri::command]
fn save_server(app: AppState<'_>, form: ServerForm) -> Result<SettingsView, String> {
    let address = form.address.trim().to_string();
    let username = form.username.trim().to_string();
    if address.is_empty() {
        return Err("Adresse requise".into());
    }
    validate_username(&username).map_err(|e| format!("Nom d'utilisateur : {e}"))?;
    let label = match form.label.trim() {
        "" => address.clone(),
        l => l.to_string(),
    };
    {
        let mut settings = app.settings.lock();
        match form.id.as_deref().and_then(|id| settings.server_mut(id)) {
            Some(entry) => {
                // Changer d'adresse ou de compte invalide la confiance et la session mémorisées.
                if entry.address != address {
                    entry.fingerprint = None;
                    entry.token = None;
                }
                if !entry.username.eq_ignore_ascii_case(&username) {
                    entry.token = None;
                }
                entry.label = label;
                entry.address = address;
                entry.username = username;
            }
            None => {
                let id = format!("{:016x}", rand::random::<u64>());
                settings.servers.push(ServerEntry {
                    id,
                    label,
                    address,
                    username,
                    fingerprint: None,
                    token: None,
                });
            }
        }
    }
    app.save_settings();
    Ok(app.settings.lock().view())
}

#[tauri::command]
fn delete_server(app: AppState<'_>, id: String) -> SettingsView {
    if app.snapshot().server_id.as_deref() == Some(id.as_str()) {
        app.disconnect();
    }
    {
        let mut settings = app.settings.lock();
        settings.servers.retain(|s| s.id != id);
        settings.user_audio.retain(|k, _| !k.starts_with(&format!("{id}/")));
        settings.last_channels.remove(&id);
        if settings.last_server.as_deref() == Some(id.as_str()) {
            settings.last_server = None;
        }
    }
    app.save_settings();
    app.settings.lock().view()
}

#[tauri::command]
fn forget_login(app: AppState<'_>, id: String) -> SettingsView {
    if let Some(entry) = app.settings.lock().server_mut(&id) {
        entry.token = None;
    }
    app.save_settings();
    app.settings.lock().view()
}

#[tauri::command]
fn update_audio(app: AppState<'_>, audio: AudioSettings) -> SettingsView {
    app.update_audio(audio);
    app.settings.lock().view()
}

#[tauri::command]
fn update_appearance(app: AppState<'_>, appearance: Appearance) -> SettingsView {
    app.settings.lock().appearance = appearance;
    app.save_settings();
    app.settings.lock().view()
}

#[derive(Deserialize)]
struct ConnectRequest {
    server_id: String,
    password: Option<String>,
    server_password: Option<String>,
    #[serde(default)]
    remember: bool,
    /// Empreinte acceptée par l'utilisateur pour ce serveur.
    trust: Option<String>,
}

#[tauri::command]
async fn connect(app: AppState<'_>, request: ConnectRequest) -> Result<(), ConnectFailure> {
    let app = app.inner().clone();
    app.connect(
        request.server_id,
        request.password.filter(|p| !p.is_empty()),
        request.server_password,
        request.remember,
        request.trust,
    )
    .await
}

#[tauri::command]
fn disconnect(app: AppState<'_>) {
    app.disconnect();
}

#[tauri::command]
fn join_channel(app: AppState<'_>, channel: ChannelId) -> Result<(), String> {
    app.send(ClientMessage::JoinChannel { channel })
}

#[tauri::command]
fn leave_channel(app: AppState<'_>) -> Result<(), String> {
    app.send(ClientMessage::LeaveChannel)
}

#[tauri::command]
fn set_self_state(app: AppState<'_>, muted: bool, deafened: bool) {
    app.set_self_state(muted, deafened);
}

#[tauri::command]
fn get_user_audio(app: AppState<'_>, username: String) -> settings::UserAudio {
    let server = app.snapshot().server_id.unwrap_or_default();
    app.settings
        .lock()
        .user_audio
        .get(&settings::Settings::user_key(&server, &username))
        .copied()
        .unwrap_or(settings::UserAudio {
            volume: 1.0,
            muted: false,
        })
}

#[tauri::command]
fn set_user_audio(app: AppState<'_>, username: String, volume: f32, muted: bool) {
    app.set_user_audio(&username, volume, muted);
}

#[tauri::command]
fn create_channel(app: AppState<'_>, name: String, kind: ChannelKind) -> Result<(), String> {
    let name = name.trim().to_string();
    validate_channel_name(&name)?;
    app.send(ClientMessage::CreateChannel { name, kind })
}

#[tauri::command]
fn send_message(app: AppState<'_>, channel: ChannelId, text: String, attachments: Vec<String>) -> Result<(), String> {
    if text.trim().is_empty() && attachments.is_empty() {
        return Ok(());
    }
    app.send(ClientMessage::SendMessage {
        channel,
        text,
        attachments,
    })
}

#[tauri::command]
fn fetch_messages(app: AppState<'_>, channel: ChannelId, before: Option<MessageId>) -> Result<(), String> {
    app.send(ClientMessage::FetchMessages {
        channel,
        before,
        limit: 50,
    })
}

#[tauri::command]
fn delete_message(app: AppState<'_>, id: MessageId) -> Result<(), String> {
    app.send(ClientMessage::DeleteMessage { id })
}

/// Décode un en-tête encodé avec `encodeURIComponent`.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(b) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Corps binaire : l'image ; en-têtes `x-filename` et `x-mime`.
#[tauri::command]
async fn upload_image(app: AppState<'_>, request: tauri::ipc::Request<'_>) -> Result<Attachment, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("contenu binaire attendu".into());
    };
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(percent_decode)
            .unwrap_or_default()
    };
    let (filename, mime, data) = (header("x-filename"), header("x-mime"), data.clone());
    let conn = app.connection()?;
    conn.upload(&filename, &mime, &data).await
}

#[tauri::command]
async fn get_media(app: AppState<'_>, id: String) -> Result<tauri::ipc::Response, String> {
    let conn = app.connection()?;
    let (_, data) = conn.download(&id).await?;
    Ok(tauri::ipc::Response::new(data))
}

#[tauri::command]
fn delete_channel(app: AppState<'_>, channel: ChannelId) -> Result<(), String> {
    app.send(ClientMessage::DeleteChannel { channel })
}

#[tauri::command]
fn kick(app: AppState<'_>, session: SessionId, reason: Option<String>) -> Result<(), String> {
    app.send(ClientMessage::Kick {
        session,
        reason: reason.filter(|r| !r.trim().is_empty()),
    })
}

#[tauri::command]
fn audio_test(app: AppState<'_>, enabled: bool) {
    app.set_audio_test(enabled);
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,quinn=warn,rustls=warn")),
        )
        .init();

    tauri::Builder::default()
        // Mises à jour signées depuis les releases GitHub (voir docs/releasing.md).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|tauri_app| {
            let dir = tauri_app.path().app_config_dir()?;
            let app = App::new(tauri_app.handle().clone(), dir.join("settings.json"));
            tauri_app.manage(app.clone());

            // Indicateurs de parole et niveau du micro, ~12 fois par seconde.
            let handle = tauri_app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_millis(80));
                let mut last = None;
                loop {
                    tick.tick().await;
                    app.recover_devices_if_needed();
                    let activity = app.activity();
                    if activity != last {
                        let _ = handle.emit("activity", &activity);
                        last = activity;
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            get_settings,
            list_audio_devices,
            save_server,
            delete_server,
            forget_login,
            update_audio,
            update_appearance,
            connect,
            disconnect,
            join_channel,
            leave_channel,
            set_self_state,
            get_user_audio,
            set_user_audio,
            create_channel,
            delete_channel,
            kick,
            audio_test,
            send_message,
            fetch_messages,
            delete_message,
            upload_image,
            get_media,
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de Unisson");
}
