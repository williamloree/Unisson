//! Limiteurs de débit contre les abus.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

/// Seau à jetons : `capacity` jetons, rechargés à `rate` par seconde.
#[derive(Debug)]
pub struct TokenBucket {
    capacity: f64,
    tokens: f64,
    rate: f64,
    last: Instant,
}

impl TokenBucket {
    pub fn new(rate_per_sec: f64, burst: u32) -> Self {
        Self {
            capacity: burst.max(1) as f64,
            tokens: burst.max(1) as f64,
            rate: rate_per_sec,
            last: Instant::now(),
        }
    }

    pub fn try_take(&mut self) -> bool {
        self.try_take_at(Instant::now())
    }

    fn try_take_at(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + elapsed * self.rate).min(self.capacity);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// Bloque une adresse IP pendant une minute après trop d'échecs d'authentification.
#[derive(Debug)]
pub struct AuthLimiter {
    max_failures: u32,
    window: Duration,
    entries: HashMap<IpAddr, (Instant, u32)>,
}

impl AuthLimiter {
    pub fn new(max_failures_per_minute: u32) -> Self {
        Self {
            max_failures: max_failures_per_minute.max(1),
            window: Duration::from_secs(60),
            entries: HashMap::new(),
        }
    }

    pub fn is_blocked(&mut self, ip: IpAddr) -> bool {
        let now = Instant::now();
        match self.entries.get(&ip) {
            Some((start, _)) if now.duration_since(*start) > self.window => {
                self.entries.remove(&ip);
                false
            }
            Some((_, count)) => *count >= self.max_failures,
            None => false,
        }
    }

    pub fn record_failure(&mut self, ip: IpAddr) {
        let now = Instant::now();
        let window = self.window;
        let entry = self.entries.entry(ip).or_insert((now, 0));
        if now.duration_since(entry.0) > window {
            *entry = (now, 0);
        }
        entry.1 += 1;
        if self.entries.len() > 10_000 {
            self.entries
                .retain(|_, (start, _)| now.duration_since(*start) <= window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_limits_and_refills() {
        let mut b = TokenBucket::new(10.0, 2);
        let t0 = b.last;
        assert!(b.try_take_at(t0));
        assert!(b.try_take_at(t0));
        assert!(!b.try_take_at(t0));
        assert!(b.try_take_at(t0 + Duration::from_millis(100)));
        assert!(!b.try_take_at(t0 + Duration::from_millis(100)));
    }

    #[test]
    fn auth_limiter_blocks() {
        let mut l = AuthLimiter::new(3);
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        for _ in 0..3 {
            assert!(!l.is_blocked(ip));
            l.record_failure(ip);
        }
        assert!(l.is_blocked(ip));
        assert!(!l.is_blocked("10.0.0.2".parse().unwrap()));
    }
}
