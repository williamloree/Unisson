//! Gestion des comptes et des salons directement dans la base.

use anyhow::{bail, Context, Result};
use std::io::BufRead;
use std::path::Path;
use std::process::ExitCode;
use unisson_config::ServerConfig;
use unisson_protocol::{validate_channel_name, validate_username, ChannelKind, Role};
use unisson_server::auth;
use unisson_server::db::Db;

use crate::ops::{format_time, load_config, running};

fn open(path: &Path) -> Result<(ServerConfig, Db)> {
    let config = load_config(path)?;
    let db = Db::open(&config.database_path())?;
    Ok((config, db))
}

fn read_password_stdin() -> Result<String> {
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .context("lecture du mot de passe")?;
    let password = line.trim_end_matches(['\r', '\n']).to_string();
    auth::check_password_strength(&password).map_err(anyhow::Error::msg)?;
    Ok(password)
}

/// Mot de passe lu ou généré ; le booléen indique s'il faut l'afficher.
fn obtain_password(from_stdin: bool) -> Result<(String, bool)> {
    if from_stdin {
        Ok((read_password_stdin()?, false))
    } else {
        Ok((auth::generate_password(), true))
    }
}

fn note_if_running(config: &ServerConfig, what: &str) {
    if running(config).is_some() {
        println!("note : le serveur tourne, {what}");
    }
}

pub fn create_admin(path: &Path, username: &str, password_stdin: bool) -> Result<ExitCode> {
    validate_username(username).map_err(anyhow::Error::msg)?;
    let (_, db) = open(path)?;
    if let Some(existing) = db.find_user(username)? {
        bail!(
            "le compte « {} » existe déjà ({}) ; pour le promouvoir : unisson-server user set-role {} admin",
            existing.username,
            existing.role,
            existing.username
        );
    }
    let (password, show) = obtain_password(password_stdin)?;
    db.create_user(username, &auth::hash_password(&password)?, Role::Admin)?;
    println!("Administrateur « {username} » créé.");
    if show {
        println!("Mot de passe : {password}");
        println!("Il ne sera plus affiché : notez-le maintenant.");
    }
    Ok(ExitCode::SUCCESS)
}

pub fn list_users(path: &Path) -> Result<ExitCode> {
    let (_, db) = open(path)?;
    let users = db.list_users()?;
    if users.is_empty() {
        println!("aucun compte");
        return Ok(ExitCode::SUCCESS);
    }
    let width = users.iter().map(|u| u.username.chars().count()).max().unwrap_or(4).max(4);
    println!("{:<width$}  {:<7}  {:<23}  dernière connexion", "nom", "rôle", "créé le");
    for u in users {
        println!(
            "{:<width$}  {:<7}  {:<23}  {}",
            u.username,
            u.role.as_str(),
            format_time(u.created_at),
            u.last_login.map(format_time).unwrap_or_else(|| "jamais".into())
        );
    }
    Ok(ExitCode::SUCCESS)
}

pub fn set_role(path: &Path, username: &str, role: Role, force: bool) -> Result<ExitCode> {
    let (config, db) = open(path)?;
    let Some(user) = db.find_user(username)? else {
        bail!("compte « {username} » introuvable");
    };
    if user.role == Role::Admin && role != Role::Admin && db.count_admins()? <= 1 && !force {
        bail!("« {} » est le dernier administrateur (--force pour confirmer)", user.username);
    }
    db.set_role(&user.username, role)?;
    println!("« {} » : {} -> {}", user.username, user.role, role);
    note_if_running(&config, "le nouveau rôle s'applique à la prochaine connexion de ce compte");
    Ok(ExitCode::SUCCESS)
}

pub fn reset_password(path: &Path, username: &str, password_stdin: bool) -> Result<ExitCode> {
    let (_, db) = open(path)?;
    let Some(user) = db.find_user(username)? else {
        bail!("compte « {username} » introuvable");
    };
    let (password, show) = obtain_password(password_stdin)?;
    db.set_password(&user.username, &auth::hash_password(&password)?)?;
    println!("Mot de passe de « {} » réinitialisé, sessions mémorisées révoquées.", user.username);
    if show {
        println!("Nouveau mot de passe : {password}");
    }
    Ok(ExitCode::SUCCESS)
}

pub fn delete_user(path: &Path, username: &str, force: bool) -> Result<ExitCode> {
    let (config, db) = open(path)?;
    let Some(user) = db.find_user(username)? else {
        bail!("compte « {username} » introuvable");
    };
    if user.role == Role::Admin && db.count_admins()? <= 1 && !force {
        bail!("« {} » est le dernier administrateur (--force pour confirmer)", user.username);
    }
    db.delete_user(&user.username)?;
    println!("Compte « {} » supprimé.", user.username);
    note_if_running(&config, "une session ouverte par ce compte reste active jusqu'à sa déconnexion");
    Ok(ExitCode::SUCCESS)
}

pub fn list_channels(path: &Path) -> Result<ExitCode> {
    let (_, db) = open(path)?;
    println!("{:>5}  {:<6}  {:<32}  {:<9}  parler/écrire", "id", "type", "nom", "accès");
    for c in db.channels()? {
        let kind = match c.kind {
            ChannelKind::Voice => "vocal",
            ChannelKind::Text => "texte",
        };
        println!(
            "{:>5}  {:<6}  {:<32}  {:<9}  {}",
            c.id,
            kind,
            c.name,
            c.join_role.as_str(),
            c.speak_role.as_str()
        );
    }
    Ok(ExitCode::SUCCESS)
}

pub fn create_channel(
    path: &Path,
    name: &str,
    kind: ChannelKind,
    join_role: Role,
    speak_role: Role,
) -> Result<ExitCode> {
    let name = name.trim();
    validate_channel_name(name).map_err(anyhow::Error::msg)?;
    let (config, db) = open(path)?;
    if db.channels()?.len() >= config.limits.max_channels {
        bail!("limite de {} salons atteinte (limits.max_channels)", config.limits.max_channels);
    }
    let c = db.create_channel(name, kind, join_role, speak_role)?;
    println!("Salon « {} » créé (id {}).", c.name, c.id);
    note_if_running(&config, "il apparaîtra après le redémarrage du serveur (ou créez-le depuis le client)");
    Ok(ExitCode::SUCCESS)
}

pub fn delete_channel(path: &Path, channel: &str) -> Result<ExitCode> {
    let (config, db) = open(path)?;
    let channels = db.channels()?;
    let target = channels
        .iter()
        .find(|c| channel.parse::<i64>().is_ok_and(|id| id == c.id))
        .or_else(|| channels.iter().find(|c| c.name.eq_ignore_ascii_case(channel)));
    let Some(target) = target else {
        bail!("salon « {channel} » introuvable (voir : unisson-server channel list)");
    };
    db.delete_channel(target.id)?;
    println!("Salon « {} » supprimé.", target.name);
    note_if_running(&config, "la suppression sera visible après le redémarrage du serveur");
    Ok(ExitCode::SUCCESS)
}
