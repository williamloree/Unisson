//! `unisson-probe` : client sans interface pour tester un serveur.
//!
//! - `talk`   : émet une tonalité (ou le micro avec `--mic`) dans un salon ;
//! - `listen` : reçoit la voix d'un salon, affiche des statistiques et peut la jouer ;
//! - `bench`  : simule N clients et mesure perte, latence et consommation du serveur.

mod bench;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use std::sync::Arc;
use std::time::{Duration, Instant};
use unisson_audio::codec::Encoder;
use unisson_audio::AudioEngine;
use unisson_client::{connect, ConnectError, ConnectOptions, Connection, Event, ServerView};
use unisson_protocol::{ClientMessage, Credentials, VoiceUp, DEFAULT_BITRATE, FRAME_SAMPLES, SAMPLE_RATE};

#[derive(Parser)]
#[command(name = "unisson-probe", version, about = "Client de test Unisson")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args, Clone)]
pub struct ServerArgs {
    /// Adresse du serveur (hôte[:port]).
    #[arg(short, long, default_value = "127.0.0.1:9987")]
    server: String,
    /// Empreinte attendue du certificat (voir `unisson-server fingerprint`).
    #[arg(long, conflicts_with = "insecure")]
    fingerprint: Option<String>,
    /// Accepte n'importe quel certificat (tests locaux uniquement).
    #[arg(long)]
    insecure: bool,
    /// Mot de passe d'inscription du serveur, si nécessaire.
    #[arg(long)]
    server_password: Option<String>,
}

#[derive(Args)]
struct UserArgs {
    #[arg(short, long)]
    user: String,
    #[arg(short, long, env = "UNISSON_PASSWORD")]
    password: String,
    /// Salon à rejoindre (nom). Par défaut : le premier.
    #[arg(short, long)]
    channel: Option<String>,
    /// Demande un jeton de reconnexion et l'affiche (pour des scripts).
    #[arg(long)]
    remember: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Émet une tonalité de test ou le micro.
    Talk {
        #[command(flatten)]
        server: ServerArgs,
        #[command(flatten)]
        user: UserArgs,
        /// Durée en secondes.
        #[arg(long, default_value_t = 10)]
        seconds: u64,
        /// Fréquence de la tonalité (Hz).
        #[arg(long, default_value_t = 440.0)]
        tone: f32,
        /// Utilise le micro (avec activation vocale) au lieu de la tonalité.
        #[arg(long)]
        mic: bool,
    },
    /// Écoute un salon.
    Listen {
        #[command(flatten)]
        server: ServerArgs,
        #[command(flatten)]
        user: UserArgs,
        /// Durée en secondes (0 : jusqu'à Ctrl+C).
        #[arg(long, default_value_t = 0)]
        seconds: u64,
        /// Joue la voix reçue sur la sortie audio par défaut.
        #[arg(long)]
        play: bool,
    },
    /// Banc de charge : N clients synthétiques.
    Bench(bench::BenchArgs),
    /// Publie un message (et éventuellement une image) dans un salon textuel.
    Say {
        #[command(flatten)]
        server: ServerArgs,
        #[arg(short, long)]
        user: String,
        #[arg(short, long, env = "UNISSON_PASSWORD")]
        password: String,
        /// Salon textuel (nom).
        #[arg(short, long)]
        channel: String,
        /// Texte du message.
        text: String,
        /// Image à joindre.
        #[arg(long)]
        image: Option<std::path::PathBuf>,
    },
}

