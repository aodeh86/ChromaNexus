//! Software lighting effects. A ticker (in the engine) runs only while an effect is active.
//!
//! An [`Effect`] is a pure function of effect time: given `t` and the [`Layout`] it fills a
//! pre-sized frame. Speed is applied by the [`runner::Runner`] (it hands the effect a
//! speed-scaled clock), brightness too, so effects stay small and deterministic.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::{
    Color, ColorMode, Device, DeviceId, EffectMeta, Mode, ModeParams, SceneCategory,
};

pub mod audio;
pub mod builtin;
pub mod color;
pub mod compat;
pub mod extra;
pub mod library;
pub mod runner;

/// One rendered frame: colors per device. Same order and sizes as the layout it came from.
pub type Frame = Vec<(DeviceId, Vec<Color>)>;

/// A run of LEDs inside a device (one zone).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub len: usize,
}

/// Spatial description of one device: LEDs are numbered across its zones in zone order.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceLayout {
    pub id: DeviceId,
    pub backend: String,
    pub leds: usize,
    pub zones: Vec<Span>,
    /// Position of each LED along the device, normalized to 0..=1. Uses real LED positions
    /// (left to right) when every LED has one, otherwise the LED index.
    pub u: Vec<f32>,
}

impl DeviceLayout {
    /// Build from a device. `None` when it has no LEDs.
    pub fn from_device(d: &Device) -> Option<Self> {
        let mut zones = Vec::with_capacity(d.zones.len());
        let mut start = 0;
        let mut xs: Vec<Option<f32>> = Vec::new();
        for z in &d.zones {
            zones.push(Span {
                start,
                len: z.leds.len(),
            });
            start += z.leds.len();
            xs.extend(z.leds.iter().map(|l| l.pos.map(|p| p.0)));
        }
        if start == 0 {
            return None;
        }
        let u = positions_to_u(&xs);
        Some(Self {
            id: d.id.clone(),
            backend: d.backend.clone(),
            leds: start,
            zones,
            u,
        })
    }

    /// Plain layout from zone lengths (index based positions). For tests and previews.
    pub fn linear(id: DeviceId, backend: &str, zone_lens: &[usize]) -> Self {
        let mut zones = Vec::new();
        let mut start = 0;
        for &len in zone_lens {
            zones.push(Span { start, len });
            start += len;
        }
        Self {
            id,
            backend: backend.to_string(),
            leds: start,
            zones,
            u: positions_to_u(&vec![None; start]),
        }
    }
}

fn positions_to_u(xs: &[Option<f32>]) -> Vec<f32> {
    let n = xs.len();
    let all: Option<Vec<f32>> = xs.iter().copied().collect();
    if let Some(v) = all {
        let min = v.iter().copied().fold(f32::INFINITY, f32::min);
        let max = v.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        if max - min > 1e-6 {
            return v.iter().map(|x| (x - min) / (max - min)).collect();
        }
    }
    (0..n)
        .map(|i| {
            if n > 1 {
                i as f32 / (n - 1) as f32
            } else {
                0.0
            }
        })
        .collect()
}

/// Devices an effect draws on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    pub devices: Vec<DeviceLayout>,
}

impl Layout {
    /// A black frame with one entry per device.
    pub fn blank_frame(&self) -> Frame {
        self.devices
            .iter()
            .map(|d| (d.id.clone(), vec![Color::BLACK; d.leds]))
            .collect()
    }
}

pub trait Effect: Send {
    /// Fill `out` (same shape as `layout.blank_frame()`) for effect time `t`.
    /// `t` is already scaled by the speed setting.
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame);

    /// `false` when every frame is identical (the ticker then stops after one frame).
    fn animated(&self) -> bool {
        true
    }

    /// Largest speed multiplier the runner may apply to this effect's clock. Effects that
    /// flash cap it so the flash rate stays photosensitivity-safe at every speed setting.
    fn max_speed_mul(&self) -> f32 {
        f32::MAX
    }

    /// Convenience: render into a fresh frame.
    fn frame(&mut self, t: Duration, layout: &Layout) -> Option<Frame> {
        let mut f = layout.blank_frame();
        self.render(t, layout, &mut f);
        Some(f)
    }
}

