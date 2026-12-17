//! Commandes d'exploitation : initialisation, démarrage, état, journaux, sauvegardes.

use anyhow::{bail, Context, Result};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use unisson_config::{ServerConfig, Severity, TEMPLATE};
use unisson_server::db::Db;
use unisson_server::status::{self, Status};
use unisson_server::{tls, unix_now};

use crate::logging;

/// Code de sortie de `status` quand le serveur ne tourne pas (convention LSB).
const EXIT_NOT_RUNNING: u8 = 3;

pub fn load_config(path: &Path) -> Result<ServerConfig> {
    if !path.exists() {
        bail!(
            "configuration introuvable : {}\n  créez-la avec : unisson-server init{}",
            path.display(),
            if path == Path::new("config.toml") {
                String::new()
            } else {
                format!(" --config {}", path.display())
            }
        );
    }
    Ok(ServerConfig::load(path)?)
}

/// État du serveur s'il tourne (verrou d'instance tenu).
pub fn running(config: &ServerConfig) -> Option<Status> {
    if !status::is_locked(&config.run_dir()) {
        return None;
    }
    Some(status::read(&config.status_path()).unwrap_or_else(|| Status {
        pid: 0,
        version: "?".into(),
        name: config.server.name.clone(),
        bind: config.server.bind.clone(),
        started_at: unix_now(),
        updated_at: unix_now(),
        clients: 0,
        channels: 0,
        fingerprint: String::new(),
    }))
}

pub fn format_time(ts: i64) -> String {
    let format = time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]:[second] UTC");
    time::OffsetDateTime::from_unix_timestamp(ts)
        .ok()
        .and_then(|t| t.format(&format).ok())
        .unwrap_or_else(|| "?".into())
}

fn format_duration(secs: i64) -> String {
    let (d, h, m, s) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60, secs % 60);
    match (d, h, m) {
        (0, 0, 0) => format!("{s} s"),
        (0, 0, _) => format!("{m} min {s} s"),
        (0, _, _) => format!("{h} h {m} min"),
        _ => format!("{d} j {h} h"),
    }
}

pub fn init(path: &Path, force: bool, name: Option<String>, bind: Option<String>) -> Result<ExitCode> {
    if path.exists() && !force {
        bail!(
            "{} existe déjà (utilisez --force pour l'écraser)",
            path.display()
        );
    }
    let mut text = TEMPLATE.to_string();
    if let Some(name) = name {
        let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
        text = text.replacen("name = \"Serveur Unisson\"", &format!("name = \"{escaped}\""), 1);
    }
    if let Some(bind) = bind {
        text = text.replacen("bind = \"0.0.0.0:9987\"", &format!("bind = \"{bind}\""), 1);
    }
    // Vérifie le résultat avant d'écrire quoi que ce soit.
    let parsed = ServerConfig::from_toml(&text).map_err(anyhow::Error::msg)?;
    if let Err(e) = parsed.bind_addr() {
        bail!(e);
    }
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text).with_context(|| format!("écriture de {}", path.display()))?;

    let config = ServerConfig::load(path)?;
    let data_dir = config.data_dir();
    std::fs::create_dir_all(&data_dir)?;
    Db::open(&config.database_path())?;
    let (cert, key) = config.tls_paths();
    tls::ensure_self_signed(&cert, &key)?;
    let material = tls::load(&cert, &key)?;

    println!("Configuration créée : {}", path.display());
    println!("Données             : {}", data_dir.display());
    println!("Écoute              : {} (UDP)", config.server.bind);
    println!("Empreinte           : {}", material.fingerprint);
    println!();
    println!("Étapes suivantes :");
    println!("  1. Créez un administrateur : unisson-server admin create <nom>");
    println!("  2. Ouvrez le port UDP {} dans votre pare-feu", config.bind_addr().map(|a| a.port()).unwrap_or(9987));
    println!("  3. Démarrez le serveur    : unisson-server start");
    Ok(ExitCode::SUCCESS)
}

pub fn check_config(path: &Path) -> Result<ExitCode> {
    let config = load_config(path)?;
    let issues = config.validate();
    let errors = issues.iter().filter(|i| i.severity == Severity::Error).count();
    for issue in &issues {
        let label = match issue.severity {
            Severity::Error => "erreur",
            Severity::Warning => "attention",
        };
        println!("{label} : {}", issue.message);
    }
    if errors > 0 {
        println!("{} : {errors} erreur(s)", path.display());
        return Ok(ExitCode::FAILURE);
    }
    println!("{} : configuration valide", path.display());
    println!("  écoute      : {}", config.server.bind);
    println!("  données     : {}", config.data_dir().display());
    println!("  journaux    : {}", config.log_dir().display());
    println!(
        "  certificat  : {}{}",
        config.tls_paths().0.display(),
        if config.tls_self_signed() { " (auto-signé)" } else { "" }
    );
    Ok(ExitCode::SUCCESS)
}

