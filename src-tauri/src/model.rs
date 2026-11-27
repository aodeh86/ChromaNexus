//! Shared data model. Exported to TypeScript via ts-rs (see `export_bindings` test).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

/// `"{backend}:{stable_key}"`
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
pub struct DeviceId(pub String);

impl DeviceId {
    pub fn new(backend: &str, key: &str) -> Self {
        Self(format!("{backend}:{key}"))
    }
    pub fn backend(&self) -> &str {
        self.0.split(':').next().unwrap_or("")
    }
}

impl std::fmt::Display for DeviceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const BLACK: Color = Color { r: 0, g: 0, b: 0 };
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub enum DeviceType {
    Motherboard,
    Dram,
    Gpu,
    Cooler,
    LedStrip,
    Keyboard,
    Mouse,
    Mousemat,
    Headset,
    HeadsetStand,
    Gamepad,
    Light,
    Speaker,
    Virtual,
    Storage,
    Case,
    Microphone,
    Accessory,
    Keypad,
    Laptop,
    Monitor,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
pub struct HardwareKey {
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub serial: Option<String>,
    pub hid_path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
pub struct DeviceCaps {
    pub per_led: bool,
    pub per_zone: bool,
    pub hw_brightness: bool,
    pub modes: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum ZoneKind {
    Single,
    Linear,
    Matrix { w: u32, h: u32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Led {
    pub index: u32,
    pub name: String,
    pub pos: Option<(f32, f32, f32)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Zone {
    pub id: u32,
    pub name: String,
    pub kind: ZoneKind,
    pub leds: Vec<Led>,
    pub resizable: Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Range3 {
    pub min: u32,
    pub max: u32,
    pub value: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum ColorMode {
    None,
    PerLed,
    ModeSpecific,
    Random,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Mode {
    pub index: u32,
    pub name: String,
    pub flags: u32,
    pub speed: Option<Range3>,
    pub brightness: Option<Range3>,
    pub direction: Option<u8>,
    pub color_mode: ColorMode,
    pub colors: Vec<Color>,
    pub colors_min_max: (u32, u32),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Device {
    pub id: DeviceId,
    pub backend: String,
    pub name: String,
    pub vendor: String,
    pub kind: DeviceType,
    pub description: String,
    pub location: String,
    pub hw: HardwareKey,
    pub zones: Vec<Zone>,
    pub led_count: u32,
    pub modes: Vec<Mode>,
    pub active_mode: Option<u32>,
    pub caps: DeviceCaps,
    pub available: bool,
    pub also_seen_in: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub enum ColorSpec {
    Solid(Color),
    PerLed(Vec<Color>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub enum Target {
    All,
    Device(DeviceId),
    Zone(DeviceId, u32),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct ModeParams {
    pub speed: Option<u32>,
    pub brightness: Option<u32>,
    pub direction: Option<u8>,
    pub colors: Vec<Color>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct ZoneState {
    pub zone: u32,
    pub color: ColorSpec,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct DeviceState {
    pub mode: Option<u32>,
    pub mode_params: Option<ModeParams>,
    pub brightness: u8,
    pub zones: Vec<ZoneState>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct MatchKey {
    pub device_id: DeviceId,
    pub name: String,
    pub vendor: String,
    pub hw: HardwareKey,
    pub location: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct ProfileDevice {
    pub match_key: MatchKey,
    pub state: DeviceState,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct EffectRef {
    pub id: String,
    pub params: serde_json::Value,
}

fn profile_schema() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Profile {
    #[serde(default = "profile_schema")]
    pub schema: u32,
    pub name: String,
    /// RFC 3339 timestamp.
    pub created: String,
    /// RFC 3339 timestamp.
    pub modified: String,
    pub global_brightness: u8,
    pub devices: Vec<ProfileDevice>,
    pub effect: Option<EffectRef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct ProfileMeta {
    pub name: String,
    pub modified: String,
    pub device_count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct ApplyReport {
    pub applied: u32,
    pub missing: Vec<MatchKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct OpenRgbSettings {
    pub host: String,
    pub port: u16,
    pub auto_launch: bool,
    pub exe_path: Option<String>,
}

impl Default for OpenRgbSettings {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 6742,
            auto_launch: true,
            exe_path: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct Settings {
    pub start_minimized: bool,
    pub autostart: bool,
    pub apply_last_on_boot: bool,
    pub last_profile: Option<String>,
    pub openrgb: OpenRgbSettings,
    pub prefer_backend: Vec<String>,
    pub destroy_webview_when_hidden: bool,
    pub skin_color: Color,
    /// Check GitHub for a newer version after startup (at most once a day).
    pub auto_update: bool,
    /// Unix seconds of the last update check; 0 when never checked.
    pub last_update_check: u32,
    /// Sound output the Reactive scenes listen to: `auto`, `default` or an endpoint id.
    pub audio_source: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            start_minimized: false,
            autostart: false,
            apply_last_on_boot: true,
            last_profile: None,
            openrgb: OpenRgbSettings::default(),
            prefer_backend: vec!["openrgb".into(), "dynlight".into()],
            destroy_webview_when_hidden: true,
            skin_color: Color::new(255, 32, 32),
            auto_update: true,
            last_update_check: 0,
            audio_source: "auto".into(),
        }
    }
}

/// Scene / effect grouping shown by the Lighting view. Serialized as lowercase strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum SceneCategory {
    Fps,
    Racing,
    Cyber,
    Ambient,
    Nature,
    Focus,
    Night,
    Party,
    Reactive,
}

/// Effect description returned by `list_effects`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct EffectMeta {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: Option<SceneCategory>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub enum Hint {
    InstallOpenRgb,
    StartOpenRgbServer,
    EnableDynamicLighting,
    MakeAmbientController,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub enum BackendStatus {
    Disabled,
    Connecting,
    Connected { detail: String },
    Unavailable { reason: String, hint: Option<Hint> },
}

/// Payload of `backend://status`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct BackendStatusEvent {
    pub backend: String,
    pub status: BackendStatus,
}

/// Payload of `device://availability`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct AvailabilityEvent {
    pub id: DeviceId,
    pub available: bool,
}

/// Payload of `state://changed`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct StateChangedEvent {
    pub id: DeviceId,
    pub state: DeviceState,
}

/// Payload of `profile://applied`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct ProfileAppliedEvent {
    pub name: String,
    pub report: ApplyReport,
}

/// Return type of `get_state`.
pub type StateMap = HashMap<DeviceId, DeviceState>;

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes every model type into `src/lib/types.gen.ts`.
    #[test]
    fn export_bindings() {
        let cfg = ts_rs::Config::default();
        let decls: Vec<String> = vec![
            DeviceId::decl(&cfg),
            Color::decl(&cfg),
            DeviceType::decl(&cfg),
            HardwareKey::decl(&cfg),
            DeviceCaps::decl(&cfg),
            ZoneKind::decl(&cfg),
            Led::decl(&cfg),
            Zone::decl(&cfg),
            Range3::decl(&cfg),
            ColorMode::decl(&cfg),
            Mode::decl(&cfg),
            Device::decl(&cfg),
            ColorSpec::decl(&cfg),
            Target::decl(&cfg),
            ModeParams::decl(&cfg),
            ZoneState::decl(&cfg),
            DeviceState::decl(&cfg),
            MatchKey::decl(&cfg),
            ProfileDevice::decl(&cfg),
            EffectRef::decl(&cfg),
            Profile::decl(&cfg),
            ProfileMeta::decl(&cfg),
            ApplyReport::decl(&cfg),
            OpenRgbSettings::decl(&cfg),
            Settings::decl(&cfg),
            SceneCategory::decl(&cfg),
            EffectMeta::decl(&cfg),
            Hint::decl(&cfg),
            BackendStatus::decl(&cfg),
            BackendStatusEvent::decl(&cfg),
            AvailabilityEvent::decl(&cfg),
            StateChangedEvent::decl(&cfg),
            ProfileAppliedEvent::decl(&cfg),
            crate::error::ApiError::decl(&cfg),
        ];
        let mut out = String::from(
            "// Chroma Nexus - TypeScript bindings for the Rust data model.\n// Author: Adel Odeh (AO). Regenerate with `npm run gen:types`; do not edit by hand.\n\nexport type JsonValue = number | string | boolean | Array<JsonValue> | { [key in string]?: JsonValue } | null;\n\n",
        );
        for d in decls {
            out.push_str("export ");
            out.push_str(d.trim_start_matches("export "));
            out.push_str("\n\n");
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/types.gen.ts");
        std::fs::write(path, out).expect("write types.gen.ts");
    }
}
