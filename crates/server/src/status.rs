//! Fichier d'état `data/run/status.json`, rafraîchi pendant que le serveur tourne.
//! Il sert à `unisson-server status` et aux sondes de supervision.

use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::unix_now;

/// Intervalle de rafraîchissement du fichier d'état.
pub const REFRESH_SECS: i64 = 5;
/// Au-delà, l'état est considéré comme périmé (serveur arrêté brutalement).
pub const STALE_AFTER_SECS: i64 = 3 * REFRESH_SECS;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Status {
    pub pid: u32,
    pub version: String,
    pub name: String,
    pub bind: String,
    pub started_at: i64,
    pub updated_at: i64,
    pub clients: usize,
    pub channels: usize,
    pub fingerprint: String,
}

impl Status {
    pub fn is_fresh(&self) -> bool {
        unix_now() - self.updated_at <= STALE_AFTER_SECS
    }
}

pub fn write(path: &Path, status: &Status) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(status).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

pub fn read(path: &Path) -> Option<Status> {
    let data = std::fs::read(path).ok()?;
    serde_json::from_slice(&data).ok()
}

pub fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// Verrou exclusif sur le dossier de données, tenu pendant toute la vie du
/// serveur. Le système le libère même en cas d'arrêt brutal.
pub struct InstanceLock {
    _file: std::fs::File,
}

const LOCK_FILE: &str = "server.lock";

fn open_lock(run_dir: &Path) -> std::io::Result<std::fs::File> {
    std::fs::create_dir_all(run_dir)?;
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(run_dir.join(LOCK_FILE))
}

/// Prend le verrou, ou `Ok(None)` s'il est déjà tenu par un autre processus.
pub fn acquire_lock(run_dir: &Path) -> std::io::Result<Option<InstanceLock>> {
    let file = open_lock(run_dir)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(InstanceLock { _file: file })),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

/// Un serveur tient-il le verrou de ce dossier ?
pub fn is_locked(run_dir: &Path) -> bool {
    if !run_dir.join(LOCK_FILE).exists() {
        return false;
    }
    match open_lock(run_dir) {
        Ok(file) => matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock)),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_is_exclusive_and_released_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_locked(dir.path()));
        let lock = acquire_lock(dir.path()).unwrap().expect("verrou libre");
        assert!(is_locked(dir.path()));
        assert!(acquire_lock(dir.path()).unwrap().is_none());
        drop(lock);
        assert!(!is_locked(dir.path()));
        assert!(acquire_lock(dir.path()).unwrap().is_some());
    }
}
