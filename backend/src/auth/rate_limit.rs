use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

/// Prune once the map holds this many keys, so it cannot grow forever.
const PRUNE_AT: usize = 10_000;

/// Fixed-window counter per key: (when the window ends, hits in window).
#[derive(Default)]
pub struct RateLimiter {
    hits: Mutex<HashMap<String, (Instant, u32)>>,
}

impl RateLimiter {
    /// Counts one attempt. `Err` holds the time left until the window resets.
    pub fn check(
        &self,
        key: &str,
        limit: u32,
        window: Duration,
        now: Instant,
    ) -> Result<(), Duration> {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        // Drops only expired entries, so every window stays exact; the map holds at most max(PRUNE_AT, live keys) + 1.
        // shortcut: pruning rescans the whole map while more than PRUNE_AT keys are live; move to a time-bucketed map if the limiter ever sees that many live keys
        if hits.len() > PRUNE_AT {
            hits.retain(|_, (reset_at, _)| *reset_at > now);
        }
        let entry = hits.entry(key.to_string()).or_insert((now + window, 0));
        if now >= entry.0 {
            *entry = (now + window, 0);
        }
        if entry.1 >= limit {
            return Err(entry.0 - now);
        }
        entry.1 += 1;
        Ok(())
    }

    /// Forgets `key`, e.g. after a successful login.
    pub fn reset(&self, key: &str) {
        self.hits
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_blocks_after_limit() {
        let rl = RateLimiter::default();
        let w = Duration::from_secs(60);
        let t = Instant::now();
        assert!(rl.check("a", 2, w, t).is_ok());
        assert!(rl.check("a", 2, w, t).is_ok());
        let d = rl.check("a", 2, w, t).unwrap_err();
        assert!(d <= w);
        assert!(rl.check("b", 2, w, t).is_ok());
        assert!(rl.check("a", 2, w, t + Duration::from_secs(61)).is_ok());
    }

    #[test]
    fn reset_clears_the_count() {
        let rl = RateLimiter::default();
        let w = Duration::from_secs(60);
        let t = Instant::now();
        assert!(rl.check("a", 1, w, t).is_ok());
        assert!(rl.check("a", 1, w, t).is_err());
        rl.reset("a");
        assert!(rl.check("a", 1, w, t).is_ok());
    }

    #[test]
    fn prune_keeps_live_entries_of_longer_windows() {
        let rl = RateLimiter::default();
        let t = Instant::now();
        let hour = Duration::from_secs(3600);
        let quarter = Duration::from_secs(900);
        assert!(rl.check("signup", 1, hour, t).is_ok());
        let later = t + Duration::from_secs(960);
        for i in 0..=PRUNE_AT {
            let _ = rl.check(&format!("k{i}"), 5, quarter, later);
        }
        assert!(rl.check("other", 5, quarter, later).is_ok()); // runs the prune
        assert!(rl.check("signup", 1, hour, later).is_err());
    }
}
