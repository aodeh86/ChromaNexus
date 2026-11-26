//! Built-in scenes shipped in the binary. Read-only; each is one effect on all devices.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::EffectParams;
use crate::model::{Color, EffectRef, Profile, SceneCategory};

/// Prefix that marks a built-in scene name where a profile name is expected
/// (for example `Settings.last_profile`).
pub const PREFIX: &str = "builtin:";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct BuiltinScene {
    pub name: String,
    pub description: String,
    pub category: SceneCategory,
    pub effect: EffectRef,
}

fn c(r: u8, g: u8, b: u8) -> Color {
    Color::new(r, g, b)
}

fn scene(
    category: SceneCategory,
    name: &str,
    description: &str,
    effect: &str,
    colors: &[Color],
    speed: u8,
    brightness: u8,
) -> BuiltinScene {
    let params = EffectParams {
        colors: colors.to_vec(),
        speed,
        brightness,
        ..EffectParams::default()
    };
    BuiltinScene {
        name: name.into(),
        description: description.into(),
        category,
        effect: EffectRef {
            id: effect.into(),
            params: serde_json::to_value(params).expect("effect params serialize"),
        },
    }
}

/// All built-in scenes, in display order (grouped by category).
pub fn scenes() -> Vec<BuiltinScene> {
    let mut scenes = vec![
        scene(
            SceneCategory::Fps,
            "Flashbang",
            "One white-out burst, then a slow fade. Loops every few seconds.",
            "flashbang",
            &[c(255, 255, 255), c(190, 210, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Fps,
            "Low HP",
            "A red heartbeat, thumping twice.",
            "heartbeat",
            &[c(255, 20, 30)],
            55,
            100,
        ),
        scene(
            SceneCategory::Fps,
            "Team Red vs Blue",
            "Red on one half, blue on the other.",
            "team_split",
            &[c(255, 30, 30), c(30, 80, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Fps,
            "Killstreak",
            "Gold shockwaves rolling out from the center.",
            "ripple",
            &[c(255, 200, 40), c(255, 60, 0)],
            65,
            100,
        ),
        scene(
            SceneCategory::Fps,
            "Night Ops",
            "A dim green radar sweep with fading blips.",
            "radar",
            &[c(0, 255, 90), c(200, 255, 210)],
            40,
            55,
        ),
        scene(
            SceneCategory::Fps,
            "Tactical",
            "Low, muted green. Keeps the room dark.",
            "static_gradient",
            &[c(25, 130, 65), c(10, 70, 45)],
            50,
            50,
        ),
        scene(
            SceneCategory::Fps,
            "Sniper Scope",
            "A single red dot sweeping slowly back and forth.",
            "scanner",
            &[c(255, 20, 20)],
            30,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Tachometer",
            "Green to amber to red, revving up to a redline flash.",
            "tachometer",
            &[c(0, 255, 80), c(255, 180, 0), c(255, 0, 0)],
            50,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Nitro",
            "Blue-white streaks with a fiery tail.",
            "meteor",
            &[c(150, 215, 255), c(0, 90, 255)],
            80,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Pit Lane",
            "Amber lights chasing along every strip.",
            "comet",
            &[c(255, 170, 0), c(255, 80, 0)],
            70,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Checkered Flag",
            "Black and white, split down the middle.",
            "team_split",
            &[c(255, 255, 255), c(25, 25, 25)],
            50,
            90,
        ),
        scene(
            SceneCategory::Racing,
            "Neon Underglow",
            "Slow teal and violet underglow.",
            "neon_pulse",
            &[c(0, 255, 200), c(160, 0, 255)],
            35,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Brake Lights",
            "Hard red pulses.",
            "breathing",
            &[c(255, 0, 0)],
            75,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Neon Tokyo",
            "Magenta and cyan neon, pulsing.",
            "neon_pulse",
            &[c(255, 0, 170), c(0, 229, 255)],
            45,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Synth Sunset",
            "Hot pink, amber and violet drifting slowly.",
            "aurora",
            &[c(255, 55, 140), c(255, 140, 30), c(150, 50, 255)],
            35,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Toxic",
            "Acid green neon pulse.",
            "neon_pulse",
            &[c(0, 255, 70), c(175, 255, 0)],
            55,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Cyber Lime",
            "A lime comet chasing a green tail.",
            "comet",
            &[c(200, 255, 0), c(0, 255, 120)],
            55,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Glitch",
            "Corrupted blocks of violet, pink and cyan.",
            "glitch",
            &[c(123, 92, 255), c(255, 0, 170), c(0, 229, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Hyperspace",
            "Blue-white star lines streaming past.",
            "rain",
            &[c(170, 200, 255)],
            90,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Matrix Rain",
            "Green code dripping down.",
            "rain",
            &[c(0, 255, 70)],
            55,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Synthwave",
            "Pink, violet and cyan plasma.",
            "plasma",
            &[c(255, 0, 170), c(123, 92, 255), c(0, 229, 255)],
            45,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Hologram",
            "Cool cyan waves with a violet shimmer.",
            "waves",
            &[c(120, 255, 255), c(80, 120, 255)],
            35,
            95,
        ),
        scene(
            SceneCategory::Ambient,
            "Lava Lamp",
            "Warm blobs rising and sinking slowly.",
            "lava_lamp",
            &[c(255, 70, 0), c(255, 0, 100)],
            35,
            100,
        ),
        scene(
            SceneCategory::Ambient,
            "Ocean Waves",
            "Slow sine bands of blue and teal.",
            "waves",
            &[c(0, 110, 255), c(0, 215, 235)],
            40,
            100,
        ),
        scene(
            SceneCategory::Ambient,
            "Candle",
            "A warm, flickering candle flame.",
            "candle",
            &[c(255, 147, 41)],
            50,
            70,
        ),
        scene(
            SceneCategory::Ambient,
            "Sunset Fade",
            "Orange fading into violet. No motion.",
            "static_gradient",
            &[c(255, 90, 30), c(150, 40, 200)],
            50,
            80,
        ),
        scene(
            SceneCategory::Ambient,
            "Arctic",
            "Icy white fading into cold blue.",
            "static_gradient",
            &[c(215, 240, 255), c(60, 140, 255)],
            50,
            85,
        ),
        scene(
            SceneCategory::Ambient,
            "Midnight",
            "Deep blue breathing.",
            "breathing",
            &[c(20, 40, 210)],
            25,
            70,
        ),
        scene(
            SceneCategory::Ambient,
            "Stealth",
            "Very dim, warm white. Easy on the eyes.",
            "static_gradient",
            &[c(255, 244, 229), c(255, 244, 229)],
            50,
            8,
        ),
        scene(
            SceneCategory::Nature,
            "Lightning Storm",
            "Distant lightning over a dark blue sky.",
            "lightning",
            &[c(200, 220, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Aurora",
            "Slow greens, teals and purples.",
            "aurora",
            &[],
            40,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Inferno",
            "Roaring flames.",
            "fire",
            &[],
            70,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Rain",
            "Soft blue drops running down.",
            "rain",
            &[c(90, 150, 255)],
            40,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Starfield",
            "Stars twinkling in a dark sky.",
            "twinkle",
            &[c(255, 255, 255), c(4, 6, 24)],
            45,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Forest",
            "Dappled greens shifting slowly.",
            "plasma",
            &[c(10, 120, 40), c(80, 200, 60), c(20, 90, 70)],
            25,
            80,
        ),
        scene(
            SceneCategory::Nature,
            "Ember",
            "Low, glowing embers.",
            "fire",
            &[c(255, 70, 10), c(255, 150, 30)],
            30,
            65,
        ),
        scene(
            SceneCategory::Nature,
            "Ocean",
            "Slow waves of blue and teal.",
            "aurora",
            &[c(0, 110, 255), c(0, 215, 235), c(0, 60, 190)],
            35,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Strobe",
            "Safe-rate white strobe, 3 flashes a second. Capped at 8 per second.",
            "strobe",
            &[c(255, 255, 255)],
            50,
            80,
        ),
        scene(
            SceneCategory::Party,
            "Fireworks",
            "Colored bursts blooming and fading.",
            "fireworks",
            &[c(255, 60, 60), c(255, 200, 40), c(60, 160, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Police Siren",
            "Red and blue alternating halves.",
            "police_siren",
            &[c(255, 0, 0), c(0, 60, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Rainbow Wave",
            "A rainbow flowing across every device.",
            "rainbow_wave",
            &[],
            50,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Disco",
            "Fast, bright pink, yellow and cyan plasma.",
            "plasma",
            &[c(255, 0, 170), c(255, 220, 0), c(0, 229, 255)],
            85,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Color Bounce",
            "A hot pink dot bouncing end to end.",
            "scanner",
            &[c(255, 0, 170)],
            70,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Spectrum",
            "Every light cycling through all colors together.",
            "color_cycle",
            &[],
            40,
            100,
        ),
    ];
    scenes.extend(crate::effects::audio::scenes());
    scenes
}

pub fn find(name: &str) -> Option<BuiltinScene> {
    let want = name.trim().to_lowercase();
    scenes().into_iter().find(|s| s.name.to_lowercase() == want)
}

/// The scene as a profile: no device states, just the effect (applies to all devices). The
/// name carries the `builtin:` prefix so it never collides with a saved scene.
pub fn to_profile(s: &BuiltinScene) -> Profile {
    let now = crate::storage::now_rfc3339();
    Profile {
        schema: crate::storage::profiles::SCHEMA,
        name: format!("{PREFIX}{}", s.name),
        created: now.clone(),
        modified: now,
        global_brightness: 100,
        devices: vec![],
        effect: Some(s.effect.clone()),
    }
}

/// Resolve a `builtin:Name` reference.
pub fn from_ref(name: &str) -> Option<BuiltinScene> {
    find(name.strip_prefix(PREFIX)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_enough_valid_unique_scenes() {
        let all = scenes();
        assert_eq!(
            all.iter()
                .filter(|s| s.category != SceneCategory::Reactive)
                .count(),
            44
        );
        let mut names: Vec<_> = all.iter().map(|s| s.name.to_lowercase()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all.len(), "names are unique");
        for s in &all {
            assert!(!s.description.is_empty());
            assert!(crate::storage::profiles::validate_name(&s.name).is_ok());
            assert!(super::super::is_known(&s.effect.id), "{}", s.name);
            let p: EffectParams = serde_json::from_value(s.effect.params.clone()).unwrap();
            assert_eq!(
                p.clone(),
                p.clone().sanitized(),
                "{} params in range",
                s.name
            );
            assert!(p.targets.is_none(), "{} applies to all devices", s.name);
            assert!(super::super::create(&s.effect.id, &p).is_some());
            let info = super::super::catalog()
                .into_iter()
                .find(|e| e.id == s.effect.id)
                .unwrap();
            assert!(p.colors.len() <= info.color_labels.len(), "{}", s.name);
        }
    }

    #[test]
    fn categories_are_used_and_serialize_lowercase() {
        let all = scenes();
        for cat in [
            SceneCategory::Fps,
            SceneCategory::Racing,
            SceneCategory::Cyber,
            SceneCategory::Ambient,
            SceneCategory::Nature,
            SceneCategory::Party,
        ] {
            assert!(
                all.iter().filter(|s| s.category == cat).count() >= 6,
                "{cat:?}"
            );
        }
        let j = serde_json::to_value(find("Flashbang").unwrap()).unwrap();
        assert_eq!(j["category"], "fps");
        assert_eq!(
            serde_json::to_value(SceneCategory::Reactive).unwrap(),
            "reactive"
        );
    }

    #[test]
    fn required_names_exist() {
        for n in [
            "Flashbang",
            "Low HP",
            "Team Red vs Blue",
            "Killstreak",
            "Night Ops",
            "Tactical",
            "Sniper Scope",
            "Tachometer",
            "Nitro",
            "Pit Lane",
            "Checkered Flag",
            "Neon Underglow",
            "Brake Lights",
            "Neon Tokyo",
            "Synth Sunset",
            "Toxic",
            "Cyber Lime",
            "Glitch",
            "Hyperspace",
            "Matrix Rain",
            "Synthwave",
            "Hologram",
            "Lava Lamp",
            "Ocean Waves",
            "Candle",
            "Sunset Fade",
            "Arctic",
            "Midnight",
            "Stealth",
            "Lightning Storm",
            "Aurora",
            "Inferno",
            "Rain",
            "Starfield",
            "Forest",
            "Ember",
            "Ocean",
            "Strobe",
            "Fireworks",
            "Police Siren",
            "Rainbow Wave",
            "Disco",
            "Color Bounce",
            "Spectrum",
        ] {
            assert!(find(n).is_some(), "{n}");
        }
        assert!(find("  neon tokyo ").is_some());
        assert!(find("nope").is_none());
    }

    #[test]
    fn profile_and_reference() {
        let s = find("Inferno").unwrap();
        let p = to_profile(&s);
        assert!(p.devices.is_empty());
        assert_eq!(p.effect, Some(s.effect));
        assert!(from_ref("builtin:Inferno").is_some());
        assert!(from_ref("Inferno").is_none());
    }
}
