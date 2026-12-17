//! Traitements de la voix : niveau, activation vocale, débruitage, limiteur.

use unisson_protocol::FRAME_SAMPLES;

/// Niveau RMS en dBFS (plancher à -100).
pub fn level_db(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return -100.0;
    }
    let energy = frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32;
    if energy <= 1e-10 {
        -100.0
    } else {
        (10.0 * energy.log10()).max(-100.0)
    }
}

/// Limiteur doux : linéaire jusqu'à ±0,8 puis compression vers ±1.
pub fn soft_clip(x: f32) -> f32 {
    const KNEE: f32 = 0.8;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        let over = (a - KNEE) / (1.0 - KNEE);
        x.signum() * (KNEE + (1.0 - KNEE) * over.tanh())
    }
}

/// Activation vocale par seuil, avec maintien pour ne pas couper les fins de mots.
pub struct VoiceGate {
    hangover_frames: u32,
    remaining: u32,
}

impl Default for VoiceGate {
    fn default() -> Self {
        Self::new(15)
    }
}

impl VoiceGate {
    /// `hangover_frames` trames de 20 ms maintenues après le dernier dépassement.
    pub fn new(hangover_frames: u32) -> Self {
        Self {
            hangover_frames,
            remaining: 0,
        }
    }

    pub fn update(&mut self, level_db: f32, threshold_db: f32) -> bool {
        if level_db >= threshold_db {
            self.remaining = self.hangover_frames;
            true
        } else if self.remaining > 0 {
            self.remaining -= 1;
            true
        } else {
            false
        }
    }
}

/// Réduction de bruit RNNoise (réseau de neurones récurrent, en Rust pur).
pub struct Denoiser {
    state: Box<nnnoiseless::DenoiseState<'static>>,
    input: Vec<f32>,
    output: Vec<f32>,
}

impl Default for Denoiser {
    fn default() -> Self {
        Self::new()
    }
}

impl Denoiser {
    pub fn new() -> Self {
        Self {
            state: nnnoiseless::DenoiseState::new(),
            input: vec![0.0; nnnoiseless::DenoiseState::FRAME_SIZE],
            output: vec![0.0; nnnoiseless::DenoiseState::FRAME_SIZE],
        }
    }

    /// Débruite une trame de 20 ms sur place (RNNoise travaille par 10 ms).
    pub fn process(&mut self, frame: &mut [f32]) {
        debug_assert_eq!(frame.len(), FRAME_SAMPLES);
        const SCALE: f32 = 32_768.0;
        for chunk in frame.chunks_mut(nnnoiseless::DenoiseState::FRAME_SIZE) {
            for (i, s) in chunk.iter().enumerate() {
                self.input[i] = s * SCALE;
            }
            self.state.process_frame(&mut self.output, &self.input);
            for (s, o) in chunk.iter_mut().zip(&self.output) {
                *s = o / SCALE;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels() {
        assert_eq!(level_db(&[0.0; 960]), -100.0);
        let full = level_db(&[1.0; 960]);
        assert!(full.abs() < 0.01);
        let half = level_db(&[0.5; 960]);
        assert!((half + 6.02).abs() < 0.05);
    }

    #[test]
    fn soft_clip_is_bounded_and_transparent() {
        assert_eq!(soft_clip(0.5), 0.5);
        assert!(soft_clip(5.0) <= 1.0 && soft_clip(5.0) > 0.9);
        assert!(soft_clip(-5.0) >= -1.0);
    }

    #[test]
    fn gate_holds_after_speech() {
        let mut g = VoiceGate::new(2);
        assert!(!g.update(-60.0, -40.0));
        assert!(g.update(-20.0, -40.0));
        assert!(g.update(-60.0, -40.0));
        assert!(g.update(-60.0, -40.0));
        assert!(!g.update(-60.0, -40.0));
    }

    #[test]
    fn denoiser_attenuates_white_noise() {
        let mut d = Denoiser::new();
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 0.2 - 0.1
        };
        let mut before = 0.0;
        let mut after = 0.0;
        for i in 0..100 {
            let mut frame: Vec<f32> = (0..FRAME_SAMPLES).map(|_| noise()).collect();
            let b = level_db(&frame);
            d.process(&mut frame);
            if i >= 50 {
                before += b;
                after += level_db(&frame);
            }
        }
        assert!(after < before - 10.0, "bruit non atténué : {before} -> {after}");
    }
}
