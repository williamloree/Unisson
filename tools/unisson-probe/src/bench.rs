//! Banc de charge : clients synthétiques, mesure de perte, latence et ressources serveur.
//!
//! Chaque « orateur » envoie 50 paquets/s dont la charge utile contient son
//! instant d'émission ; les auditeurs du même salon mesurent la latence de
//! bout en bout (client → serveur → client, même machine, donc même horloge).

use anyhow::{bail, Context, Result};
use clap::Args;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, System};
use tokio::sync::Mutex;
use unisson_client::{connect, Event};
use unisson_protocol::{ClientMessage, ServerMessage, VoiceUp};

use crate::{explain, options, ServerArgs};

#[derive(Args)]
pub struct BenchArgs {
    #[command(flatten)]
    server: ServerArgs,
    /// Nombre de clients simulés.
    #[arg(long, default_value_t = 20)]
    clients: usize,
    /// Nombre de salons utilisés (les premiers du serveur).
    #[arg(long, default_value_t = 2)]
    channels: usize,
    /// Orateurs simultanés par salon.
    #[arg(long, default_value_t = 1)]
    speakers: usize,
    /// Durée de la mesure en secondes.
    #[arg(long, default_value_t = 30)]
    seconds: u64,
    /// Taille de la charge utile (octets) ; 100 octets ≈ 40 kbit/s Opus.
    #[arg(long, default_value_t = 100)]
    payload: usize,
    /// Mot de passe commun des comptes `bench-N` (inscription ouverte requise).
    #[arg(long, default_value = "bench-password")]
    password: String,
    /// PID du serveur, pour mesurer son CPU et sa mémoire.
    #[arg(long)]
    server_pid: Option<u32>,
}

#[derive(Default)]
struct Stats {
    latencies_us: Vec<u32>,
    received: u64,
}