// ---- parameters ----------------------------------------------------------------------------

fn d_speed() -> u8 {
    50
}
fn d_brightness() -> u8 {
    100
}
fn d_fps() -> u8 {
    30
}

/// What the user can tune. Stored as JSON in `EffectRef.params`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct EffectParams {
    /// Effect colors in slot order; missing slots use the effect defaults.
    #[serde(default)]
    pub colors: Vec<Color>,
    /// 0..=100, 50 is the natural speed.
    #[serde(default = "d_speed")]
    pub speed: u8,
    /// 0..=100.
    #[serde(default = "d_brightness")]
    pub brightness: u8,
    /// Devices to light; `None` means every device.
    #[serde(default)]
    pub targets: Option<Vec<DeviceId>>,
    /// Frame rate cap: 15 or 30.
    #[serde(default = "d_fps")]
    pub fps: u8,
    /// Prefer a matching hardware mode on devices that have one (zero CPU).
    #[serde(default)]
    pub hardware: bool,
}

impl Default for EffectParams {
    fn default() -> Self {
        Self {
            colors: vec![],
            speed: d_speed(),
            brightness: d_brightness(),
            targets: None,
            fps: d_fps(),
            hardware: false,
        }
    }
}

impl EffectParams {
    /// Clamp everything into its valid range.
    pub fn sanitized(mut self) -> Self {
        self.speed = self.speed.min(100);
        self.brightness = self.brightness.min(100);
        self.fps = if self.fps <= 15 { 15 } else { 30 };
        self.colors.truncate(8);
        self
    }

    pub fn interval(&self) -> Duration {
        Duration::from_micros(if self.fps <= 15 { 66_667 } else { 33_333 })
    }

    pub fn targets_device(&self, id: &DeviceId) -> bool {
        self.targets.as_ref().is_none_or(|t| t.contains(id))
    }
}

/// Speed setting to a clock multiplier: 0 -> x0.25, 50 -> x1, 100 -> x4.
pub fn speed_mul(speed: u8) -> f32 {
    2f32.powf((f32::from(speed.min(100)) - 50.0) / 25.0)
}

// ---- catalog -------------------------------------------------------------------------------

/// Everything the UI needs to present one effect.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct EffectInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// One label per color slot ("Color", "Head", ...). Empty: the effect has no colors.
    pub color_labels: Vec<String>,
    pub default_colors: Vec<Color>,
    /// `false` for effects that do not move (speed has no meaning).
    pub animated: bool,
    /// Hardware mode names that can stand in for this effect, best first.
    pub hardware_modes: Vec<String>,
}

struct Def {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    labels: &'static [&'static str],
    colors: &'static [(u8, u8, u8)],
    animated: bool,
    hw: &'static [&'static str],
    category: Option<SceneCategory>,
}

