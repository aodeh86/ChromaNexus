//! The built-in Reactive scenes.

use crate::effects::builtin::BuiltinScene;
use crate::effects::EffectParams;
use crate::model::{Color, EffectRef, SceneCategory};

fn scene(name: &str, text: &str, effect: &str, colors: &[(u8, u8, u8)]) -> BuiltinScene {
    tuned(name, text, effect, colors, EffectParams::default())
}

/// A scene whose speed or brightness differs from the defaults in `base`.
fn tuned(
    name: &str,
    text: &str,
    effect: &str,
    colors: &[(u8, u8, u8)],
    base: EffectParams,
) -> BuiltinScene {
    let params = EffectParams {
        colors: colors
            .iter()
            .map(|&(r, g, b)| Color::new(r, g, b))
            .collect(),
        ..base
    };
    BuiltinScene {
        name: name.into(),
        description: format!("{text} {}", super::PRIVACY_NOTE),
        category: SceneCategory::Reactive,
        effect: EffectRef {
            id: effect.into(),
            params: serde_json::to_value(params).expect("effect params serialize"),
        },
    }
}

/// The Reactive scenes (four general ones and nine tuned for games), appended to the built-in
/// list.
pub fn scenes() -> Vec<BuiltinScene> {
    vec![
        scene(
            "Beat Pulse",
            "Every light flashes magenta on the beat.",
            "reactive_beat_pulse",
            &[(255, 0, 170), (35, 0, 100)],
        ),
        scene(
            "Spectrum Bars",
            "Bass to treble across your lights, cyan to pink.",
            "reactive_spectrum_bars",
            &[(0, 229, 255), (255, 0, 170)],
        ),
        scene(
            "Bass Drop",
            "Deep bass swells the lights in electric red.",
            "reactive_bass_hit",
            &[(255, 20, 60)],
        ),
        scene(
            "VU Meter",
            "A level meter, green to yellow to red.",
            "reactive_volume_meter",
            &[],
        ),
        scene(
            "Gunfire",
            "Gunshots flash white over a dark blue glow.",
            "reactive_muzzle_flash",
            &[(255, 255, 255), (10, 20, 60)],
        ),
        tuned(
            "Tactical Fire",
            "Gunshots flash amber over a dim grey glow, kept low and subtle.",
            "reactive_muzzle_flash",
            &[(255, 170, 60), (25, 25, 28)],
            EffectParams {
                brightness: 60,
                ..EffectParams::default()
            },
        ),
        scene(
            "Storm Blast",
            "Explosions send an orange ring of light outward over deep purple.",
            "reactive_shockwave",
            &[(255, 120, 20), (60, 10, 90)],
        ),
        scene(
            "War Zone",
            "Explosions send a fire-orange ring of light outward over deep red.",
            "reactive_shockwave",
            &[(255, 90, 0), (60, 0, 0)],
        ),
        scene(
            "Engine Rev",
            "A rev counter that follows an engine's pitch from green to red and flashes at the limiter.",
            "reactive_rev_sync",
            &[(0, 255, 60), (255, 220, 0), (255, 0, 0)],
        ),
        scene(
            "Jump Scare",
            "A dim red breathing glow that flashes red when a loud sound breaks the quiet.",
            "reactive_dread",
            &[(255, 0, 0), (12, 0, 0)],
        ),
        scene(
            "Spellcast",
            "Violet and blue sparkles that get busier with high-pitched sound.",
            "reactive_shimmer",
            &[(150, 60, 255), (40, 120, 255)],
        ),
        scene(
            "Warp Drive",
            "White stars sparkle with the treble while deep bass swells an orange thrust glow.",
            "reactive_shimmer",
            &[(255, 255, 255), (200, 220, 255), (255, 150, 30)],
        ),
        tuned(
            "Rhythm Game",
            "Fast pink flashes on every beat over a cyan glow.",
            "reactive_beat_pulse",
            &[(255, 40, 160), (0, 230, 255)],
            EffectParams {
                speed: 75,
                ..EffectParams::default()
            },
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirteen_reactive_scenes_with_the_privacy_note() {
        let all = scenes();
        assert_eq!(all.len(), 13);
        for s in &all {
            assert_eq!(s.category, SceneCategory::Reactive);
            assert!(s.description.ends_with(super::super::PRIVACY_NOTE));
            assert!(s.effect.id.starts_with("reactive_"));
            assert!(crate::effects::is_known(&s.effect.id));
            let p: EffectParams = serde_json::from_value(s.effect.params.clone()).unwrap();
            assert_eq!(p.clone(), p.clone().sanitized());
        }
    }

    #[test]
    fn game_scenes_use_game_effects_and_unique_names() {
        let all = scenes();
        let games = &all[4..];
        assert_eq!(games.len(), 9);
        let want = [
            ("Gunfire", "reactive_muzzle_flash"),
            ("Tactical Fire", "reactive_muzzle_flash"),
            ("Storm Blast", "reactive_shockwave"),
            ("War Zone", "reactive_shockwave"),
            ("Engine Rev", "reactive_rev_sync"),
            ("Jump Scare", "reactive_dread"),
            ("Spellcast", "reactive_shimmer"),
            ("Warp Drive", "reactive_shimmer"),
            ("Rhythm Game", "reactive_beat_pulse"),
        ];
        for (s, (name, id)) in games.iter().zip(want) {
            assert_eq!((s.name.as_str(), s.effect.id.as_str()), (name, id));
            // One plain sentence before the privacy note.
            let text = s
                .description
                .strip_suffix(super::super::PRIVACY_NOTE)
                .unwrap();
            assert_eq!(text.trim().matches(". ").count(), 0, "{name}");
            assert!(text.trim().ends_with('.'), "{name}");
        }
        let tactical: EffectParams =
            serde_json::from_value(games[1].effect.params.clone()).unwrap();
        assert!(tactical.brightness < 100);
        let rhythm: EffectParams = serde_json::from_value(games[8].effect.params.clone()).unwrap();
        assert!(rhythm.speed > 50);
    }
}