pub fn start(path: &Path) -> Result<ExitCode> {
    let config = load_config(path)?;
    let issues = config.validate();
    let errors: Vec<_> = issues
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    if !errors.is_empty() {
        for e in &errors {
            eprintln!("erreur : {}", e.message);
        }
        bail!("configuration invalide, corrigez-la puis relancez (unisson-server check-config)");
    }
    if let Some(s) = running(&config) {
        bail!(
            "un serveur utilise déjà ces données (pid {}, {}) : arrêtez-le d'abord",
            s.pid,
            s.bind
        );
    }

    let _guard = logging::init(&config)?;
    for warning in issues.iter().filter(|i| i.severity == Severity::Warning) {
        tracing::warn!("{}", warning.message);
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("unisson-server")
        .build()?;
    runtime.block_on(async move {
        let server = unisson_server::start(config).await?;
        let stop = server.shutdown_handle();
        tokio::spawn(async move {
            wait_for_signal().await;
            tracing::info!("signal d'arrêt reçu");
            let _ = stop.send(true);
        });
        server.wait().await;
        anyhow::Ok(())
    })?;
    Ok(ExitCode::SUCCESS)
}

async fn wait_for_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).expect("gestionnaire SIGTERM");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

pub fn status(path: &Path, json: bool) -> Result<ExitCode> {
    let config = load_config(path)?;
    let current = status::read(&config.status_path());
    let is_running = status::is_locked(&config.run_dir());
    // Processus présent mais qui ne rafraîchit plus son état : bloqué.
    let responsive = is_running && current.as_ref().is_some_and(Status::is_fresh);
    if json {
        let value = serde_json::json!({
            "running": is_running,
            "responsive": responsive,
            "status": current,
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        match &current {
            Some(s) if is_running && !responsive => {
                println!("◐ {} : processus présent mais sans réponse depuis {}", s.name, format_duration(unix_now() - s.updated_at));
            }
            None if is_running => println!("◐ {} : en cours de démarrage", config.server.name),
            Some(s) if is_running => {
                println!("● {} : en marche", s.name);
                println!("  pid          : {}", s.pid);
                println!("  version      : {}", s.version);
                println!("  écoute       : {} (UDP)", s.bind);
                println!("  démarré      : {} (depuis {})", format_time(s.started_at), format_duration(unix_now() - s.started_at));
                println!("  connectés    : {}", s.clients);
                println!("  salons       : {}", s.channels);
                println!("  empreinte    : {}", s.fingerprint);
            }
            Some(s) => {
                println!("○ {} : arrêté", s.name);
                println!(
                    "  arrêt inattendu, dernier signe de vie : {} (il y a {})",
                    format_time(s.updated_at),
                    format_duration(unix_now() - s.updated_at)
                );
            }
            None => println!("○ {} : arrêté", config.server.name),
        }
    }
    Ok(if responsive {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(EXIT_NOT_RUNNING)
    })
}

pub fn fingerprint(path: &Path) -> Result<ExitCode> {
    let config = load_config(path)?;
    let (cert, key) = config.tls_paths();
    if !cert.exists() {
        bail!("certificat absent ({}) : lancez `unisson-server init` ou `start` pour le générer", cert.display());
    }
    println!("{}", tls::load(&cert, &key)?.fingerprint);
    Ok(ExitCode::SUCCESS)
}

fn latest_log(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with(logging::LOG_PREFIX) && name.ends_with(logging::LOG_SUFFIX)
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

pub fn logs(path: &Path, lines: usize, follow: bool) -> Result<ExitCode> {
    let config = load_config(path)?;
    let dir = config.log_dir();
    let Some(mut file_path) = latest_log(&dir) else {
        println!("aucun journal dans {}", dir.display());
        return Ok(ExitCode::SUCCESS);
    };
    let content = std::fs::read_to_string(&file_path)?;
    let all: Vec<&str> = content.lines().collect();
    for line in &all[all.len().saturating_sub(lines)..] {
        println!("{line}");
    }
    if !follow {
        return Ok(ExitCode::SUCCESS);
    }
    let mut offset = content.len() as u64;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        // Rotation : un fichier plus récent est apparu.
        if let Some(latest) = latest_log(&dir) {
            if latest != file_path {
                file_path = latest;
                offset = 0;
            }
        }
        let mut file = std::fs::File::open(&file_path)?;
        let len = file.metadata()?.len();
        if len < offset {
            offset = 0;
        }
        if len > offset {
            file.seek(SeekFrom::Start(offset))?;
            let mut buf = String::new();
            file.read_to_string(&mut buf)?;
            print!("{buf}");
            offset = len;
        }
    }
}

pub fn backup(path: &Path, out: Option<PathBuf>) -> Result<ExitCode> {
    let config = load_config(path)?;
    let stamp = time::OffsetDateTime::from_unix_timestamp(unix_now())?
        .format(time::macros::format_description!("[year][month][day]-[hour][minute][second]"))?;
    let out = out.unwrap_or_else(|| config.base_dir.join("backups").join(format!("unisson-{stamp}")));
    if out.exists() && std::fs::read_dir(&out)?.next().is_some() {
        bail!("{} existe déjà et n'est pas vide", out.display());
    }
    std::fs::create_dir_all(&out)?;

    let db_path = config.database_path();
    if !db_path.exists() {
        bail!("base de données introuvable : {}", db_path.display());
    }
    // Copie cohérente via l'API de sauvegarde SQLite, même serveur en marche.
    Db::open(&db_path)?.backup_to(&out.join("unisson.db"))?;
    let mut files = vec!["unisson.db"];
    std::fs::copy(path, out.join("config.toml"))?;
    files.push("config.toml");
    let (cert, key) = config.tls_paths();
    if cert.exists() && key.exists() {
        std::fs::copy(&cert, out.join("cert.pem"))?;
        std::fs::copy(&key, out.join("key.pem"))?;
        files.extend(["cert.pem", "key.pem"]);
    }
    let images = copy_dir(&config.media_dir(), &out.join("media"))?;
    if images > 0 {
        files.push("media/");
    }
    let manifest = serde_json::json!({
        "unisson_version": env!("CARGO_PKG_VERSION"),
        "created_at": unix_now(),
        "files": files,
    });
    std::fs::write(out.join("manifest.json"), serde_json::to_vec_pretty(&manifest)?)?;
    println!("Sauvegarde créée : {}", out.display());
    println!("  contient : {} ({images} image(s))", files.join(", "));
    println!("  attention : key.pem est la clé privée du serveur, protégez cette sauvegarde.");
    Ok(ExitCode::SUCCESS)
}

/// Copie les fichiers d'un dossier (non récursif). Renvoie le nombre de fichiers copiés.
fn copy_dir(from: &Path, to: &Path) -> Result<usize> {
    if !from.is_dir() {
        return Ok(0);
    }
    std::fs::create_dir_all(to)?;
    let mut count = 0;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
            count += 1;
        }
    }
    Ok(count)
}

