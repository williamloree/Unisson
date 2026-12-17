//! Rééchantillonnage linéaire en flux continu.
//!
//! Suffisant pour la voix (bande utile < 8 kHz) entre les fréquences usuelles
//! des cartes son (44,1 / 48 / 96 kHz) et les 48 kHz du réseau.

pub struct Resampler {
    step: f64,
    pos: f64,
    prev: f32,
    passthrough: bool,
}

impl Resampler {
    pub fn new(from_rate: u32, to_rate: u32) -> Self {
        Self {
            step: from_rate as f64 / to_rate as f64,
            pos: 0.0,
            prev: 0.0,
            passthrough: from_rate == to_rate,
        }
    }

    /// Ajoute à `out` les échantillons rééchantillonnés de `input`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.passthrough {
            out.extend_from_slice(input);
            return;
        }
        let Some(&last) = input.last() else { return };
        let n = input.len() as f64;
        // `pos` est exprimé en échantillons d'entrée ; l'indice -1 désigne le
        // dernier échantillon du bloc précédent.
        while self.pos < n - 1.0 {
            let i = self.pos.floor();
            let frac = (self.pos - i) as f32;
            let a = if i < 0.0 { self.prev } else { input[i as usize] };
            let b = input[(i + 1.0) as usize];
            out.push(a + (b - a) * frac);
            self.pos += self.step;
        }
        self.pos -= n;
        self.prev = last;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_is_respected_across_blocks() {
        for (from, to) in [(44_100, 48_000), (48_000, 44_100), (96_000, 48_000), (16_000, 48_000)] {
            let mut r = Resampler::new(from, to);
            let mut out = Vec::new();
            let block = vec![0.25f32; 441];
            let blocks = 200;
            for _ in 0..blocks {
                r.process(&block, &mut out);
            }
            let expected = (441 * blocks) as f64 * to as f64 / from as f64;
            assert!((out.len() as f64 - expected).abs() < 3.0, "{from}->{to}: {} vs {expected}", out.len());
            assert!(out.iter().skip(1).all(|s| (*s - 0.25).abs() < 1e-6));
        }
    }

    #[test]
    fn interpolates_continuously() {
        let mut r = Resampler::new(1, 2);
        let mut out = Vec::new();
        r.process(&[0.0, 1.0], &mut out);
        r.process(&[2.0, 3.0], &mut out);
        assert_eq!(out, vec![0.0, 0.5, 1.0, 1.5, 2.0, 2.5]);
    }
}
