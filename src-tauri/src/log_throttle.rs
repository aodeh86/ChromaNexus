//! Keeps a repeating warning from flooding the log: the first occurrence is logged, repeats of
//! the same message are counted and summarized at most once per `EVERY`, and a new message (or
//! the end of the run of failures) is logged at once.

use std::time::{Duration, Instant};

pub const EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub struct Throttle {
    last: Option<String>,
    since: Option<Instant>,
    repeats: u64,
}

impl Throttle {
    pub const fn new() -> Self {
        Self {
            last: None,
            since: None,
            repeats: 0,
        }
    }

    /// What to log for `msg` now, if anything.
    pub fn check(&mut self, msg: &str, now: Instant) -> Option<String> {
        if self.last.as_deref() == Some(msg) {
            self.repeats += 1;
            let due = self.since.is_none_or(|t| now.duration_since(t) >= EVERY);
            if !due {
                return None;
            }
            let n = std::mem::take(&mut self.repeats);
            self.since = Some(now);
            return Some(format!("{msg} (repeated {n} times)"));
        }
        let mut out = String::new();
        if self.repeats > 0 {
            if let Some(prev) = &self.last {
                out = format!("{prev} (repeated {} more times)\n", self.repeats);
            }
        }
        self.last = Some(msg.to_string());
        self.since = Some(now);
        self.repeats = 0;
        out.push_str(msg);
        Some(out)
    }

    /// The failure stopped: log how many repeats were held back, then start fresh.
    pub fn clear(&mut self) -> Option<String> {
        let out = match (&self.last, self.repeats) {
            (Some(prev), n) if n > 0 => Some(format!("{prev} (repeated {n} more times)")),
            _ => None,
        };
        *self = Self::new();
        out
    }
}

/// Log a warning through a throttle.
#[macro_export]
macro_rules! warn_throttled {
    ($t:expr, $($arg:tt)*) => {{
        let msg = format!($($arg)*);
        if let Some(line) = $t.check(&msg, std::time::Instant::now()) {
            tracing::warn!("{line}");
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_are_summarized_once_a_minute() {
        let mut t = Throttle::new();
        let t0 = Instant::now();
        assert_eq!(t.check("busy", t0).as_deref(), Some("busy"));
        for s in 1..60 {
            assert_eq!(t.check("busy", t0 + Duration::from_secs(s)), None);
        }
        assert_eq!(
            t.check("busy", t0 + Duration::from_secs(60)).as_deref(),
            Some("busy (repeated 60 times)")
        );
        assert_eq!(t.check("busy", t0 + Duration::from_secs(61)), None);
    }

    #[test]
    fn new_message_and_clear_flush_the_count() {
        let mut t = Throttle::new();
        let t0 = Instant::now();
        t.check("busy", t0);
        t.check("busy", t0);
        t.check("busy", t0);
        assert_eq!(
            t.check("gone", t0).as_deref(),
            Some("busy (repeated 2 more times)\ngone")
        );
        t.check("gone", t0);
        assert_eq!(t.clear().as_deref(), Some("gone (repeated 1 more times)"));
        assert_eq!(t.clear(), None);
        assert_eq!(t.check("gone", t0).as_deref(), Some("gone"));
    }
}
