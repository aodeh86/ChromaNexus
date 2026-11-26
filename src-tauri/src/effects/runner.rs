//! Drives one effect: speed clock, brightness, change detection. No clock of its own and no
//! allocation per frame, so the engine decides when to tick and tests stay deterministic.

use std::time::Duration;

use super::{speed_mul, Effect, EffectParams, Frame, Layout};
use crate::model::Color;

/// Longest time step the clock accepts; a stalled process does not make effects jump.
const MAX_STEP: Duration = Duration::from_millis(250);

pub struct Runner {
    effect: Box<dyn Effect>,
    animated: bool,
    /// Requested clock multiplier from the speed setting (before the effect's own cap).
    want_mul: f32,
    /// Effective clock multiplier: `want_mul` limited by the effect's `max_speed_mul`.
    mul: f32,
    /// 0..=100
    brightness: u8,
    layout: Layout,
    /// Per-device brightness in percent (state brightness), parallel to the layout.
    pcts: Vec<u8>,
    frame: Frame,
    /// What was last sent, per device (`None` until the first send).
    sent: Vec<Option<Vec<Color>>>,
    dirty: Vec<bool>,
    phase: f64,
}

impl Runner {
    pub fn new(id: &str, params: &EffectParams) -> Option<Self> {
        let effect = super::create(id, params)?;
        let want_mul = speed_mul(params.speed);
        Some(Self {
            animated: effect.animated(),
            mul: want_mul.min(effect.max_speed_mul()),
            want_mul,
            effect,
            brightness: params.brightness.min(100),
            layout: Layout::default(),
            pcts: vec![],
            frame: vec![],
            sent: vec![],
            dirty: vec![],
            phase: 0.0,
        })
    }

    /// Replace the devices; everything is considered unsent afterwards.
    pub fn set_layout(&mut self, layout: Layout, pcts: Vec<u8>) {
        debug_assert_eq!(layout.devices.len(), pcts.len());
        self.frame = layout.blank_frame();
        self.sent = vec![None; layout.devices.len()];
        self.dirty = vec![true; layout.devices.len()];
        self.pcts = pcts;
        self.layout = layout;
    }

    /// Change speed and brightness without losing the effect's position in time.
    pub fn retune(&mut self, params: &EffectParams) {
        self.want_mul = speed_mul(params.speed);
        self.mul = self.want_mul.min(self.effect.max_speed_mul());
        self.brightness = params.brightness.min(100);
        self.sent.fill(None);
    }