pub async fn run(args: BenchArgs) -> Result<()> {
    if args.payload < 8 || args.payload > unisson_protocol::MAX_VOICE_PAYLOAD {
        bail!("--payload doit être compris entre 8 et {}", unisson_protocol::MAX_VOICE_PAYLOAD);
    }
    let origin = Instant::now();
    let stats = Arc::new(Mutex::new(Stats::default()));

    println!("connexion de {} clients…", args.clients);
    let mut clients = Vec::new();
    for i in 0..args.clients {
        let (conn, welcome, events) = connect(options(&args.server, &format!("bench-{i}"), &args.password))
            .await
            .map_err(explain)
            .with_context(|| format!("client bench-{i}"))?;
        if welcome.channels.len() < args.channels {
            bail!("le serveur n'a que {} salons", welcome.channels.len());
        }
        let channel = welcome.channels[i % args.channels].id;
        conn.send(ClientMessage::JoinChannel { channel });
        clients.push((conn, events, channel));
    }

    // Orateurs : les `speakers` premiers clients de chaque salon.
    let mut per_channel: HashMap<i64, usize> = HashMap::new();
    let mut members: HashMap<i64, usize> = HashMap::new();
    let mut speaker_flags = Vec::new();
    for (_, _, channel) in &clients {
        *members.entry(*channel).or_default() += 1;
        let n = per_channel.entry(*channel).or_default();
        speaker_flags.push(*n < args.speakers);
        *n += 1;
    }
    // Chaque paquet d'un orateur doit être relayé aux autres membres de son salon.
    let listeners: Vec<u64> = clients
        .iter()
        .map(|(_, _, channel)| members[channel] as u64 - 1)
        .collect();
    tokio::time::sleep(Duration::from_millis(500)).await;

    let measure_start = Instant::now();
    let measure_end = measure_start + Duration::from_secs(args.seconds);
    let mut tasks = Vec::new();
    for (i, (conn, mut events, _)) in clients.into_iter().enumerate() {
        let stats = stats.clone();
        let speaker = speaker_flags[i];
        let payload_len = args.payload;
        tasks.push(tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(20));
            let mut seq: u16 = 0;
            let mut sent = 0u64;
            let deadline = tokio::time::Instant::from_std(measure_end);
            let grace = deadline + Duration::from_millis(500);
            loop {
                tokio::select! {
                    _ = interval.tick(), if speaker && tokio::time::Instant::now() < deadline => {
                        let mut payload = vec![0u8; payload_len];
                        let ts = origin.elapsed().as_micros() as u64;
                        payload[..8].copy_from_slice(&ts.to_be_bytes());
                        conn.send_voice(&VoiceUp { seq, end: false, payload });
                        seq = seq.wrapping_add(1);
                        sent += 1;
                    }
                    event = events.recv() => match event {
                        Some(Event::Voice(p)) if p.payload.len() >= 8 => {
                            let now = origin.elapsed().as_micros() as u64;
                            let ts = u64::from_be_bytes(p.payload[..8].try_into().unwrap());
                            let mut s = stats.lock().await;
                            s.received += 1;
                            s.latencies_us.push(now.saturating_sub(ts).min(u32::MAX as u64) as u32);
                        }
                        Some(Event::Message(ServerMessage::Error { message, .. })) => eprintln!("erreur serveur : {message}"),
                        Some(Event::Disconnected(r)) => { eprintln!("client {i} déconnecté : {r:?}"); break; }
                        None => break,
                        _ => {}
                    },
                    _ = tokio::time::sleep_until(grace) => break,
                }
            }
            conn.close();
            sent
        }));
    }

    // Échantillonnage du serveur pendant la mesure.
    let mut cpu_samples = Vec::new();
    let mut mem_samples = Vec::new();
    let mut sys = System::new();
    if let Some(pid) = args.server_pid {
        let pid = Pid::from_u32(pid);
        let refresh = ProcessRefreshKind::new().with_cpu().with_memory();
        sys.refresh_process_specifics(pid, refresh);
        while Instant::now() < measure_end {
            tokio::time::sleep(Duration::from_secs(1)).await;
            sys.refresh_process_specifics(pid, refresh);
            match sys.process(pid) {
                Some(p) => {
                    cpu_samples.push(p.cpu_usage());
                    mem_samples.push(p.memory());
                }
                None => bail!("processus serveur {pid} introuvable"),
            }
        }
    }
    let mut sent_total = 0u64;
    let mut expected = 0u64;
    for (i, t) in tasks.into_iter().enumerate() {
        let sent = t.await.unwrap_or(0);
        sent_total += sent;
        expected += sent * listeners[i];
    }

    let mut s = stats.lock().await;
    s.latencies_us.sort_unstable();
    let pct = |p: f64| -> f64 {
        if s.latencies_us.is_empty() {
            return 0.0;
        }
        let idx = ((s.latencies_us.len() as f64 - 1.0) * p).round() as usize;
        s.latencies_us[idx] as f64 / 1000.0
    };
    let loss = if expected > 0 {
        100.0 * (1.0 - s.received as f64 / expected as f64).max(0.0)
    } else {
        0.0
    };
    let kbps = (args.payload + 8 + 40) as f64 * 8.0 * 50.0 / 1000.0;

    println!();
    println!("| Mesure | Valeur |");
    println!("|---|---|");
    println!("| Clients / salons / orateurs par salon | {} / {} / {} |", args.clients, args.channels, args.speakers);
    println!("| Durée | {} s |", args.seconds);
    println!("| Charge utile | {} o (≈ {:.0} kbit/s par flux avec en-têtes) |", args.payload, kbps);
    println!("| Paquets émis | {sent_total} |");
    println!("| Paquets relayés attendus / reçus | {expected} / {} |", s.received);
    println!("| Perte | {loss:.2} % |");
    println!("| Latence p50 / p95 / p99 / max | {:.2} / {:.2} / {:.2} / {:.2} ms |", pct(0.5), pct(0.95), pct(0.99), pct(1.0));
    if !cpu_samples.is_empty() {
        let avg = cpu_samples.iter().sum::<f32>() / cpu_samples.len() as f32;
        let max = cpu_samples.iter().cloned().fold(0.0, f32::max);
        let mem_max = mem_samples.iter().max().copied().unwrap_or(0);
        println!("| CPU serveur moyen / max (% d'un cœur) | {avg:.1} / {max:.1} |");
        println!("| Mémoire serveur max (RSS) | {:.1} Mo |", mem_max as f64 / 1_048_576.0);
    }
    Ok(())
}
