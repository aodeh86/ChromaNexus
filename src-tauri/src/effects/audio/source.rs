//! Which sound output the Reactive scenes listen to.
//!
//! The choice lives in a process wide store that the commands update and the capture thread
//! reads. [`resolve`] is the pure rule that turns a choice into an endpoint id.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::RwLock;

use serde::Serialize;
use ts_rs::TS;

/// Use Sonar's gaming output when it is there, else the Windows default.
pub const AUTO: &str = "auto";
/// Always the Windows default output.
pub const DEFAULT: &str = "default";
/// Name fragment of the SteelSeries Sonar gaming endpoint (compared case-insensitively).
const SONAR_GAMING: &str = "sonar - gaming";

/// An active render endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
}

/// Pick the endpoint id to capture. `endpoints` are the active outputs; `default_id` is the
/// Windows default. An unknown id falls back to the auto rule.
pub fn resolve(
    endpoints: &[Endpoint],
    default_id: Option<&str>,
    selection: &str,
) -> Option<String> {
    let default = || default_id.map(str::to_string);
    let auto = || {
        endpoints
            .iter()
            .find(|e| e.name.to_lowercase().contains(SONAR_GAMING))
            .map(|e| e.id.clone())
            .or_else(default)
    };
    match selection {
        DEFAULT => default(),
        AUTO | "" => auto(),
        id => {
            if endpoints.iter().any(|e| e.id == id) {
                Some(id.to_string())
            } else {
                auto()
            }
        }
    }
}

struct Store {
    selection: RwLock<String>,
    changes: AtomicU32,
}

impl Store {
    const fn new() -> Self {
        Self {
            selection: RwLock::new(String::new()),
            changes: AtomicU32::new(0),
        }
    }

    fn get(&self) -> String {
        let s = self.selection.read().unwrap_or_else(|e| e.into_inner());
        if s.is_empty() {
            AUTO.to_string()
        } else {
            s.clone()
        }
    }

    fn set(&self, value: &str) {
        let mut s = self.selection.write().unwrap_or_else(|e| e.into_inner());
        if *s != value {
            *s = value.to_string();
            self.changes.fetch_add(1, Ordering::SeqCst);
        }
    }
}

static STORE: Store = Store::new();

/// The current choice (`"auto"` until one is set).
pub fn selection() -> String {
    STORE.get()
}

/// Change the choice; a running capture reopens on the new output within a moment.
pub fn set_selection(value: &str) {
    STORE.set(value);
}

/// Counts selection changes, so the capture loop can notice one with a single atomic read.
pub fn change_count() -> u32 {
    STORE.changes.load(Ordering::SeqCst)
}

/// One output for the picker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
pub struct AudioOutput {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// What `list_audio_outputs` returns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
pub struct AudioOutputs {
    pub outputs: Vec<AudioOutput>,
    /// The id the current choice resolves to right now.
    pub resolved_id: Option<String>,
}

/// Live meter reading.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
pub struct AudioLevel {
    /// Overall level, 0 to 1.
    pub level: f32,
    /// `off`, `starting`, `active` or `no_device`.
    pub status: String,
}

/// Enumerate the active outputs and the Windows default id.
#[cfg(windows)]
pub fn list_outputs() -> Result<(Vec<Endpoint>, Option<String>), String> {
    super::capture::wasapi::list_endpoints()
}

#[cfg(not(windows))]
pub fn list_outputs() -> Result<(Vec<Endpoint>, Option<String>), String> {
    Ok((Vec::new(), None))
}

/// Build the picker data for the current choice.
pub fn outputs_for(selection: &str) -> Result<AudioOutputs, String> {
    let (eps, default_id) = list_outputs()?;
    let resolved_id = resolve(&eps, default_id.as_deref(), selection);
    let outputs = eps
        .into_iter()
        .map(|e| AudioOutput {
            is_default: default_id.as_deref() == Some(e.id.as_str()),
            id: e.id,
            name: e.name,
        })
        .collect();
    Ok(AudioOutputs {
        outputs,
        resolved_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(id: &str, name: &str) -> Endpoint {
        Endpoint {
            id: id.into(),
            name: name.into(),
        }
    }

    fn list() -> Vec<Endpoint> {
        vec![
            ep("spk", "Speakers (Realtek)"),
            ep(
                "sonar",
                "SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)",
            ),
            ep("chat", "SteelSeries Sonar - Chat"),
        ]
    }

    #[test]
    fn auto_prefers_sonar_gaming() {
        assert_eq!(
            resolve(&list(), Some("spk"), "auto").as_deref(),
            Some("sonar")
        );
        assert_eq!(resolve(&list(), Some("spk"), "").as_deref(), Some("sonar"));
    }

    #[test]
    fn auto_match_is_case_insensitive() {
        let l = vec![ep("a", "x"), ep("b", "SONAR - GAMING")];
        assert_eq!(resolve(&l, Some("a"), "auto").as_deref(), Some("b"));
    }

    #[test]
    fn auto_without_sonar_uses_default() {
        let l = vec![ep("spk", "Speakers"), ep("hp", "Headphones")];
        assert_eq!(resolve(&l, Some("hp"), "auto").as_deref(), Some("hp"));
        assert_eq!(resolve(&l, None, "auto"), None);
    }

    #[test]
    fn default_ignores_sonar() {
        assert_eq!(
            resolve(&list(), Some("spk"), "default").as_deref(),
            Some("spk")
        );
        assert_eq!(resolve(&list(), None, "default"), None);
    }

    #[test]
    fn explicit_id_wins_when_active() {
        assert_eq!(
            resolve(&list(), Some("spk"), "chat").as_deref(),
            Some("chat")
        );
    }

    #[test]
    fn missing_id_falls_back_to_auto() {
        assert_eq!(
            resolve(&list(), Some("spk"), "gone").as_deref(),
            Some("sonar")
        );
        let l = vec![ep("spk", "Speakers")];
        assert_eq!(resolve(&l, Some("spk"), "gone").as_deref(), Some("spk"));
    }

    #[test]
    fn store_counts_changes() {
        let s = Store::new();
        assert_eq!(s.get(), "auto");
        s.set("auto");
        assert_eq!(s.changes.load(Ordering::SeqCst), 1);
        s.set("auto");
        assert_eq!(s.changes.load(Ordering::SeqCst), 1);
        s.set("default");
        assert_eq!(s.changes.load(Ordering::SeqCst), 2);
        assert_eq!(s.get(), "default");
        s.set("");
        assert_eq!(s.get(), "auto");
    }

    /// Writes the audio source types into `src/lib/audio.gen.ts`.
    #[test]
    fn export_audio_bindings() {
        let cfg = ts_rs::Config::default();
        let decls = [
            AudioOutput::decl(&cfg),
            AudioOutputs::decl(&cfg),
            AudioLevel::decl(&cfg),
        ];
        let mut out = String::from(
            "// Chroma Nexus - TypeScript bindings for the audio source picker.
// Author: Adel Odeh (AO). Regenerate with `cargo test export_audio_bindings`; do not edit by hand.

",
        );
        for d in decls {
            out.push_str("export ");
            out.push_str(d.trim_start_matches("export "));
            out.push_str(
                "

",
            );
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/audio.gen.ts");
        std::fs::write(path, out).expect("write audio.gen.ts");
    }
}