    /// Rebuild the effect with new parameters (colors) but keep the clock position, so the
    /// animation carries on instead of jumping back to its start.
    pub fn reparam(&mut self, id: &str, params: &EffectParams) -> bool {
        let Some(effect) = super::create(id, params) else {
            return false;
        };
        self.animated = effect.animated();
        self.effect = effect;
        self.retune(params);
        true
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn is_empty(&self) -> bool {
        self.layout.devices.is_empty()
    }

    pub fn animated(&self) -> bool {
        self.animated
    }

    /// Advance the clock by `dt` and render.
    pub fn step(&mut self, dt: Duration) {
        self.phase += f64::from(self.mul) * dt.min(MAX_STEP).as_secs_f64();
        self.render_at(Duration::from_secs_f64(self.phase));
    }

    /// Render effect time `t` (already speed scaled) into the frame.
    pub fn render_at(&mut self, t: Duration) {
        self.effect.render(t, &self.layout, &mut self.frame);
        let b = u32::from(self.brightness);
        for (i, (_, px)) in self.frame.iter_mut().enumerate() {
            let k = (b * u32::from(self.pcts[i].min(100)) * 255 + 5_000) / 10_000;
            if k < 255 {
                for c in px.iter_mut() {
                    *c = Color::new(
                        ((u32::from(c.r) * k + 127) / 255) as u8,
                        ((u32::from(c.g) * k + 127) / 255) as u8,
                        ((u32::from(c.b) * k + 127) / 255) as u8,
                    );
                }
            }
            self.dirty[i] = self.sent[i].as_deref() != Some(&px[..]);
        }
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// Does any device in `range` differ from what was last sent?
    pub fn any_dirty(&self, range: std::ops::Range<usize>) -> bool {
        self.dirty[range].iter().any(|d| *d)
    }

    /// Record `range` as sent.
    pub fn commit(&mut self, range: std::ops::Range<usize>) {
        for i in range {
            match &mut self.sent[i] {
                Some(v) => {
                    v.clear();
                    v.extend_from_slice(&self.frame[i].1);
                }
                slot @ None => *slot = Some(self.frame[i].1.clone()),
            }
            self.dirty[i] = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::DeviceLayout;
    use crate::model::DeviceId;

    fn runner(id: &str, params: &EffectParams) -> Runner {
        let mut r = Runner::new(id, params).unwrap();
        r.set_layout(
            Layout {
                devices: vec![
                    DeviceLayout::linear(DeviceId::new("mock", "a"), "mock", &[8]),
                    DeviceLayout::linear(DeviceId::new("mock", "b"), "mock", &[8]),
                ],
            },
            vec![100, 50],
        );
        r
    }

    #[test]
    fn brightness_and_device_percent_scale() {
        let p = EffectParams {
            colors: vec![Color::new(200, 100, 0), Color::new(200, 100, 0)],
            ..EffectParams::default()
        };
        let mut r = runner("static_gradient", &p);
        r.render_at(Duration::ZERO);
        assert_eq!(r.frame()[0].1[0], Color::new(200, 100, 0));
        assert_eq!(r.frame()[1].1[0], Color::new(100, 50, 0));
        let q = EffectParams {
            brightness: 50,
            ..p.clone()
        };
        r.retune(&q);
        r.render_at(Duration::ZERO);
        assert_eq!(r.frame()[0].1[0], Color::new(100, 50, 0));
        assert_eq!(r.frame()[1].1[0], Color::new(50, 25, 0));
    }

    #[test]
    fn reparam_changes_colors_and_keeps_the_clock() {
        let red = EffectParams {
            colors: vec![Color::new(255, 0, 0)],
            ..EffectParams::default()
        };
        let blue = EffectParams {
            colors: vec![Color::new(0, 0, 255)],
            ..EffectParams::default()
        };
        let mut r = runner("breathing", &red);
        r.step(Duration::from_millis(200));
        let phase = r.phase;
        assert!(r.reparam("breathing", &blue));
        assert_eq!(r.phase, phase);
        r.render_at(Duration::from_secs(2));
        let px = r.frame()[0].1[0];
        assert!(px.b > 0 && px.r == 0);
        assert!(!r.reparam("nope", &blue));
    }

    #[test]
    fn dirty_tracking_skips_identical_frames() {
        let mut r = runner("static_gradient", &EffectParams::default());
        r.render_at(Duration::ZERO);
        assert!(r.any_dirty(0..2));
        r.commit(0..2);
        r.render_at(Duration::from_secs(5));
        assert!(!r.any_dirty(0..2));
        r.retune(&EffectParams::default());
        r.render_at(Duration::ZERO);
        assert!(r.any_dirty(0..2), "retune forces a resend");
    }

    #[test]
    fn clock_scales_with_speed_and_caps_steps() {
        let slow = EffectParams {
            speed: 0,
            ..EffectParams::default()
        };
        let fast = EffectParams {
            speed: 100,
            ..EffectParams::default()
        };
        let (mut a, mut b) = (runner("breathing", &slow), runner("breathing", &fast));
        a.step(Duration::from_millis(100));
        b.step(Duration::from_millis(100));
        assert!((b.phase / a.phase - 16.0).abs() < 1e-3);
        let mut c = runner("breathing", &EffectParams::default());
        c.step(Duration::from_secs(60));
        assert!(c.phase <= 0.25 + 1e-9);
    }

    /// Rising edges of "LED 0 is lit" over one second of wall time, stepping 10 ms at a time.
    fn flashes_per_second(id: &str, speed: u8) -> usize {
        let p = EffectParams {
            speed,
            ..EffectParams::default()
        };
        let mut r = runner(id, &p);
        let (mut was, mut edges) = (false, 0usize);
        for _ in 0..400 {
            r.step(Duration::from_millis(10));
            let px = r.frame()[0].1[0];
            let on = u32::from(px.r) + u32::from(px.g) + u32::from(px.b) > 300;
            if on && !was {
                edges += 1;
            }
            was = on;
        }
        // 400 steps of 10 ms is 4 s of wall time, but the first frame may count one extra edge.
        edges / 4
    }

    #[test]
    fn strobe_rate_is_capped_at_every_speed() {
        // At the natural speed it is the safe 3 Hz default.
        let n = flashes_per_second("strobe", 50);
        assert!((2..=4).contains(&n), "{n}");
        for speed in [0, 25, 50, 75, 100] {
            let n = flashes_per_second("strobe", speed);
            assert!(n <= 8, "speed {speed}: {n} flashes per second");
        }
        // Full speed is clamped to the cap, not 12 Hz.
        assert!(flashes_per_second("strobe", 100) >= 7);
    }

    #[test]
    fn same_time_same_frame() {
        let mut a = runner("fire", &EffectParams::default());
        let mut b = runner("fire", &EffectParams::default());
        a.render_at(Duration::from_millis(777));
        a.render_at(Duration::from_millis(31));
        a.render_at(Duration::from_millis(777));
        b.render_at(Duration::from_millis(777));
        assert_eq!(a.frame(), b.frame());
    }
}
