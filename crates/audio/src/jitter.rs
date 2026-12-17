//! Tampon de gigue adaptatif, un par interlocuteur.
//!
//! Les datagrammes arrivent avec des délais variables, parfois dans le désordre
//! ou pas du tout. Le tampon retient quelques trames avant de démarrer la
//! lecture, rend les trames dans l'ordre et signale les trous pour qu'ils soient
//! comblés par la FEC Opus ou le masquage de perte.
//!
//! La profondeur cible s'adapte : elle augmente à chaque trame arrivée trop tard
//! ou à chaque famine, et diminue lentement quand le réseau est stable.

use std::collections::BTreeMap;

pub const MIN_TARGET: usize = 2;
pub const INITIAL_TARGET: usize = 3;
pub const MAX_TARGET: usize = 12;
const MAX_PACKETS: usize = 64;
/// Trames stables (20 ms) avant de réduire la cible d'un cran : 10 s.
const DECAY_FRAMES: u32 = 500;
/// Trames masquées sans aucun paquet avant de considérer la prise de parole finie.
const MAX_CONCEALED: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pull {
    /// Rien à jouer.
    Silence,
    /// Trame reçue normalement.
    Packet(Vec<u8>),
    /// Trame perdue, reconstructible depuis la FEC du paquet suivant fourni.
    Fec(Vec<u8>),
    /// Trame perdue sans FEC disponible : masquage.
    Conceal,
}

struct Packet {
    end: bool,
    payload: Vec<u8>,
}

pub struct JitterBuffer {
    packets: BTreeMap<u64, Packet>,
    last_ext: Option<u64>,
    next: u64,
    playing: bool,
    target: usize,
    concealed: u32,
    stable: u32,
    pub stats: JitterStats,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct JitterStats {
    pub received: u64,
    pub late: u64,
    pub fec: u64,
    pub concealed: u64,
    pub dropped: u64,
}

impl Default for JitterBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl JitterBuffer {
    pub fn new() -> Self {
        Self {
            packets: BTreeMap::new(),
            last_ext: None,
            next: 0,
            playing: false,
            target: INITIAL_TARGET,
            concealed: 0,
            stable: 0,
            stats: JitterStats::default(),
        }
    }

