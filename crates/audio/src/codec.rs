//! Encodeur et décodeur Opus configurés pour la voix (48 kHz, mono, 20 ms).

use unisson_protocol::{FRAME_SAMPLES, MAX_VOICE_PAYLOAD, SAMPLE_RATE};

#[derive(Debug, thiserror::Error)]
#[error("Opus : {0}")]
pub struct CodecError(#[from] opus::Error);

pub struct Encoder {
    inner: opus::Encoder,
    bitrate: u32,
    out: Vec<u8>,
}

impl Encoder {
    pub fn new(bitrate: u32) -> Result<Self, CodecError> {
        let mut inner = opus::Encoder::new(SAMPLE_RATE, opus::Channels::Mono, opus::Application::Voip)?;
        // FEC intégrée : chaque paquet transporte une copie basse qualité du
        // précédent, ce qui permet de reconstruire une trame perdue isolée.
        inner.set_inband_fec(true)?;
        inner.set_packet_loss_perc(10)?;
        inner.set_vbr(true)?;
        let mut encoder = Self {
            inner,
            bitrate: 0,
            out: vec![0; MAX_VOICE_PAYLOAD],
        };
        encoder.set_bitrate(bitrate)?;
        Ok(encoder)
    }

    pub fn set_bitrate(&mut self, bitrate: u32) -> Result<(), CodecError> {
        let bitrate = bitrate.clamp(6_000, 510_000);
        if bitrate != self.bitrate {
            self.inner.set_bitrate(opus::Bitrate::Bits(bitrate as i32))?;
            self.bitrate = bitrate;
        }
        Ok(())
    }

    pub fn bitrate(&self) -> u32 {
        self.bitrate
    }

    /// Encode une trame de [`FRAME_SAMPLES`] échantillons.
    pub fn encode(&mut self, frame: &[f32]) -> Result<Vec<u8>, CodecError> {
        debug_assert_eq!(frame.len(), FRAME_SAMPLES);
        let n = self.inner.encode_float(frame, &mut self.out)?;
        Ok(self.out[..n].to_vec())
    }
}

pub struct Decoder {
    inner: opus::Decoder,
}

impl Decoder {
    pub fn new() -> Result<Self, CodecError> {
        Ok(Self {
            inner: opus::Decoder::new(SAMPLE_RATE, opus::Channels::Mono)?,
        })
    }

    /// Décode un paquet dans `out` (au moins [`FRAME_SAMPLES`]). En cas d'erreur,
    /// la trame est masquée plutôt que laissée silencieuse.
    pub fn decode(&mut self, packet: &[u8], out: &mut [f32]) {
        if self.inner.decode_float(packet, out, false).is_err() {
            self.conceal(out);
        }
    }

    /// Reconstruit la trame manquante à partir de la FEC du paquet suivant.
    pub fn decode_fec(&mut self, next_packet: &[u8], out: &mut [f32]) {
        if self
            .inner
            .decode_float(next_packet, &mut out[..FRAME_SAMPLES], true)
            .is_err()
        {
            self.conceal(out);
        }
    }

    /// Masquage de perte (PLC) : extrapole la trame manquante.
    pub fn conceal(&mut self, out: &mut [f32]) {
        if self
            .inner
            .decode_float(&[], &mut out[..FRAME_SAMPLES], false)
            .is_err()
        {
            out.iter_mut().for_each(|s| *s = 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(phase: &mut f32) -> Vec<f32> {
        (0..FRAME_SAMPLES)
            .map(|_| {
                *phase += 2.0 * std::f32::consts::PI * 440.0 / SAMPLE_RATE as f32;
                0.5 * phase.sin()
            })
            .collect()
    }

    #[test]
    fn roundtrip_preserves_energy() {
        let mut enc = Encoder::new(40_000).unwrap();
        let mut dec = Decoder::new().unwrap();
        let mut phase = 0.0;
        let mut out = vec![0.0; FRAME_SAMPLES];
        let mut energy = 0.0;
        for i in 0..10 {
            let packet = enc.encode(&tone(&mut phase)).unwrap();
            assert!(!packet.is_empty() && packet.len() <= MAX_VOICE_PAYLOAD);
            dec.decode(&packet, &mut out);
            if i > 2 {
                energy = out.iter().map(|s| s * s).sum::<f32>() / FRAME_SAMPLES as f32;
            }
        }
        // Sinus d'amplitude 0,5 : énergie moyenne 0,125.
        assert!(energy > 0.05, "énergie décodée trop faible : {energy}");
    }

    #[test]
    fn loss_recovery_produces_audio() {
        let mut enc = Encoder::new(40_000).unwrap();
        let mut dec = Decoder::new().unwrap();
        let mut phase = 0.0;
        let packets: Vec<_> = (0..6).map(|_| enc.encode(&tone(&mut phase)).unwrap()).collect();
        let mut out = vec![0.0; FRAME_SAMPLES];
        for p in &packets[..4] {
            dec.decode(p, &mut out);
        }
        dec.decode_fec(&packets[5], &mut out);
        assert!(out.iter().any(|s| s.abs() > 0.01));
        dec.conceal(&mut out);
        assert_eq!(out.len(), FRAME_SAMPLES);
    }
}
