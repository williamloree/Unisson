//! Paquets voix transportés en datagrammes QUIC.
//!
//! ```text
//! client -> serveur : [kind=1][seq: u16][flags: u8][opus...]
//! serveur -> client : [kind=1][sender: u32][seq: u16][flags: u8][opus...]
//! ```
//! Le bit 0 de `flags` marque la dernière trame d'une prise de parole.

use crate::{SessionId, MAX_VOICE_PAYLOAD};

const KIND_VOICE: u8 = 1;
const FLAG_END: u8 = 0b0000_0001;

pub const VOICE_UP_HEADER: usize = 4;
pub const VOICE_DOWN_HEADER: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceUp {
    pub seq: u16,
    /// Dernière trame de la prise de parole.
    pub end: bool,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceDown {
    pub sender: SessionId,
    pub seq: u16,
    pub end: bool,
    pub payload: Vec<u8>,
}

impl VoiceUp {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(VOICE_UP_HEADER + self.payload.len());
        out.push(KIND_VOICE);
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.push(if self.end { FLAG_END } else { 0 });
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < VOICE_UP_HEADER || data[0] != KIND_VOICE {
            return None;
        }
        let payload = &data[VOICE_UP_HEADER..];
        if payload.len() > MAX_VOICE_PAYLOAD {
            return None;
        }
        Some(Self {
            seq: u16::from_be_bytes([data[1], data[2]]),
            end: data[3] & FLAG_END != 0,
            payload: payload.to_vec(),
        })
    }
}

/// Construit le datagramme relayé à partir d'un datagramme montant déjà validé,
/// sans décoder la charge utile.
pub fn relay_datagram(sender: SessionId, up: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(up.len() + 4);
    out.push(KIND_VOICE);
    out.extend_from_slice(&sender.to_be_bytes());
    out.extend_from_slice(&up[1..]);
    out
}

impl VoiceDown {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(VOICE_DOWN_HEADER + self.payload.len());
        out.push(KIND_VOICE);
        out.extend_from_slice(&self.sender.to_be_bytes());
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.push(if self.end { FLAG_END } else { 0 });
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < VOICE_DOWN_HEADER || data[0] != KIND_VOICE {
            return None;
        }
        let payload = &data[VOICE_DOWN_HEADER..];
        if payload.len() > MAX_VOICE_PAYLOAD {
            return None;
        }
        Some(Self {
            sender: u32::from_be_bytes([data[1], data[2], data[3], data[4]]),
            seq: u16::from_be_bytes([data[5], data[6]]),
            end: data[7] & FLAG_END != 0,
            payload: payload.to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_roundtrip_and_relay() {
        let up = VoiceUp {
            seq: 65535,
            end: true,
            payload: vec![1, 2, 3],
        };
        let bytes = up.encode();
        assert_eq!(VoiceUp::decode(&bytes).unwrap(), up);

        let down = VoiceDown::decode(&relay_datagram(42, &bytes)).unwrap();
        assert_eq!(
            down,
            VoiceDown {
                sender: 42,
                seq: 65535,
                end: true,
                payload: vec![1, 2, 3]
            }
        );
        assert_eq!(VoiceDown::decode(&down.encode()).unwrap(), down);
    }

    #[test]
    fn rejects_garbage() {
        assert!(VoiceUp::decode(&[]).is_none());
        assert!(VoiceUp::decode(&[9, 0, 0, 0]).is_none());
        assert!(VoiceUp::decode(&vec![1u8; VOICE_UP_HEADER + MAX_VOICE_PAYLOAD + 1]).is_none());
        assert!(VoiceDown::decode(&[1, 0, 0]).is_none());
    }
}
