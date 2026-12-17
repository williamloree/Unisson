//! Mixage des interlocuteurs : un tampon de gigue et un décodeur par session.

use std::collections::HashMap;
use std::time::{Duration, Instant};
use unisson_protocol::{SessionId, VoiceDown, FRAME_SAMPLES};

use crate::codec::Decoder;
use crate::jitter::{JitterBuffer, Pull};

/// Un interlocuteur silencieux depuis ce délai est libéré.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

struct Stream {
    jitter: JitterBuffer,
    decoder: Decoder,
    last_packet: Instant,
    /// Niveau (RMS) de la dernière trame jouée, pour l'indicateur de parole.
    level: f32,
}

#[derive(Clone, Copy)]
struct UserGain {
    volume: f32,
    muted: bool,
}

pub struct Mixer {
    streams: HashMap<SessionId, Stream>,
    gains: HashMap<SessionId, UserGain>,
    frame: Vec<f32>,
    frames_mixed: u64,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

impl Mixer {
    pub fn new() -> Self {
        Self {
            streams: HashMap::new(),
            gains: HashMap::new(),
            frame: vec![0.0; FRAME_SAMPLES],
            frames_mixed: 0,
        }
    }

    pub fn push(&mut self, packet: VoiceDown) {
        let stream = match self.streams.entry(packet.sender) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => match Decoder::new() {
                Ok(decoder) => e.insert(Stream {
                    jitter: JitterBuffer::new(),
                    decoder,
                    last_packet: Instant::now(),
                    level: 0.0,
                }),
                Err(err) => {
                    tracing::error!(error = %err, "création du décodeur impossible");
                    return;
                }
            },
        };
        stream.last_packet = Instant::now();
        stream.jitter.push(packet.seq, packet.end, packet.payload);
    }

    /// Volume local d'une personne (1.0 = inchangé, jusqu'à 2.0).
    pub fn set_volume(&mut self, session: SessionId, volume: f32) {
        let gain = self.gains.entry(session).or_insert(UserGain { volume: 1.0, muted: false });
        gain.volume = volume.clamp(0.0, 2.0);
    }

    /// Coupure locale d'une personne (n'affecte que ce client).
    pub fn set_muted(&mut self, session: SessionId, muted: bool) {
        let gain = self.gains.entry(session).or_insert(UserGain { volume: 1.0, muted: false });
        gain.muted = muted;
    }

    pub fn remove(&mut self, session: SessionId) {
        self.streams.remove(&session);
        self.gains.remove(&session);
    }

    pub fn clear(&mut self) {
        self.streams.clear();
        self.gains.clear();
    }

    /// Sessions en train d'être entendues.
    pub fn speaking(&self) -> Vec<SessionId> {
        let mut v: Vec<_> = self
            .streams
            .iter()
            .filter(|(_, s)| s.jitter.is_playing() && s.level > 1e-4)
            .map(|(id, _)| *id)
            .collect();
        v.sort_unstable();
        v
    }

    /// Produit la trame suivante (20 ms, 48 kHz, mono) dans `out`.
    pub fn mix(&mut self, out: &mut [f32]) {
        out.iter_mut().for_each(|s| *s = 0.0);
        self.frames_mixed += 1;
        if self.frames_mixed % 250 == 0 {
            let now = Instant::now();
            self.streams
                .retain(|_, s| now.duration_since(s.last_packet) < IDLE_TIMEOUT);
        }
        for (session, stream) in &mut self.streams {
            let frame = &mut self.frame;
            match stream.jitter.pull() {
                Pull::Silence => {
                    stream.level = 0.0;
                    continue;
                }
                Pull::Packet(p) => stream.decoder.decode(&p, frame),
                Pull::Fec(next) => stream.decoder.decode_fec(&next, frame),
                Pull::Conceal => stream.decoder.conceal(frame),
            }
            let gain = self
                .gains
                .get(session)
                .copied()
                .unwrap_or(UserGain { volume: 1.0, muted: false });
            let energy = frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32;
            stream.level = energy.sqrt();
            if gain.muted {
                continue;
            }
            for (o, s) in out.iter_mut().zip(frame.iter()) {
                *o += s * gain.volume;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::Encoder;

    fn packets(n: u16) -> Vec<Vec<u8>> {
        let mut enc = Encoder::new(32_000).unwrap();
        let mut phase = 0f32;
        (0..n)
            .map(|_| {
                let frame: Vec<f32> = (0..FRAME_SAMPLES)
                    .map(|_| {
                        phase += 0.06;
                        0.4 * phase.sin()
                    })
                    .collect();
                enc.encode(&frame).unwrap()
            })
            .collect()
    }

    #[test]
    fn mixes_two_speakers_and_applies_local_gain() {
        let mut m = Mixer::new();
        for (seq, p) in packets(10).into_iter().enumerate() {
            for sender in [1, 2] {
                m.push(VoiceDown { sender, seq: seq as u16, end: false, payload: p.clone() });
            }
        }
        let mut out = vec![0.0; FRAME_SAMPLES];
        for _ in 0..5 {
            m.mix(&mut out);
        }
        assert_eq!(m.speaking(), vec![1, 2]);
        let both: f32 = out.iter().map(|s| s.abs()).sum();

        m.set_muted(2, true);
        m.mix(&mut out);
        let one: f32 = out.iter().map(|s| s.abs()).sum();
        assert!(one < both * 0.75, "la coupure locale doit réduire le signal ({one} / {both})");

        m.remove(1);
        m.set_volume(2, 0.0);
        m.set_muted(2, false);
        m.mix(&mut out);
        assert!(out.iter().all(|s| *s == 0.0));
    }
}