async fn say(
    server: ServerArgs,
    user: String,
    password: String,
    channel: String,
    text: String,
    image: Option<std::path::PathBuf>,
) -> Result<()> {
    let (conn, welcome, mut events) = connect(options(&server, &user, &password)).await.map_err(explain)?;
    let view = ServerView::from_welcome(&welcome);
    let target = view
        .channel_by_name(&channel)
        .filter(|c| c.kind == unisson_protocol::ChannelKind::Text)
        .with_context(|| format!("salon textuel « {channel} » introuvable"))?
        .id;
    let mut attachments = Vec::new();
    if let Some(path) = image {
        let data = std::fs::read(&path).with_context(|| format!("lecture de {}", path.display()))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let attachment = conn.upload(&name, "", &data).await.map_err(anyhow::Error::msg)?;
        attachments.push(attachment.id);
    }
    conn.send(ClientMessage::SendMessage { channel: target, text, attachments });
    // Attend l'écho du serveur pour confirmer la publication.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        match tokio::time::timeout_at(deadline, events.recv()).await {
            Ok(Some(Event::Message(unisson_protocol::ServerMessage::MessageCreated { message }))) if message.author.eq_ignore_ascii_case(&user) => {
                println!("message {} publié dans #{channel}", message.id);
                break;
            }
            Ok(Some(Event::Message(unisson_protocol::ServerMessage::Error { message, .. }))) => bail!(message),
            Ok(Some(_)) => {}
            _ => bail!("pas de confirmation du serveur"),
        }
    }
    conn.close_and_wait().await;
    Ok(())
}

pub fn options(server: &ServerArgs, user: &str, password: &str) -> ConnectOptions {
    let mut o = ConnectOptions::new(
        server.server.clone(),
        user,
        Credentials::Password {
            password: password.into(),
        },
    );
    o.pinned_fingerprint = server.fingerprint.clone();
    o.insecure_accept_any_certificate = server.insecure;
    o.server_password = server.server_password.clone();
    o.client_name = format!("unisson-probe/{}", env!("CARGO_PKG_VERSION"));
    o
}

pub fn explain(e: ConnectError) -> anyhow::Error {
    match e {
        ConnectError::UnknownCertificate { fingerprint } => anyhow::anyhow!(
            "certificat inconnu, empreinte {fingerprint}\n  vérifiez-la avec `unisson-server fingerprint` puis relancez avec --fingerprint {fingerprint}"
        ),
        other => anyhow::anyhow!(other),
    }
}

async fn join(
    server: &ServerArgs,
    user: &UserArgs,
) -> Result<(Connection, ServerView, tokio::sync::mpsc::Receiver<Event>)> {
    let mut opts = options(server, &user.user, &user.password);
    opts.remember = user.remember;
    let (conn, welcome, mut events) = connect(opts).await.map_err(explain)?;
    if let Some(token) = &welcome.token {
        println!("jeton : {token}");
    }
    let mut view = ServerView::from_welcome(&welcome);
    let voice = |c: &&unisson_protocol::ChannelInfo| c.kind == unisson_protocol::ChannelKind::Voice;
    let channel = match &user.channel {
        Some(name) => view
            .channels
            .iter()
            .filter(voice)
            .find(|c| c.name.eq_ignore_ascii_case(name))
            .with_context(|| format!("salon vocal « {name} » introuvable"))?
            .clone(),
        None => view
            .channels
            .iter()
            .find(voice)
            .context("aucun salon vocal sur ce serveur")?
            .clone(),
    };
    conn.send(ClientMessage::JoinChannel { channel: channel.id });
    let deadline = Instant::now() + Duration::from_secs(5);
    while view.my_channel() != Some(channel.id) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(remaining, events.recv()).await {
            Ok(Some(Event::Message(unisson_protocol::ServerMessage::Error { message, .. }))) => {
                bail!("impossible de rejoindre « {} » : {message}", channel.name)
            }
            Ok(Some(Event::Message(m))) => {
                view.apply(&m);
            }
            Ok(Some(_)) => {}
            _ => bail!("pas de réponse du serveur"),
        }
    }
    println!(
        "connecté à « {} » en tant que {} ({}), salon « {} »",
        view.server_name,
        user.user,
        view.role.map(|r| r.as_str()).unwrap_or("?"),
        channel.name
    );
    Ok((conn, view, events))
}