    pub fn target(&self) -> usize {
        self.target
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn buffered(&self) -> usize {
        self.packets.len()
    }

    /// Étend un numéro de séquence 16 bits en 64 bits, au plus près du précédent.
    fn extend(&mut self, seq: u16) -> u64 {
        let ext = match self.last_ext {
            None => (1u64 << 16) + seq as u64,
            Some(last) => {
                let base = last & !0xFFFF;
                [base.wrapping_sub(1 << 16), base, base + (1 << 16)]
                    .into_iter()
                    .map(|b| b + seq as u64)
                    .min_by_key(|c| c.abs_diff(last))
                    .unwrap_or(base + seq as u64)
            }
        };
        if self.last_ext.is_none_or(|l| ext > l) {
            self.last_ext = Some(ext);
        }
        ext
    }

    fn bump_target(&mut self) {
        self.target = (self.target + 1).min(MAX_TARGET);
        self.stable = 0;
    }

    pub fn push(&mut self, seq: u16, end: bool, payload: Vec<u8>) {
        let ext = self.extend(seq);
        self.stats.received += 1;
        if self.playing && ext < self.next {
            self.stats.late += 1;
            self.bump_target();
            return;
        }
        self.packets.insert(ext, Packet { end, payload });
        while self.packets.len() > MAX_PACKETS {
            self.packets.pop_first();
            self.stats.dropped += 1;
        }
    }

    /// À appeler toutes les 20 ms par le mixeur.
    pub fn pull(&mut self) -> Pull {
        if !self.playing {
            let ready = self.packets.len() >= self.target
                || self.packets.values().any(|p| p.end);
            match self.packets.keys().next() {
                Some(&first) if ready => {
                    self.playing = true;
                    self.next = first;
                    self.concealed = 0;
                }
                _ => return Pull::Silence,
            }
        }

        // Dérive d'horloge ou rafale : on rattrape en sautant la plus ancienne trame.
        if self.packets.len() > self.target + 3 {
            if let Some((&first, _)) = self.packets.first_key_value() {
                self.packets.remove(&first);
                self.next = self.next.max(first + 1);
                self.stats.dropped += 1;
            }
        }
        // Trou trop large (longue coupure) : on reprend au premier paquet disponible.
        if let Some(&first) = self.packets.keys().next() {
            if first > self.next + MAX_TARGET as u64 {
                self.next = first;
            }
        }

        self.stable += 1;
        if self.stable >= DECAY_FRAMES {
            self.stable = 0;
            self.target = (self.target - 1).max(MIN_TARGET);
        }

        if let Some(packet) = self.packets.remove(&self.next) {
            self.next += 1;
            self.concealed = 0;
            if packet.end {
                self.playing = false;
            }
            return Pull::Packet(packet.payload);
        }

        // Trame manquante.
        if self.packets.is_empty() {
            self.concealed += 1;
            if self.concealed > MAX_CONCEALED {
                // Fin de parole sans marqueur (perdu) ou famine prolongée.
                self.playing = false;
                self.bump_target();
                return Pull::Silence;
            }
            self.next += 1;
            self.stats.concealed += 1;
            return Pull::Conceal;
        }
        self.next += 1;
        if let Some(next) = self.packets.get(&self.next) {
            self.stats.fec += 1;
            return Pull::Fec(next.payload.clone());
        }
        self.stats.concealed += 1;
        Pull::Conceal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(n: u8) -> Vec<u8> {
        vec![n]
    }

    #[test]
    fn waits_for_target_then_plays_in_order() {
        let mut j = JitterBuffer::new();
        j.push(1, false, p(1));
        j.push(0, false, p(0));
        assert_eq!(j.pull(), Pull::Silence);
        j.push(2, false, p(2));
        assert_eq!(j.pull(), Pull::Packet(p(0)));
        assert_eq!(j.pull(), Pull::Packet(p(1)));
        assert_eq!(j.pull(), Pull::Packet(p(2)));
    }

    #[test]
    fn short_utterance_with_end_flag_plays_immediately() {
        let mut j = JitterBuffer::new();
        j.push(7, true, p(7));
        assert_eq!(j.pull(), Pull::Packet(p(7)));
        assert!(!j.is_playing());
        assert_eq!(j.pull(), Pull::Silence);
    }

    #[test]
    fn uses_fec_then_conceals() {
        let mut j = JitterBuffer::new();
        for s in [0u16, 2, 3] {
            j.push(s, false, p(s as u8));
        }
        assert_eq!(j.pull(), Pull::Packet(p(0)));
        assert_eq!(j.pull(), Pull::Fec(p(2)));
        assert_eq!(j.pull(), Pull::Packet(p(2)));
        assert_eq!(j.pull(), Pull::Packet(p(3)));
        // Plus rien : quelques trames masquées puis arrêt.
        assert_eq!(j.pull(), Pull::Conceal);
        assert_eq!(j.pull(), Pull::Conceal);
        assert_eq!(j.pull(), Pull::Conceal);
        assert_eq!(j.pull(), Pull::Silence);
        assert!(!j.is_playing());
        assert_eq!(j.target(), INITIAL_TARGET + 1);
        assert_eq!(j.stats.fec, 1);
    }

    #[test]
    fn late_packets_grow_target() {
        let mut j = JitterBuffer::new();
        for s in 0..4u16 {
            j.push(s, false, p(s as u8));
        }
        j.pull();
        j.pull();
        j.push(0, false, p(0));
        assert_eq!(j.stats.late, 1);
        assert_eq!(j.target(), INITIAL_TARGET + 1);
    }

    #[test]
    fn handles_sequence_wraparound() {
        let mut j = JitterBuffer::new();
        for s in [65534u16, 65535, 0, 1] {
            j.push(s, false, p(s as u8));
        }
        let order: Vec<_> = (0..4).map(|_| j.pull()).collect();
        assert_eq!(
            order,
            vec![Pull::Packet(p(254)), Pull::Packet(p(255)), Pull::Packet(p(0)), Pull::Packet(p(1))]
        );
    }

    #[test]
    fn catches_up_when_too_deep() {
        let mut j = JitterBuffer::new();
        for s in 0..20u16 {
            j.push(s, false, p(s as u8));
        }
        j.pull();
        for _ in 0..20 {
            j.pull();
        }
        assert!(j.stats.dropped > 0);
    }
}