pub fn restore(path: &Path, dir: &Path, with_config: bool, yes: bool) -> Result<ExitCode> {
    let config = load_config(path)?;
    let backup_db = dir.join("unisson.db");
    if !dir.join("manifest.json").exists() || !backup_db.exists() {
        bail!("{} n'est pas une sauvegarde Unisson (manifest.json ou unisson.db manquant)", dir.display());
    }
    if let Some(s) = running(&config) {
        bail!("le serveur tourne (pid {}) : arrêtez-le avant de restaurer", s.pid);
    }
    // Valide la sauvegarde (schéma compatible) avant de toucher aux données.
    Db::open(&backup_db).context("la base sauvegardée est illisible")?;

    let db_path = config.database_path();
    let (cert, key) = config.tls_paths();
    let restores_tls = dir.join("cert.pem").exists() && dir.join("key.pem").exists() && config.tls_self_signed();
    println!("Restauration depuis {} :", dir.display());
    println!("  base        -> {}", db_path.display());
    if restores_tls {
        println!("  certificat  -> {}", cert.display());
    }
    if with_config {
        println!("  config      -> {}", path.display());
    }
    if !yes {
        println!("Les données actuelles seront mises de côté (*.pre-restore-*). Relancez avec --yes pour confirmer.");
        return Ok(ExitCode::FAILURE);
    }

    let stamp = unix_now();
    let set_aside = |p: &Path| -> Result<()> {
        if p.exists() {
            let mut name = p.file_name().unwrap_or_default().to_os_string();
            name.push(format!(".pre-restore-{stamp}"));
            std::fs::rename(p, p.with_file_name(name))?;
        }
        Ok(())
    };
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    set_aside(&db_path)?;
    for suffix in ["-wal", "-shm"] {
        let mut p = db_path.clone().into_os_string();
        p.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(p));
    }
    std::fs::copy(&backup_db, &db_path)?;
    if restores_tls {
        if let Some(parent) = cert.parent() {
            std::fs::create_dir_all(parent)?;
        }
        set_aside(&cert)?;
        set_aside(&key)?;
        std::fs::copy(dir.join("cert.pem"), &cert)?;
        std::fs::copy(dir.join("key.pem"), &key)?;
    }
    if dir.join("media").is_dir() {
        set_aside(&config.media_dir())?;
        copy_dir(&dir.join("media"), &config.media_dir())?;
    }
    if with_config {
        set_aside(path)?;
        std::fs::copy(dir.join("config.toml"), path)?;
    }
    println!("Restauration terminée. Démarrez le serveur : unisson-server start");
    Ok(ExitCode::SUCCESS)
}