async fn talk(server: ServerArgs, user: UserArgs, seconds: u64, tone: f32, mic: bool) -> Result<()> {
    let (conn, view, _events) = join(&server, &user).await?;
    if !view.can_speak() {
        bail!("vous n'avez pas le droit de parler dans ce salon");
    }
    if mic {
        let mut engine = AudioEngine::new();
        let voice = conn.voice_sender();
        engine.set_sink(Some(Arc::new(move |p: VoiceUp| voice.send(&p))));
        let report = engine.start(None, None);
        let input = report.input.map_err(anyhow::Error::msg)?;
        println!("micro : {input} — parlez ({seconds} s)");
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let c = engine.controls();
            print!("\rniveau {:>6.1} dBFS  {}   ", c.level_db(), if c.transmitting() { "● émission" } else { "○" });
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }
        println!();
        engine.stop();
    } else {
        let mut encoder = Encoder::new(DEFAULT_BITRATE)?;
        let mut phase = 0f32;
        let frames = seconds * 50;
        let mut interval = tokio::time::interval(Duration::from_millis(20));
        println!("émission d'une tonalité de {tone} Hz pendant {seconds} s");
        for i in 0..frames {
            interval.tick().await;
            let frame: Vec<f32> = (0..FRAME_SAMPLES)
                .map(|_| {
                    phase = (phase + 2.0 * std::f32::consts::PI * tone / SAMPLE_RATE as f32) % (2.0 * std::f32::consts::PI);
                    0.3 * phase.sin()
                })
                .collect();
            conn.send_voice(&VoiceUp {
                seq: i as u16,
                end: i + 1 == frames,
                payload: encoder.encode(&frame)?,
            });
        }
    }
    conn.close_and_wait().await;
    Ok(())
}

async fn listen(server: ServerArgs, user: UserArgs, seconds: u64, play: bool) -> Result<()> {
    let (conn, mut view, mut events) = join(&server, &user).await?;
    let mut engine = AudioEngine::new();
    if play {
        let report = engine.start(None, None);
        println!("sortie : {}", report.output.clone().map_err(anyhow::Error::msg)?);
    }
    let deadline = (seconds > 0).then(|| tokio::time::Instant::now() + Duration::from_secs(seconds));
    let mut received = std::collections::BTreeMap::<u32, u64>::new();
    // Les noms restent connus après le départ de la personne.
    let mut names = std::collections::HashMap::<u32, String>::new();
    let mut report = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Some(Event::Voice(p)) => {
                    if let Some(u) = view.user(p.sender) {
                        names.entry(p.sender).or_insert_with(|| u.username.clone());
                    }
                    *received.entry(p.sender).or_default() += 1;
                    if play {
                        engine.push_voice(p);
                    }
                }
                Some(Event::Message(m)) => { view.apply(&m); }
                Some(Event::Disconnected(r)) => bail!("déconnecté : {r:?}"),
                None => break,
            },
            _ = report.tick() => {
                let summary: Vec<String> = received.iter().map(|(s, n)| {
                    let name = names.get(s).cloned().unwrap_or_else(|| format!("#{s}"));
                    format!("{name}: {n} paquets")
                }).collect();
                println!("rtt {:>3} ms | {}", conn.rtt().as_millis(), if summary.is_empty() { "silence".into() } else { summary.join(", ") });
            }
            _ = async { tokio::time::sleep_until(deadline.unwrap()).await }, if deadline.is_some() => break,
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    engine.stop();
    conn.close_and_wait().await;
    Ok(())
}

fn main() -> std::process::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let runtime = tokio::runtime::Runtime::new().expect("runtime tokio");
    let result = runtime.block_on(async move {
        match cli.command {
            Command::Talk { server, user, seconds, tone, mic } => talk(server, user, seconds, tone, mic).await,
            Command::Listen { server, user, seconds, play } => listen(server, user, seconds, play).await,
            Command::Bench(args) => bench::run(args).await,
            Command::Say { server, user, password, channel, text, image } => {
                say(server, user, password, channel, text, image).await
            }
        }
    });
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erreur : {e:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
