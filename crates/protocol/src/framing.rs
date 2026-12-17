use serde::{de::DeserializeOwned, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("message trop volumineux ({0} octets)")]
    TooLarge(usize),
    #[error("message illisible : {0}")]
    Decode(#[from] serde_json::Error),
    #[error("erreur d'entrée/sortie : {0}")]
    Io(#[from] std::io::Error),
}

/// Encode un message : longueur u32 big-endian suivie du JSON.
pub fn encode_frame<T: Serialize>(msg: &T) -> Result<Vec<u8>, FrameError> {
    let json = serde_json::to_vec(msg)?;
    if json.len() > crate::MAX_CONTROL_FRAME {
        return Err(FrameError::TooLarge(json.len()));
    }
    let mut out = Vec::with_capacity(4 + json.len());
    out.extend_from_slice(&(json.len() as u32).to_be_bytes());
    out.extend_from_slice(&json);
    Ok(out)
}

pub async fn write_frame<W, T>(writer: &mut W, msg: &T) -> Result<(), FrameError>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let bytes = encode_frame(msg)?;
    writer.write_all(&bytes).await?;
    Ok(())
}

/// Lit un message. Renvoie `Ok(None)` si le flux est fermé proprement entre deux messages.
pub async fn read_frame<R, T>(reader: &mut R) -> Result<Option<T>, FrameError>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    let mut len = [0u8; 4];
    match reader.read_exact(&mut len).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let len = u32::from_be_bytes(len) as usize;
    if len > crate::MAX_CONTROL_FRAME {
        return Err(FrameError::TooLarge(len));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).await?;
    Ok(Some(serde_json::from_slice(&buf)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ClientMessage;

    #[tokio::test]
    async fn roundtrip() {
        let mut buf = Vec::new();
        write_frame(&mut buf, &ClientMessage::Ping { nonce: 7 })
            .await
            .unwrap();
        write_frame(&mut buf, &ClientMessage::LeaveChannel)
            .await
            .unwrap();
        let mut reader = buf.as_slice();
        let a: ClientMessage = read_frame(&mut reader).await.unwrap().unwrap();
        let b: ClientMessage = read_frame(&mut reader).await.unwrap().unwrap();
        assert_eq!(a, ClientMessage::Ping { nonce: 7 });
        assert_eq!(b, ClientMessage::LeaveChannel);
        assert!(read_frame::<_, ClientMessage>(&mut reader)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn rejects_oversized() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&(10_000_000u32).to_be_bytes());
        let mut reader = buf.as_slice();
        assert!(matches!(
            read_frame::<_, ClientMessage>(&mut reader).await,
            Err(FrameError::TooLarge(_))
        ));
    }
}
