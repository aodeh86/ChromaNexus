//! Compatibility mode: devices that ignore per-LED writes get one solid color per frame
//! (sent through the hardware Static path), at most 10 times a second, never repeated.

use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

use crate::model::{Color, DeviceId};

/// Shortest gap between two color updates of one device (10 per second).
pub const MIN_GAP: Duration = Duration::from_millis(100);

/// The average color of a frame (black when empty).
pub fn average(px: &[Color]) -> Color {
    if px.is_empty() {
        return Color::BLACK;
    }
    let n = px.len() as u32;
    let sum = |f: fn(&Color) -> u8| px.iter().map(|c| u32::from(f(c))).sum::<u32>();
    Color::new(
        ((sum(|c| c.r) + n / 2) / n) as u8,
        ((sum(|c| c.g) + n / 2) / n) as u8,
        ((sum(|c| c.b) + n / 2) / n) as u8,
    )
}

#[derive(Debug, Default)]
pub struct Pacer {
    last: HashMap<DeviceId, (Instant, Color)>,
}

/// What to do with a color for one device right now.
#[derive(Debug, PartialEq, Eq)]
pub enum Pace {
    /// Same as the last sent color.
    Same,
    /// Changed, but too soon: try again after this long.
    Wait(Duration),
    /// Send it now.
    Send,
}

impl Pacer {
    pub fn check(&self, id: &DeviceId, c: Color, now: Instant) -> Pace {
        match self.last.get(id) {
            Some((_, prev)) if *prev == c => Pace::Same,
            Some((at, _)) => {
                let since = now.saturating_duration_since(*at);
                if since < MIN_GAP {
                    Pace::Wait(MIN_GAP - since)
                } else {
                    Pace::Send
                }
            }
            None => Pace::Send,
        }
    }

    pub fn sent(&mut self, id: &DeviceId, c: Color, now: Instant) {
        self.last.insert(id.clone(), (now, c));
    }

    /// Forget a device: its next color goes out at once.
    pub fn forget(&mut self, id: &DeviceId) {
        self.last.remove(id);
    }

    pub fn clear(&mut self) {
        self.last.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn average_of_pixels() {
        let a = average(&[Color::new(255, 0, 0), Color::new(0, 0, 255)]);
        assert_eq!(a, Color::new(128, 0, 128));
        assert_eq!(average(&[]), Color::BLACK);
    }

    #[test]
    fn rate_limit_and_dedupe() {
        let id = DeviceId::new("mock", "m");
        let (a, b) = (Color::new(1, 2, 3), Color::new(9, 9, 9));
        let t0 = Instant::now();
        let mut p = Pacer::default();
        assert_eq!(p.check(&id, a, t0), Pace::Send);
        p.sent(&id, a, t0);
        assert_eq!(p.check(&id, a, t0 + Duration::from_secs(5)), Pace::Same);
        assert_eq!(
            p.check(&id, b, t0 + Duration::from_millis(40)),
            Pace::Wait(Duration::from_millis(60))
        );
        assert_eq!(p.check(&id, b, t0 + MIN_GAP), Pace::Send);
        p.forget(&id);
        assert_eq!(p.check(&id, a, t0), Pace::Send);
    }
}
