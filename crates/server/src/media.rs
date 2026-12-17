//! Transferts d'images sur des flux QUIC dédiés, à côté du flux de contrôle.
//!
//! Chaque transfert ouvre un flux bidirectionnel : une trame [`StreamRequest`],
//! les octets éventuels, puis une trame [`StreamResponse`] (suivie des octets
//! pour un téléchargement). Les images sont stockées dans `data/media/<id>`,
//! leur format est vérifié d'après leur contenu.

use rand::Rng;
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, info, warn};
use unisson_config::ServerConfig;
use unisson_protocol::{
    encode_frame, read_frame, sanitize_filename, sniff_image, Attachment, ErrorCode, Role,
    StreamRequest, StreamResponse,
};

use crate::limits::TokenBucket;
use crate::server::Shared;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Délai maximal d'un transfert complet.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);

/// Identifiant de média : 32 caractères hexadécimaux (128 bits aléatoires).
pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn remove_files(config: &ServerConfig, ids: &[String]) {
    for id in ids.iter().filter(|id| valid_id(id)) {
        if let Err(e) = std::fs::remove_file(config.media_dir().join(id)) {
            if e.kind() != std::io::ErrorKind::NotFound {
                warn!(id, error = %e, "suppression d'image impossible");
            }
        }
    }
}

type Failure = (ErrorCode, String);

fn fail(code: ErrorCode, message: impl Into<String>) -> Failure {
    (code, message.into())
}

/// Accepte les flux de transfert d'une session authentifiée.
pub(crate) async fn transfer_loop(shared: Arc<Shared>, conn: quinn::Connection, user_id: i64, role: Role) {
    let per_minute = shared.config.media.uploads_per_minute.max(1);
    let bucket = Arc::new(parking_lot::Mutex::new(TokenBucket::new(
        f64::from(per_minute) / 60.0,
        per_minute,
    )));
    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let shared = shared.clone();
        let bucket = bucket.clone();
        tokio::spawn(async move {
            let result = tokio::time::timeout(TRANSFER_TIMEOUT, async {
                let request = tokio::time::timeout(REQUEST_TIMEOUT, read_frame::<_, StreamRequest>(&mut recv))
                    .await
                    .map_err(|_| fail(ErrorCode::InvalidRequest, "requête attendue"))?
                    .map_err(|e| fail(ErrorCode::InvalidRequest, e.to_string()))?
                    .ok_or_else(|| fail(ErrorCode::InvalidRequest, "flux vide"))?;
                match request {
                    StreamRequest::Upload { filename, size, .. } => {
                        if !bucket.lock().try_take() {
                            return Err(fail(ErrorCode::RateLimited, "trop d'envois, patientez un instant"));
                        }
                        let attachment = upload(&shared, &mut recv, user_id, &filename, size).await?;
                        let frame = encode_frame(&StreamResponse::Uploaded { attachment })
                            .map_err(|e| fail(ErrorCode::InvalidRequest, e.to_string()))?;
                        send.write_all(&frame)
                            .await
                            .map_err(|e| fail(ErrorCode::InvalidRequest, e.to_string()))?;
                        Ok(())
                    }
                    StreamRequest::Download { id } => {
                        let (mime, data) = download(&shared, &id, user_id, role).await?;
                        let frame = encode_frame(&StreamResponse::Media {
                            mime,
                            size: data.len() as u64,
                        })
                        .map_err(|e| fail(ErrorCode::InvalidRequest, e.to_string()))?;
                        send.write_all(&frame)
                            .await
                            .map_err(|e| fail(ErrorCode::InvalidRequest, e.to_string()))?;
                        send.write_all(&data)
                            .await
                            .map_err(|e| fail(ErrorCode::InvalidRequest, e.to_string()))?;
                        Ok(())
                    }
                }
            })
            .await
            .unwrap_or_else(|_| Err(fail(ErrorCode::InvalidRequest, "transfert trop long")));

            if let Err((code, message)) = result {
                debug!(?code, %message, "transfert refusé");
                if let Ok(frame) = encode_frame(&StreamResponse::Error { code, message }) {
                    let _ = send.write_all(&frame).await;
                }
            }
            let _ = send.finish();
            let _ = tokio::time::timeout(Duration::from_secs(5), send.stopped()).await;
        });
    }
}

async fn upload(
    shared: &Shared,
    recv: &mut quinn::RecvStream,
    user_id: i64,
    filename: &str,
    size: u64,
) -> Result<Attachment, Failure> {
    let media = &shared.config.media;
    if !media.images {
        return Err(fail(ErrorCode::PermissionDenied, "l'envoi d'images est désactivé sur ce serveur"));
    }
    if size == 0 || size > media.max_upload_bytes() {
        return Err(fail(
            ErrorCode::LimitReached,
            format!("image trop volumineuse ({} Mio maximum)", media.max_upload_mb),
        ));
    }
    let mut data = vec![0u8; size as usize];
    recv.read_exact(&mut data)
        .await
        .map_err(|e| fail(ErrorCode::InvalidRequest, format!("transfert interrompu : {e}")))?;
    let mime = sniff_image(&data)
        .ok_or_else(|| fail(ErrorCode::InvalidRequest, "format non pris en charge (PNG, JPEG, GIF ou WebP)"))?;

    let id = hex::encode(rand::thread_rng().gen::<[u8; 16]>());
    let dir = shared.config.media_dir();
    let internal = |e: std::io::Error| {
        warn!(error = %e, "écriture d'image impossible");
        fail(ErrorCode::InvalidRequest, "erreur d'enregistrement sur le serveur")
    };
    tokio::fs::create_dir_all(&dir).await.map_err(internal)?;
    tokio::fs::write(dir.join(&id), &data).await.map_err(internal)?;
    let filename = sanitize_filename(filename);
    if let Err(e) = shared.db.insert_media(&id, user_id, &filename, mime, size) {
        let _ = tokio::fs::remove_file(dir.join(&id)).await;
        warn!(error = %e, "enregistrement d'image impossible");
        return Err(fail(ErrorCode::InvalidRequest, "erreur d'enregistrement sur le serveur"));
    }
    info!(id, size, user_id, "image téléversée");
    Ok(Attachment {
        id,
        filename,
        mime: mime.to_string(),
        size,
    })
}

async fn download(shared: &Shared, id: &str, user_id: i64, role: Role) -> Result<(String, Vec<u8>), Failure> {
    let not_found = || fail(ErrorCode::NotFound, "image introuvable");
    if !valid_id(id) {
        return Err(not_found());
    }
    let record = shared.db.media(id).ok().flatten().ok_or_else(not_found)?;
    let permitted = match record.channel {
        Some(channel) => shared.readable_channel(channel, role).is_some(),
        // Pas encore envoyée : visible seulement par la personne qui l'a téléversée.
        None => record.uploader_id == Some(user_id),
    };
    if !permitted {
        return Err(not_found());
    }
    let data = tokio::fs::read(shared.config.media_dir().join(id))
        .await
        .map_err(|_| not_found())?;
    Ok((record.mime, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_strict() {
        assert!(valid_id("0123456789abcdef0123456789abcdef"));
        assert!(!valid_id("0123456789ABCDEF0123456789abcdef"));
        assert!(!valid_id("../../etc/passwd"));
        assert!(!valid_id(""));
    }
}