const DEFS: &[Def] = &[
    Def {
        id: "neon",
        name: "Neon",
        description: "A steady saturated glow with a slow, subtle shimmer.",
        labels: &["Glow"],
        colors: &[(255, 0, 170)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Cyber),
    },
    Def {
        id: "neon_pulse",
        name: "Neon Pulse",
        description: "Breathes between two neon colors.",
        labels: &["Color A", "Color B"],
        colors: &[(255, 0, 170), (0, 229, 255)],
        animated: true,
        hw: &["Breathing", "Breathe", "Pulse"],
        category: Some(SceneCategory::Cyber),
    },
    Def {
        id: "breathing",
        name: "Breathing",
        description: "One color fading softly in and out.",
        labels: &["Color"],
        colors: &[(123, 92, 255)],
        animated: true,
        hw: &["Breathing", "Breathe", "Pulse"],
        category: Some(SceneCategory::Ambient),
    },
    Def {
        id: "color_cycle",
        name: "Color Cycle",
        description: "Every light rotates through the whole spectrum together.",
        labels: &[],
        colors: &[],
        animated: true,
        hw: &["Spectrum Cycle", "Color Cycle", "Colour Cycle", "Spectrum"],
        category: Some(SceneCategory::Party),
    },
    Def {
        id: "rainbow_wave",
        name: "Rainbow Wave",
        description: "A rainbow flowing across each device, continuous across its zones.",
        labels: &[],
        colors: &[],
        animated: true,
        hw: &["Rainbow Wave", "Rainbow", "Spectrum Wave"],
        category: Some(SceneCategory::Party),
    },
    Def {
        id: "comet",
        name: "Comet",
        description: "A bright head with a fading tail chasing along every strip and fan.",
        labels: &["Head", "Tail"],
        colors: &[(0, 229, 255), (123, 92, 255)],
        animated: true,
        hw: &["Comet", "Chase", "Scan"],
        category: Some(SceneCategory::Cyber),
    },
    Def {
        id: "fire",
        name: "Fire",
        description: "Warm flickering embers.",
        labels: &["Ember", "Flame tip"],
        colors: &[(255, 50, 0), (255, 190, 40)],
        animated: true,
        hw: &["Fire", "Flame"],
        category: Some(SceneCategory::Nature),
    },
    Def {
        id: "aurora",
        name: "Aurora",
        description: "Slowly drifting greens, teals and purples.",
        labels: &["Color 1", "Color 2", "Color 3"],
        colors: &[(0, 255, 140), (0, 200, 210), (140, 60, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Nature),
    },
    Def {
        id: "static_gradient",
        name: "Static Gradient",
        description: "Two colors blended across the LEDs. No motion, no CPU.",
        labels: &["Start", "End"],
        colors: &[(255, 0, 170), (0, 200, 255)],
        animated: false,
        hw: &[],
        category: Some(SceneCategory::Ambient),
    },
    Def {
        id: "heartbeat",
        name: "Heartbeat",
        description: "A double thump, like a pulse. Great for low health.",
        labels: &["Pulse"],
        colors: &[(255, 20, 30)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Fps),
    },
    Def {
        id: "strobe",
        name: "Strobe",
        description: "Hard on/off flashes. Starts at a safe 3 per second and never exceeds 8.",
        labels: &["Flash"],
        colors: &[(255, 255, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Party),
    },
    Def {
        id: "scanner",
        name: "Scanner",
        description: "A bright eye bouncing end to end with a fading tail.",
        labels: &["Eye"],
        colors: &[(255, 0, 0)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Cyber),
    },
    Def {
        id: "police_siren",
        name: "Police Siren",
        description: "Red and blue flashing on alternating halves.",
        labels: &["Side A", "Side B"],
        colors: &[(255, 0, 0), (0, 60, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Party),
    },
    Def {
        id: "lightning",
        name: "Lightning",
        description: "Random flashes with a fast decay over a dim stormy sky.",
        labels: &["Bolt"],
        colors: &[(200, 220, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Nature),
    },
    Def {
        id: "rain",
        name: "Rain",
        description: "Drops with fading tails running along each strip.",
        labels: &["Drop"],
        colors: &[(0, 255, 70)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Nature),
    },
    Def {
        id: "plasma",
        name: "Plasma",
        description: "Overlapping sine fields blended through a palette.",
        labels: &["Color 1", "Color 2", "Color 3"],
        colors: &[(255, 0, 170), (123, 92, 255), (0, 229, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Cyber),
    },
    Def {
        id: "lava_lamp",
        name: "Lava Lamp",
        description: "Slow blobs of warm color drifting through the dark.",
        labels: &["Blob", "Glow"],
        colors: &[(255, 70, 0), (255, 0, 100)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Ambient),
    },
    Def {
        id: "waves",
        name: "Waves",
        description: "Overlapping sine bands sliding between two colors.",
        labels: &["Crest", "Trough"],
        colors: &[(0, 215, 235), (0, 110, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Ambient),
    },
    Def {
        id: "twinkle",
        name: "Twinkle",
        description: "Stars blinking on and off across a dark sky.",
        labels: &["Star", "Sky"],
        colors: &[(255, 255, 255), (4, 6, 24)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Nature),
    },
    Def {
        id: "meteor",
        name: "Meteor",
        description: "A streak across the whole device with a flickering tail, then a pause.",
        labels: &["Head", "Tail"],
        colors: &[(255, 200, 120), (255, 60, 0)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Nature),
    },
    Def {
        id: "ripple",
        name: "Ripple",
        description: "Rings expanding out from the middle of each device.",
        labels: &["Inner", "Outer"],
        colors: &[(0, 229, 255), (123, 92, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Ambient),
    },
    Def {
        id: "tachometer",
        name: "Tachometer",
        description: "A bar filling up to a flashing redline, then dropping back.",
        labels: &["Low", "Mid", "Redline"],
        colors: &[(0, 255, 80), (255, 180, 0), (255, 0, 0)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Racing),
    },
    Def {
        id: "radar",
        name: "Radar Sweep",
        description: "A rotating sweep that lights up blips as it passes.",
        labels: &["Sweep", "Blip"],
        colors: &[(0, 255, 90), (200, 255, 210)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Fps),
    },
    Def {
        id: "glitch",
        name: "Glitch",
        description: "Blocks of color jittering and corrupting at random.",
        labels: &["Base", "Glitch", "Accent"],
        colors: &[(123, 92, 255), (255, 0, 170), (0, 229, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Cyber),
    },
    Def {
        id: "candle",
        name: "Candle",
        description: "A warm, uneven flame flicker.",
        labels: &["Flame"],
        colors: &[(255, 147, 41)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Ambient),
    },
    Def {
        id: "fireworks",
        name: "Fireworks",
        description: "Bursts that bloom outward and fade, at random spots.",
        labels: &["Burst 1", "Burst 2", "Burst 3"],
        colors: &[(255, 60, 60), (255, 200, 40), (60, 160, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Party),
    },
    Def {
        id: "team_split",
        name: "Team Split",
        description: "Two team colors, split by device or by LED half.",
        labels: &["Team A", "Team B"],
        colors: &[(255, 30, 30), (30, 80, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Fps),
    },
    Def {
        id: "flashbang",
        name: "Flashbang",
        description: "A white-out burst, a short hold, then a slow fade. Loops.",
        labels: &["Flash", "Tint"],
        colors: &[(255, 255, 255), (190, 210, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Fps),
    },
];

/// Definitions of the reactive (audio) effects.
const REACTIVE_DEFS: &[Def] = audio::reactive::DEFS;

fn all_defs() -> impl Iterator<Item = &'static Def> {
    DEFS.iter().chain(REACTIVE_DEFS.iter())
}

fn def(id: &str) -> Option<&'static Def> {
    all_defs().find(|d| d.id == id)
}

fn info_of(d: &Def) -> EffectInfo {
    EffectInfo {
        id: d.id.into(),
        name: d.name.into(),
        description: d.description.into(),
        color_labels: d.labels.iter().map(|s| (*s).into()).collect(),
        default_colors: d
            .colors
            .iter()
            .map(|&(r, g, b)| Color::new(r, g, b))
            .collect(),
        animated: d.animated,
        hardware_modes: d.hw.iter().map(|s| (*s).into()).collect(),
    }
}

/// Full catalog for the UI.
pub fn catalog() -> Vec<EffectInfo> {
    all_defs().map(info_of).collect()
}

/// Short list kept for the `list_effects` command.
pub fn list() -> Vec<EffectMeta> {
    all_defs()
        .map(|d| EffectMeta {
            id: d.id.into(),
            name: d.name.into(),
            description: d.description.into(),
            category: d.category,
        })
        .collect()
}

pub fn is_known(id: &str) -> bool {
    def(id).is_some()
}

/// Colors for every slot of `id`: the user's choice, then the effect's defaults.
pub fn resolve_colors(id: &str, params: &EffectParams) -> Vec<Color> {
    let Some(d) = def(id) else { return vec![] };
    d.colors
        .iter()
        .enumerate()
        .map(|(i, &(r, g, b))| params.colors.get(i).copied().unwrap_or(Color::new(r, g, b)))
        .collect()
}

/// The one static color that stands for the scene on devices that cannot animate: the first
/// color the user set, else a fixed representative of the effect.
pub fn primary_color(id: &str, params: &EffectParams) -> Color {
    if let Some(c) = params.colors.first() {
        return *c;
    }
    match id {
        "fire" => Color::new(0xFF, 0x5A, 0x14),
        "aurora" => Color::new(0x2B, 0xFF, 0xB1),
        "rainbow_wave" | "color_cycle" => Color::new(255, 255, 255),
        _ => def(id)
            .and_then(|d| d.colors.first())
            .map_or(Color::new(255, 255, 255), |&(r, g, b)| Color::new(r, g, b)),
    }
}

/// Build an effect instance.
pub fn create(id: &str, params: &EffectParams) -> Option<Box<dyn Effect>> {
    def(id)?;
    library::create(id, resolve_colors(id, params))
}

/// A hardware mode of `dev` that can stand in for effect `id`, with parameters for it.
pub fn hardware_mode(id: &str, dev: &Device, params: &EffectParams) -> Option<(u32, ModeParams)> {
    let d = def(id)?;
    let mode: &Mode =
        d.hw.iter()
            .find_map(|want| dev.modes.iter().find(|m| m.name.eq_ignore_ascii_case(want)))?;
    let pct = |r: &crate::model::Range3, p: u8| {
        r.min + ((r.max.saturating_sub(r.min)) * u32::from(p.min(100)) + 50) / 100
    };
    let colors = match mode.color_mode {
        ColorMode::ModeSpecific => resolve_colors(id, params)
            .into_iter()
            .take(mode.colors_min_max.1 as usize)
            .collect(),
        _ => vec![],
    };
    Some((
        mode.index,
        ModeParams {
            speed: mode.speed.as_ref().map(|r| pct(r, params.speed)),
            brightness: mode.brightness.as_ref().map(|r| pct(r, params.brightness)),
            direction: None,
            colors,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::demo_devices;

    #[test]
    fn catalog_is_complete_and_unique() {
        let c = catalog();
        assert!(c.len() >= 28);
        let mut ids: Vec<_> = c.iter().map(|e| e.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), c.len());
        for e in &c {
            assert_eq!(e.color_labels.len(), e.default_colors.len(), "{}", e.id);
            assert!(create(&e.id, &EffectParams::default()).is_some());
        }
        assert!(create("nope", &EffectParams::default()).is_none());
        assert_eq!(list().len(), c.len());
    }

    #[test]
    fn params_defaults_and_sanitize() {
        let p: EffectParams = serde_json::from_str("{}").unwrap();
        assert_eq!(p, EffectParams::default());
        let q = EffectParams {
            speed: 250,
            brightness: 250,
            fps: 60,
            ..EffectParams::default()
        }
        .sanitized();
        assert_eq!((q.speed, q.brightness, q.fps), (100, 100, 30));
        let q = EffectParams {
            fps: 5,
            ..EffectParams::default()
        }
        .sanitized();
        assert_eq!(q.fps, 15);
        assert!(q.interval() > Duration::from_millis(60));
    }

    #[test]
    fn speed_curve() {
        assert!((speed_mul(50) - 1.0).abs() < 1e-6);
        assert!((speed_mul(75) - 2.0).abs() < 1e-5);
        assert!(speed_mul(0) < speed_mul(100));
    }

    #[test]
    fn resolve_fills_missing_slots() {
        let p = EffectParams {
            colors: vec![Color::new(1, 2, 3)],
            ..EffectParams::default()
        };
        let c = resolve_colors("neon_pulse", &p);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0], Color::new(1, 2, 3));
        assert_eq!(c[1], Color::new(0, 229, 255));
    }

    #[test]
    fn layout_uses_positions_or_index() {
        let devs = demo_devices();
        let l = DeviceLayout::from_device(&devs[0]).unwrap();
        assert_eq!(l.leds, l.u.len());
        assert_eq!(l.zones.iter().map(|z| z.len).sum::<usize>(), l.leds);
        assert!((l.u[0]).abs() < 1e-6 && (l.u[l.leds - 1] - 1.0).abs() < 1e-6);
        let mut d = devs[0].clone();
        let n = d.zones[0].leds.len();
        for (i, led) in d.zones[0].leds.iter_mut().enumerate() {
            led.pos = Some((10.0 + i as f32, 0.0, 0.0));
        }
        // Some LEDs still lack positions: falls back to the index.
        let l2 = DeviceLayout::from_device(&d).unwrap();
        assert!(n > 1);
        assert!((l2.u[1] - l.u[1]).abs() < 1e-6);
        // All positioned: spans 0..1 by x.
        let mut e = devs[2].clone();
        let m = e.zones[0].leds.len();
        for (i, led) in e.zones[0].leds.iter_mut().enumerate() {
            led.pos = Some(((m - i) as f32, 0.0, 0.0));
        }
        let l3 = DeviceLayout::from_device(&e).unwrap();
        assert!((l3.u[0] - 1.0).abs() < 1e-6 && l3.u[m - 1].abs() < 1e-6);
    }

    #[test]
    fn hardware_mode_matching() {
        let mut dev = demo_devices()[1].clone();
        let mk = |index: u32, name: &str| Mode {
            index,
            name: name.into(),
            flags: 0,
            speed: Some(crate::model::Range3 {
                min: 10,
                max: 110,
                value: 10,
            }),
            brightness: None,
            direction: None,
            color_mode: ColorMode::ModeSpecific,
            colors: vec![],
            colors_min_max: (1, 1),
        };
        dev.modes = vec![mk(0, "Direct"), mk(3, "Breathing"), mk(5, "Rainbow Wave")];
        let p = EffectParams {
            speed: 50,
            ..EffectParams::default()
        };
        let (idx, mp) = hardware_mode("neon_pulse", &dev, &p).unwrap();
        assert_eq!(idx, 3);
        assert_eq!(mp.speed, Some(60));
        assert_eq!(mp.colors.len(), 1);
        assert_eq!(hardware_mode("rainbow_wave", &dev, &p).unwrap().0, 5);
        assert!(hardware_mode("aurora", &dev, &p).is_none());
        assert!(hardware_mode("fire", &dev, &p).is_none());
    }

    /// Writes the effect types into `src/lib/effects.gen.ts`.
    #[test]
    fn export_effect_bindings() {
        let cfg = ts_rs::Config::default();
        let decls: Vec<String> = vec![
            EffectParams::decl(&cfg),
            EffectInfo::decl(&cfg),
            builtin::BuiltinScene::decl(&cfg),
        ];
        let mut out = String::from(
            "// Chroma Nexus - TypeScript bindings for effects.\n// Author: Adel Odeh (AO). Regenerate with `cargo test export_effect_bindings`; do not edit by hand.\n\nimport type { Color, DeviceId, EffectRef, SceneCategory } from \"./types.gen\";\n\n",
        );
        for d in decls {
            out.push_str("export ");
            out.push_str(d.trim_start_matches("export "));
            out.push_str("\n\n");
        }
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/effects.gen.ts");
        std::fs::write(path, out).expect("write effects.gen.ts");
    }
}
