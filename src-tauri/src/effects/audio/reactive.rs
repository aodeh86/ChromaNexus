//! The reactive effects: lights that follow the PC's sound output.
//!
//! Each effect reads the latest [`Levels`](super::Levels) once per frame through its
//! [`Feed`]. The first frame opens the audio feed; dropping the effect (stop or replace) lets it
//! go. Without a sound device the effect shows a static dim glow; when it hears nothing it
//! breathes a faint idle glow, so the lights never look broken.

use std::time::Duration;

use super::analysis::BANDS;
use super::{Feed, Levels, Status};
use crate::effects::color::{hsv, lerp, scale, smooth, to_hsv};
use crate::effects::library::each_led;
use crate::effects::{Def, Effect, Frame, Layout};
use crate::model::{Color, SceneCategory};

macro_rules! described {
    ($s:literal) => {
        concat!(
            $s,
            " Listens to your PC's sound output only while a Reactive scene is on. Nothing is recorded."
        )
    };
}

/// Catalog entries, appended to the effect catalog.
pub(in crate::effects) const DEFS: &[Def] = &[
    Def {
        id: "reactive_beat_pulse",
        name: "Beat Pulse",
        description: described!("Every light flashes on the beat of whatever your PC is playing."),
        labels: &["Flash", "Idle"],
        colors: &[(255, 0, 170), (40, 0, 110)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_spectrum_bars",
        name: "Spectrum Bars",
        description: described!(
            "Bass to treble spread along each device, rising and falling with the music."
        ),
        labels: &["Low", "High"],
        colors: &[(0, 229, 255), (255, 0, 170)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_bass_hit",
        name: "Bass Hit",
        description: described!("Bass makes the lights swell bright and push their color."),
        labels: &["Color"],
        colors: &[(0, 140, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_volume_meter",
        name: "Volume Meter",
        description: described!("A level meter along each device, green to yellow to red."),
        labels: &[],
        colors: &[],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
];

/// Instantiate a reactive effect on the live audio feed.
pub fn create(id: &str, colors: &[Color]) -> Option<Box<dyn Effect>> {
    build(id, colors, Feed::live())
}

/// Instantiate a reactive effect on a given feed.
pub fn build(id: &str, colors: &[Color], feed: Feed) -> Option<Box<dyn Effect>> {
    let c = |i: usize, d: Color| colors.get(i).copied().unwrap_or(d);
    Some(match id {
        "reactive_beat_pulse" => Box::new(BeatPulse {
            ear: Ear::new(feed),
            flash: c(0, Color::new(255, 0, 170)),
            idle: c(1, Color::new(40, 0, 110)),
        }),
        "reactive_spectrum_bars" => Box::new(SpectrumBars {
            ear: Ear::new(feed),
            low: c(0, Color::new(0, 229, 255)),
            high: c(1, Color::new(255, 0, 170)),
        }),
        "reactive_bass_hit" => Box::new(BassHit {
            ear: Ear::new(feed),
            color: c(0, Color::new(0, 140, 255)),
        }),
        "reactive_volume_meter" => Box::new(VolumeMeter {
            ear: Ear::new(feed),
            hold: 0.0,
            hold_age: 0.0,
        }),
        _ => return None,
    })
}

/// What an effect needs each frame: the levels, the time step and a decaying beat flash.
struct Ear {
    feed: Feed,
    last_t: Option<f32>,
    seen_seq: Option<u32>,
    beat: f32,
}

/// One frame of input.
struct Heard {
    lv: Levels,
    dt: f32,
    t: f32,
    /// 1 right after a beat, decaying over about a quarter second.
    beat: f32,
}

impl Heard {
    /// Floor brightness: a faint breathing glow when idle, a steady dim one without a device.
    fn glow(&self) -> f32 {
        match self.lv.status {
            Status::Active => 0.07 + 0.05 * (0.5 - 0.5 * (self.t * 0.9).cos()),
            _ => 0.22,
        }
    }

    /// No audio to react to (no device, or the feed is not up yet).
    fn deaf(&self) -> bool {
        self.lv.status != Status::Active
    }
}

impl Ear {
    fn new(feed: Feed) -> Self {
        Self {
            feed,
            last_t: None,
            seen_seq: None,
            beat: 0.0,
        }
    }

    fn listen(&mut self, t: Duration) -> Heard {
        let lv = self.feed.levels();
        let t = t.as_secs_f32();
        let dt = self.last_t.map_or(0.0, |l| (t - l).clamp(0.0, 0.25));
        self.last_t = Some(t);
        // Beats that happened before this effect started do not flash.
        let seen = *self.seen_seq.get_or_insert(lv.beat_seq);
        if lv.beat_seq != seen {
            self.beat = self.beat.max(0.55 + 0.45 * lv.beat_strength);
            self.seen_seq = Some(lv.beat_seq);
        }
        self.beat *= (-dt / 0.2).exp();
        Heard {
            lv,
            dt,
            t,
            beat: self.beat,
        }
    }
}

// ---- Beat Pulse ----------------------------------------------------------------------------

struct BeatPulse {
    ear: Ear,
    flash: Color,
    idle: Color,
}

impl Effect for BeatPulse {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        let breath = ((h.glow() - 0.07) / 0.05).clamp(0.0, 1.0);
        let rest = scale(self.idle, if h.deaf() { 0.5 } else { 0.4 + 0.2 * breath });
        let c = lerp(rest, self.flash, smooth(h.beat));
        each_led(layout, out, |_, _, _| c);
    }
}

// ---- Spectrum Bars -------------------------------------------------------------------------

struct SpectrumBars {
    ear: Ear,
    low: Color,
    high: Color,
}

impl Effect for SpectrumBars {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        let floor = h.glow() * 0.5;
        let (low, high) = (self.low, self.high);
        let bands = h.lv.bands;
        let deaf = h.deaf();
        each_led(layout, out, |_, _, u| {
            let v = if deaf { 0.0 } else { band_at(&bands, u) };
            let k = floor + (1.0 - floor) * v.powf(0.8);
            scale(lerp(low, high, u), k)
        });
    }
}

/// Spectrum value at position `u` (0..=1 across the device), interpolated between bands.
fn band_at(bands: &[f32; BANDS], u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0) * (BANDS - 1) as f32;
    let i = (x.floor() as usize).min(BANDS - 2);
    let f = x - i as f32;
    bands[i] * (1.0 - f) + bands[i + 1] * f
}

// ---- Bass Hit ------------------------------------------------------------------------------

struct BassHit {
    ear: Ear,
    color: Color,
}

impl Effect for BassHit {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        let (hue, sat, _) = to_hsv(self.color);
        let punch = if h.deaf() {
            0.0
        } else {
            (h.lv.bass * 1.25)
                .clamp(0.0, 1.0)
                .powf(1.4)
                .max(h.beat * 0.9)
        };
        let glow = h.glow();
        let v = glow + (1.0 - glow) * punch;
        let c = scale(hsv(hue + 0.12 * punch, sat, 1.0), v);
        each_led(layout, out, |_, _, _| c);
    }
}

// ---- Volume Meter --------------------------------------------------------------------------

struct VolumeMeter {
    ear: Ear,
    hold: f32,
    hold_age: f32,
}

impl Effect for VolumeMeter {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        let fill = if h.deaf() {
            0.0
        } else {
            (h.lv.level * 1.15).clamp(0.0, 1.0)
        };
        // Peak marker: holds for a moment, then falls.
        if fill >= self.hold {
            self.hold = fill;
            self.hold_age = 0.0;
        } else {
            self.hold_age += h.dt;
            if self.hold_age > 0.6 {
                self.hold = (self.hold - h.dt * 0.6).max(fill);
            }
        }
        let (hold, deaf, glow) = (self.hold, h.deaf(), h.glow());
        each_led(layout, out, |_, _, u| {
            let base = meter_color(u);
            if deaf {
                return scale(base, 0.25 * smooth(1.0 - u).max(0.2));
            }
            let lit = ((fill - u) / 0.05 + 0.5).clamp(0.0, 1.0);
            let mut k = glow * 0.5 + (1.0 - glow * 0.5) * lit;
            if hold > 0.03 && (u - hold).abs() < 0.04 {
                k = k.max(0.9);
            }
            scale(base, k)
        });
    }
}

