//! Persistance SQLite : comptes, salons et jetons de reconnexion.

use anyhow::{bail, Context, Result};
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use unisson_protocol::{
    Attachment, ChannelId, ChannelInfo, ChannelKind, ChatMessage, MessageId, Role,
};

use crate::unix_now;

const SCHEMA_VERSION: i64 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRecord {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub role: Role,
    pub created_at: i64,
    pub last_login: Option<i64>,
}

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("création de {}", parent.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("ouverture de la base {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn find_user(&self, username: &str) -> Result<Option<UserRecord>> {
        let conn = self.conn.lock();
        Ok(conn
            .query_row(
                "SELECT id, username, password_hash, role, created_at, last_login
                 FROM users WHERE username = ?1",
                [username],
                row_to_user,
            )
            .optional()?)
    }

    pub fn create_user(&self, username: &str, password_hash: &str, role: Role) -> Result<UserRecord> {
        let conn = self.conn.lock();
        let now = unix_now();
        let inserted = conn.execute(
            "INSERT INTO users (username, password_hash, role, created_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(username) DO NOTHING",
            params![username, password_hash, role.as_str(), now],
        )?;
        if inserted == 0 {
            bail!("le compte « {username} » existe déjà");
        }
        Ok(UserRecord {
            id: conn.last_insert_rowid(),
            username: username.to_string(),
            password_hash: password_hash.to_string(),
            role,
            created_at: now,
            last_login: None,
        })
    }

    pub fn list_users(&self) -> Result<Vec<UserRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, username, password_hash, role, created_at, last_login
             FROM users ORDER BY username COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], row_to_user)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_role(&self, username: &str, role: Role) -> Result<bool> {
        let conn = self.conn.lock();
        Ok(conn.execute(
            "UPDATE users SET role = ?2 WHERE username = ?1",
            params![username, role.as_str()],
        )? > 0)
    }

    /// Change le mot de passe et révoque les jetons existants.
    pub fn set_password(&self, username: &str, password_hash: &str) -> Result<bool> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE users SET password_hash = ?2 WHERE username = ?1",
            params![username, password_hash],
        )?;
        tx.execute(
            "DELETE FROM tokens WHERE user_id = (SELECT id FROM users WHERE username = ?1)",
            [username],
        )?;
        tx.commit()?;
        Ok(changed > 0)
    }

    pub fn delete_user(&self, username: &str) -> Result<bool> {
        let conn = self.conn.lock();
        Ok(conn.execute("DELETE FROM users WHERE username = ?1", [username])? > 0)
    }

    pub fn count_admins(&self) -> Result<i64> {
        let conn = self.conn.lock();
        Ok(conn.query_row("SELECT COUNT(*) FROM users WHERE role = 'admin'", [], |r| r.get(0))?)
    }

    pub fn touch_login(&self, user_id: i64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE users SET last_login = ?2 WHERE id = ?1",
            params![user_id, unix_now()],
        )?;
        Ok(())
    }

    pub fn channels(&self) -> Result<Vec<ChannelInfo>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, position, join_role, speak_role, kind FROM channels ORDER BY position, id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ChannelInfo {
                id: r.get(0)?,
                name: r.get(1)?,
                position: r.get(2)?,
                join_role: parse_role(r.get::<_, String>(3)?),
                speak_role: parse_role(r.get::<_, String>(4)?),
                kind: r.get::<_, String>(5)?.parse().unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn create_channel(
        &self,
        name: &str,
        kind: ChannelKind,
        join_role: Role,
        speak_role: Role,
    ) -> Result<ChannelInfo> {
        let conn = self.conn.lock();
        let position: i64 = conn.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM channels",
            [],
            |r| r.get(0),
        )?;
        conn.execute(
            "INSERT INTO channels (name, position, join_role, speak_role, created_at, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, position, join_role.as_str(), speak_role.as_str(), unix_now(), kind.as_str()],
        )?;
        Ok(ChannelInfo {
            id: conn.last_insert_rowid(),
            name: name.to_string(),
            kind,
            position,
            join_role,
            speak_role,
        })
    }

    pub fn insert_media(&self, id: &str, uploader_id: i64, filename: &str, mime: &str, size: u64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO media (id, uploader_id, filename, mime, size, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, uploader_id, filename, mime, size as i64, unix_now()],
        )?;
        Ok(())
    }

    pub fn media(&self, id: &str) -> Result<Option<MediaRecord>> {
        let conn = self.conn.lock();
        Ok(conn
            .query_row(
                "SELECT m.id, m.uploader_id, m.mime, m.size, msg.channel_id
                 FROM media m LEFT JOIN messages msg ON msg.id = m.message_id
                 WHERE m.id = ?1",
                [id],
                |r| {
                    Ok(MediaRecord {
                        id: r.get(0)?,
                        uploader_id: r.get(1)?,
                        mime: r.get(2)?,
                        size: r.get::<_, i64>(3)? as u64,
                        channel: r.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    /// Enregistre un message et lui rattache des images téléversées par son auteur.
    pub fn insert_message(
        &self,
        channel: ChannelId,
        author_id: i64,
        author: &str,
        text: &str,
        attachments: &[String],
    ) -> Result<ChatMessage> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let now = unix_now();
        tx.execute(
            "INSERT INTO messages (channel_id, author_id, author_name, text, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![channel, author_id, author, text, now],
        )?;
        let id = tx.last_insert_rowid();
        let mut files = Vec::new();
        for media_id in attachments {
            let attached = tx.execute(
                "UPDATE media SET message_id = ?1 WHERE id = ?2 AND uploader_id = ?3 AND message_id IS NULL",
                params![id, media_id, author_id],
            )?;
            if attached == 0 {
                bail!("pièce jointe inconnue ou déjà utilisée");
            }
            files.push(tx.query_row(
                "SELECT id, filename, mime, size FROM media WHERE id = ?1",
                [media_id],
                row_to_attachment,
            )?);
        }
        tx.commit()?;
        Ok(ChatMessage {
            id,
            channel,
            author: author.to_string(),
            text: text.to_string(),
            attachments: files,
            created_at: now,
        })
    }

    /// Page d'historique en ordre chronologique, et présence de messages plus anciens.
    pub fn messages(&self, channel: ChannelId, before: Option<MessageId>, limit: u32) -> Result<(Vec<ChatMessage>, bool)> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, channel_id, author_name, text, created_at FROM messages
             WHERE channel_id = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3",
        )?;
        let rows = stmt.query_map(
            params![channel, before.unwrap_or(i64::MAX), i64::from(limit) + 1],
            |r| {
                Ok(ChatMessage {
                    id: r.get(0)?,
                    channel: r.get(1)?,
                    author: r.get(2)?,
                    text: r.get(3)?,
                    attachments: Vec::new(),
                    created_at: r.get(4)?,
                })
            },
        )?;
        let mut messages: Vec<ChatMessage> = rows.collect::<Result<_, _>>()?;
        let has_more = messages.len() > limit as usize;
        messages.truncate(limit as usize);
        messages.reverse();
        let mut attach = conn.prepare(
            "SELECT id, filename, mime, size FROM media WHERE message_id = ?1 ORDER BY created_at, id",
        )?;
        for m in &mut messages {
            m.attachments = attach
                .query_map([m.id], row_to_attachment)?
                .collect::<Result<_, _>>()?;
        }
        Ok((messages, has_more))
    }

    /// Salon et auteur d'un message.
    pub fn message_meta(&self, id: MessageId) -> Result<Option<(ChannelId, Option<i64>)>> {
        let conn = self.conn.lock();
        Ok(conn
            .query_row(
                "SELECT channel_id, author_id FROM messages WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// Supprime un message ; renvoie les identifiants des images à effacer du disque.
    pub fn delete_message(&self, id: MessageId) -> Result<Vec<String>> {
        let conn = self.conn.lock();
        let files = media_ids(&conn, "SELECT id FROM media WHERE message_id = ?1", id)?;
        conn.execute("DELETE FROM messages WHERE id = ?1", [id])?;
        Ok(files)
    }

    /// Images d'un salon (à effacer avant de supprimer le salon).
    pub fn channel_media(&self, channel: ChannelId) -> Result<Vec<String>> {
        let conn = self.conn.lock();
        media_ids(
            &conn,
            "SELECT m.id FROM media m JOIN messages msg ON msg.id = m.message_id WHERE msg.channel_id = ?1",
            channel,
        )
    }

    /// Supprime les images jamais rattachées à un message, plus vieilles que `max_age` secondes.
    pub fn purge_orphan_media(&self, max_age: i64) -> Result<Vec<String>> {
        let conn = self.conn.lock();
        let limit = unix_now() - max_age;
        let files = media_ids(
            &conn,
            "SELECT id FROM media WHERE message_id IS NULL AND created_at < ?1",
            limit,
        )?;
        conn.execute(
            "DELETE FROM media WHERE message_id IS NULL AND created_at < ?1",
            [limit],
        )?;
        Ok(files)
    }

    pub fn delete_channel(&self, id: ChannelId) -> Result<bool> {
        let conn = self.conn.lock();
        Ok(conn.execute("DELETE FROM channels WHERE id = ?1", [id])? > 0)
    }

    pub fn insert_token(&self, user_id: i64, token_hash: &str, expires_at: i64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO tokens (user_id, token_hash, created_at, expires_at) VALUES (?1, ?2, ?3, ?4)",
            params![user_id, token_hash, unix_now(), expires_at],
        )?;
        Ok(())
    }

    /// Compte associé à un jeton valide.
    pub fn find_token_user(&self, token_hash: &str) -> Result<Option<UserRecord>> {
        let conn = self.conn.lock();
        let now = unix_now();
        let user = conn
            .query_row(
                "SELECT u.id, u.username, u.password_hash, u.role, u.created_at, u.last_login
                 FROM tokens t JOIN users u ON u.id = t.user_id
                 WHERE t.token_hash = ?1 AND t.expires_at > ?2",
                params![token_hash, now],
                row_to_user,
            )
            .optional()?;
        if user.is_some() {
            conn.execute(
                "UPDATE tokens SET last_used = ?2 WHERE token_hash = ?1",
                params![token_hash, now],
            )?;
        }
        Ok(user)
    }

    pub fn purge_expired_tokens(&self) -> Result<usize> {
        let conn = self.conn.lock();
        Ok(conn.execute("DELETE FROM tokens WHERE expires_at <= ?1", [unix_now()])?)
    }

    /// Copie cohérente de la base, utilisable pendant que le serveur tourne.
    pub fn backup_to(&self, dest: &Path) -> Result<()> {
        let conn = self.conn.lock();
        let mut target = Connection::open(dest)?;
        let backup = rusqlite::backup::Backup::new(&conn, &mut target)?;
        backup.run_to_completion(256, std::time::Duration::from_millis(10), None)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaRecord {
    pub id: String,
    pub uploader_id: Option<i64>,
    pub mime: String,
    pub size: u64,
    /// Salon du message auquel l'image est rattachée (`None` : pas encore envoyée).
    pub channel: Option<ChannelId>,
}

fn row_to_attachment(r: &rusqlite::Row<'_>) -> rusqlite::Result<Attachment> {
    Ok(Attachment {
        id: r.get(0)?,
        filename: r.get(1)?,
        mime: r.get(2)?,
        size: r.get::<_, i64>(3)? as u64,
    })
}

fn media_ids(conn: &Connection, sql: &str, param: i64) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([param], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn parse_role(s: String) -> Role {
    s.parse().unwrap_or(Role::Guest)
}

fn row_to_user(r: &rusqlite::Row<'_>) -> rusqlite::Result<UserRecord> {
    Ok(UserRecord {
        id: r.get(0)?,
        username: r.get(1)?,
        password_hash: r.get(2)?,
        role: parse_role(r.get(3)?),
        created_at: r.get(4)?,
        last_login: r.get(5)?,
    })
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        bail!(
            "la base a été créée par une version plus récente de Unisson (schéma {version}, pris en charge : {SCHEMA_VERSION})"
        );
    }
    if version < 1 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE users (
                 id INTEGER PRIMARY KEY,
                 username TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 password_hash TEXT NOT NULL,
                 role TEXT NOT NULL,
                 created_at INTEGER NOT NULL,
                 last_login INTEGER
             );
             CREATE TABLE channels (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 position INTEGER NOT NULL DEFAULT 0,
                 join_role TEXT NOT NULL DEFAULT 'guest',
                 speak_role TEXT NOT NULL DEFAULT 'guest',
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE tokens (
                 id INTEGER PRIMARY KEY,
                 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                 token_hash TEXT NOT NULL UNIQUE,
                 created_at INTEGER NOT NULL,
                 expires_at INTEGER NOT NULL,
                 last_used INTEGER
             );
             CREATE INDEX tokens_user ON tokens(user_id);
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
        let now = unix_now();
        for (pos, name) in ["Général", "Jeu", "AFK"].iter().enumerate() {
            conn.execute(
                "INSERT INTO channels (name, position, created_at) VALUES (?1, ?2, ?3)",
                params![name, pos as i64, now],
            )?;
        }
    }
    if version < 2 {
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE channels ADD COLUMN kind TEXT NOT NULL DEFAULT 'voice';
             CREATE TABLE messages (
                 id INTEGER PRIMARY KEY,
                 channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
                 author_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
                 author_name TEXT NOT NULL,
                 text TEXT NOT NULL,
                 created_at INTEGER NOT NULL
             );
             CREATE INDEX messages_channel ON messages(channel_id, id);
             CREATE TABLE media (
                 id TEXT PRIMARY KEY,
                 uploader_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
                 message_id INTEGER REFERENCES messages(id) ON DELETE CASCADE,
                 filename TEXT NOT NULL,
                 mime TEXT NOT NULL,
                 size INTEGER NOT NULL,
                 created_at INTEGER NOT NULL
             );
             CREATE INDEX media_message ON media(message_id);
             PRAGMA user_version = 2;
             COMMIT;",
        )?;
        let now = unix_now();
        for (pos, name) in ["discussion", "captures"].iter().enumerate() {
            conn.execute(
                "INSERT INTO channels (name, position, created_at, kind) VALUES (?1, ?2, ?3, 'text')",
                params![name, -2 + pos as i64, now],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn users_and_tokens() {
        let db = Db::open_in_memory().unwrap();
        let u = db.create_user("Alice", "hash", Role::Member).unwrap();
        assert!(db.create_user("alice", "hash", Role::Member).is_err(), "unicité insensible à la casse");
        assert_eq!(db.find_user("ALICE").unwrap().unwrap().id, u.id);

        db.insert_token(u.id, "t1", unix_now() + 60).unwrap();
        db.insert_token(u.id, "old", unix_now() - 1).unwrap();
        assert_eq!(db.find_token_user("t1").unwrap().unwrap().username, "Alice");
        assert!(db.find_token_user("old").unwrap().is_none());
        assert_eq!(db.purge_expired_tokens().unwrap(), 1);

        assert!(db.set_password("alice", "hash2").unwrap());
        assert!(db.find_token_user("t1").unwrap().is_none(), "jetons révoqués");

        assert!(db.set_role("alice", Role::Admin).unwrap());
        assert_eq!(db.count_admins().unwrap(), 1);
        assert!(db.delete_user("alice").unwrap());
        assert!(db.find_user("alice").unwrap().is_none());
    }

    #[test]
    fn channels_seeded_and_managed() {
        let db = Db::open_in_memory().unwrap();
        let seeded = db.channels().unwrap();
        assert_eq!(seeded.len(), 5);
        assert_eq!(seeded.iter().filter(|c| c.kind == ChannelKind::Text).count(), 2);
        assert_eq!(seeded[0].name, "discussion", "les salons textuels en premier");
        let c = db.create_channel("Raid", ChannelKind::Voice, Role::Member, Role::Member).unwrap();
        assert_eq!(c.position, 3);
        assert!(db.delete_channel(c.id).unwrap());
        assert!(!db.delete_channel(c.id).unwrap());
    }

    #[test]
    fn messages_pages_and_attachments() {
        let db = Db::open_in_memory().unwrap();
        let alice = db.create_user("alice", "h", Role::Member).unwrap();
        let bob = db.create_user("bob", "h", Role::Member).unwrap();
        let chan = db.create_channel("t", ChannelKind::Text, Role::Guest, Role::Guest).unwrap();
        for i in 0..5 {
            db.insert_message(chan.id, alice.id, "alice", &format!("m{i}"), &[]).unwrap();
        }
        let (page, more) = db.messages(chan.id, None, 3).unwrap();
        assert!(more);
        assert_eq!(page.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["m2", "m3", "m4"]);
        let (older, more) = db.messages(chan.id, Some(page[0].id), 3).unwrap();
        assert!(!more);
        assert_eq!(older.len(), 2);

        db.insert_media("img1", alice.id, "a.png", "image/png", 10).unwrap();
        // Bob ne peut pas utiliser l'image d'Alice.
        assert!(db.insert_message(chan.id, bob.id, "bob", "vol", &["img1".into()]).is_err());
        let m = db.insert_message(chan.id, alice.id, "alice", "photo", &["img1".into()]).unwrap();
        assert_eq!(m.attachments[0].filename, "a.png");
        assert_eq!(db.media("img1").unwrap().unwrap().channel, Some(chan.id));
        // Une image ne sert qu'une fois.
        assert!(db.insert_message(chan.id, alice.id, "alice", "re", &["img1".into()]).is_err());
        let (last, _) = db.messages(chan.id, None, 1).unwrap();
        assert_eq!(last[0].attachments.len(), 1);
        assert_eq!(db.channel_media(chan.id).unwrap(), ["img1"]);
        assert_eq!(db.delete_message(m.id).unwrap(), ["img1"]);
        assert!(db.media("img1").unwrap().is_none());

        db.insert_media("orphan", alice.id, "o.png", "image/png", 1).unwrap();
        assert!(db.purge_orphan_media(3600).unwrap().is_empty());
        assert_eq!(db.purge_orphan_media(-1).unwrap(), ["orphan"]);
    }

    #[test]
    fn file_database_persists_and_backs_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/unisson.db");
        {
            let db = Db::open(&path).unwrap();
            db.create_user("bob", "h", Role::Admin).unwrap();
            db.backup_to(&dir.path().join("copy.db")).unwrap();
        }
        let reopened = Db::open(&path).unwrap();
        assert!(reopened.find_user("bob").unwrap().is_some());
        let copy = Db::open(&dir.path().join("copy.db")).unwrap();
        assert!(copy.find_user("bob").unwrap().is_some());
    }
}