/// Green at the low end through yellow to red at the top.
fn meter_color(u: f32) -> Color {
    let k = smooth(((u - 0.55) / 0.4).clamp(0.0, 1.0));
    hsv(0.333 * (1.0 - k), 1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::super::analysis::Features;
    use super::super::Shared;
    use super::*;
    use crate::effects::DeviceLayout;
    use crate::model::DeviceId;
    use std::sync::Arc;

    const IDS: &[&str] = &[
        "reactive_beat_pulse",
        "reactive_spectrum_bars",
        "reactive_bass_hit",
        "reactive_volume_meter",
    ];

    fn layout() -> Layout {
        Layout {
            devices: vec![
                DeviceLayout::linear(DeviceId::new("mock", "a"), "mock", &[10, 12]),
                DeviceLayout::linear(DeviceId::new("mock", "b"), "mock", &[16]),
                DeviceLayout::linear(DeviceId::new("mock", "c"), "mock", &[1]),
            ],
        }
    }

    fn rig(id: &str) -> (Arc<Shared>, Box<dyn Effect>) {
        let s = Arc::new(Shared::new());
        let e = build(id, &[], Feed::fixed(s.clone())).unwrap();
        (s, e)
    }

    fn frame(e: &mut dyn Effect, ms: u64) -> Frame {
        let l = layout();
        let mut f = l.blank_frame();
        e.render(Duration::from_millis(ms), &l, &mut f);
        f
    }

    fn lum(c: Color) -> u32 {
        u32::from(c.r) + u32::from(c.g) + u32::from(c.b)
    }

    fn total(f: &Frame) -> u64 {
        f.iter()
            .flat_map(|(_, v)| v.iter())
            .map(|c| u64::from(lum(*c)))
            .sum()
    }

    fn feed_levels(s: &Shared, f: Features) {
        s.set_status(Status::Active);
        s.publish(&f);
    }

    #[test]
    fn descriptions_carry_the_privacy_note_and_category() {
        assert_eq!(DEFS.len(), 4);
        for d in DEFS {
            assert!(
                d.description.ends_with(super::super::PRIVACY_NOTE),
                "{}",
                d.id
            );
            assert_eq!(d.category, Some(SceneCategory::Reactive));
            assert!(d.id.starts_with("reactive_"));
            assert_eq!(d.labels.len(), d.colors.len());
        }
    }

    #[test]
    fn every_effect_fills_every_led_without_a_device() {
        for id in IDS {
            let (_, mut e) = rig(id);
            let f = frame(&mut *e, 0);
            assert_eq!(f.len(), 3);
            assert_eq!((f[0].1.len(), f[1].1.len(), f[2].1.len()), (22, 16, 1));
            assert!(total(&f) > 0, "{id}: static fallback is visible");
            assert!(e.animated());
        }
        assert!(build("nope", &[], Feed::fixed(Arc::new(Shared::new()))).is_none());
    }

    #[test]
    fn silent_audio_gives_a_dim_but_visible_idle_glow() {
        for id in IDS {
            let (s, mut e) = rig(id);
            feed_levels(&s, Features::default());
            let a = total(&frame(&mut *e, 0));
            let b = total(&frame(&mut *e, 1_000));
            assert!(a > 0 && b > 0, "{id}");
            // Idle is much dimmer than full output.
            assert!(a < 39 * 765 / 2, "{id} idle too bright");
        }
    }

    #[test]
    fn beat_pulse_flashes_on_a_beat_and_fades() {
        let (s, mut e) = rig("reactive_beat_pulse");
        feed_levels(&s, Features::default());
        let idle = frame(&mut *e, 0)[0].1[0];
        s.publish(&Features {
            beat: true,
            beat_strength: 1.0,
            ..Features::default()
        });
        let hit = frame(&mut *e, 33)[0].1[0];
        assert!(
            hit.r > 225 && hit.g == 0 && hit.b > 150,
            "near full flash: {hit:?}"
        );
        let later = frame(&mut *e, 700)[0].1[0];
        assert!(lum(later) < lum(hit) / 2 + lum(idle), "faded");
        assert!(lum(hit) > lum(idle) * 2);
        // The same beat does not flash twice.
        let again = frame(&mut *e, 733)[0].1[0];
        assert!(lum(again) <= lum(later));
    }

    #[test]
    fn beats_from_before_the_effect_started_are_ignored() {
        let s = Arc::new(Shared::new());
        feed_levels(&s, Features::default());
        for _ in 0..5 {
            s.publish(&Features {
                beat: true,
                beat_strength: 1.0,
                ..Features::default()
            });
        }
        let mut e = build("reactive_beat_pulse", &[], Feed::fixed(s)).unwrap();
        let f = frame(&mut *e, 0);
        assert_ne!(f[0].1[0], Color::new(255, 0, 170));
    }

    #[test]
    fn spectrum_follows_the_bands_across_each_device() {
        let (s, mut e) = rig("reactive_spectrum_bars");
        let mut bands = [0.0; BANDS];
        bands[0] = 1.0;
        bands[1] = 0.8;
        feed_levels(
            &s,
            Features {
                bands,
                ..Features::default()
            },
        );
        // Let the smoothing in the analyzer be: the effect reads the bands directly.
        let f = frame(&mut *e, 0);
        for (_, px) in &f {
            if px.len() > 4 {
                assert!(
                    lum(px[0]) > lum(px[px.len() - 1]) * 4,
                    "low end lit, top dark"
                );
            }
        }
        // Moving energy to the top flips it.
        let mut hi = [0.0; BANDS];
        hi[15] = 1.0;
        s.publish(&Features {
            bands: hi,
            ..Features::default()
        });
        let f = frame(&mut *e, 33);
        let px = &f[1].1;
        assert!(lum(px[15]) > lum(px[0]) * 4);
    }

    #[test]
    fn bass_hit_brightens_and_shifts_hue() {
        let (s, mut e) = rig("reactive_bass_hit");
        feed_levels(&s, Features::default());
        let quiet = frame(&mut *e, 0)[0].1[0];
        s.publish(&Features {
            bass: 0.9,
            ..Features::default()
        });
        let loud = frame(&mut *e, 33)[0].1[0];
        assert!(lum(loud) > lum(quiet) * 3);
        let (h0, _, _) = to_hsv(Color::new(0, 140, 255));
        let (h1, _, _) = to_hsv(loud);
        assert!((h1 - h0).abs() > 0.03, "hue pushed: {h0} -> {h1}");
    }

    #[test]
    fn volume_meter_fills_green_to_red() {
        let (s, mut e) = rig("reactive_volume_meter");
        feed_levels(
            &s,
            Features {
                level: 0.4,
                ..Features::default()
            },
        );
        let f = frame(&mut *e, 0);
        let px = &f[1].1; // 16 LEDs
        let lit = px.iter().filter(|c| lum(**c) > 200).count();
        assert!((5..=8).contains(&lit), "{lit} lit at 40%");
        assert!(px[0].g > px[0].r, "bottom is green");
        feed_levels(
            &s,
            Features {
                level: 1.0,
                ..Features::default()
            },
        );
        let f = frame(&mut *e, 33);
        let px = &f[1].1;
        assert!(
            px.iter().all(|c| lum(*c) > 200),
            "full scale lights everything"
        );
        assert!(px[15].r > 200 && px[15].g < 60, "top is red: {:?}", px[15]);
        // Back to quiet: the fill drops at once, only the peak marker lingers.
        feed_levels(&s, Features::default());
        let f = frame(&mut *e, 66);
        let lit_now = f[1].1.iter().filter(|c| lum(**c) > 200).count();
        assert!(lit_now <= 3, "{lit_now}");
        let mut f = frame(&mut *e, 66);
        for ms in (100..4_000).step_by(100) {
            f = frame(&mut *e, ms);
        }
        assert_eq!(f[1].1.iter().filter(|c| lum(**c) > 200).count(), 0);
    }

    #[test]
    fn no_device_shows_a_static_fallback() {
        for id in IDS {
            let (s, mut e) = rig(id);
            s.set_status(Status::NoDevice);
            let a = frame(&mut *e, 0);
            let b = frame(&mut *e, 2_345);
            assert_eq!(a, b, "{id} stays still without a device");
            assert!(total(&a) > 0);
        }
    }
}
