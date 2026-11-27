// Chroma Nexus - TypeScript bindings for the Rust data model.
// Author: Adel Odeh (AO). Regenerate with `npm run gen:types`; do not edit by hand.

export type JsonValue = number | string | boolean | Array<JsonValue> | { [key in string]?: JsonValue } | null;

export type DeviceId = string;

export type Color = { r: number, g: number, b: number, };

export type DeviceType = "Motherboard" | "Dram" | "Gpu" | "Cooler" | "LedStrip" | "Keyboard" | "Mouse" | "Mousemat" | "Headset" | "HeadsetStand" | "Gamepad" | "Light" | "Speaker" | "Virtual" | "Storage" | "Case" | "Microphone" | "Accessory" | "Keypad" | "Laptop" | "Monitor" | "Unknown";

export type HardwareKey = { vid: number | null, pid: number | null, serial: string | null, hid_path: string | null, };

export type DeviceCaps = { per_led: boolean, per_zone: boolean, hw_brightness: boolean, modes: boolean, };

export type ZoneKind = "Single" | "Linear" | { "Matrix": { w: number, h: number, } };

export type Led = { index: number, name: string, pos: [number, number, number] | null, };

export type Zone = { id: number, name: string, kind: ZoneKind, leds: Array<Led>, resizable: [number, number] | null, };

export type Range3 = { min: number, max: number, value: number, };

export type ColorMode = "None" | "PerLed" | "ModeSpecific" | "Random";

export type Mode = { index: number, name: string, flags: number, speed: Range3 | null, brightness: Range3 | null, direction: number | null, color_mode: ColorMode, colors: Array<Color>, colors_min_max: [number, number], };

export type Device = { id: DeviceId, backend: string, name: string, vendor: string, kind: DeviceType, description: string, location: string, hw: HardwareKey, zones: Array<Zone>, led_count: number, modes: Array<Mode>, active_mode: number | null, caps: DeviceCaps, available: boolean, also_seen_in: Array<string>, };

export type ColorSpec = { "Solid": Color } | { "PerLed": Array<Color> };

export type Target = "All" | { "Device": DeviceId } | { "Zone": [DeviceId, number] };

export type ModeParams = { speed: number | null, brightness: number | null, direction: number | null, colors: Array<Color>, };

export type ZoneState = { zone: number, color: ColorSpec, };

export type DeviceState = { mode: number | null, mode_params: ModeParams | null, brightness: number, zones: Array<ZoneState>, };

export type MatchKey = { device_id: DeviceId, name: string, vendor: string, hw: HardwareKey, location: string, };

export type ProfileDevice = { match_key: MatchKey, state: DeviceState, };

export type EffectRef = { id: string, params: JsonValue, };

export type Profile = { schema: number, name: string, 
/**
 * RFC 3339 timestamp.
 */
created: string, 
/**
 * RFC 3339 timestamp.
 */
modified: string, global_brightness: number, devices: Array<ProfileDevice>, effect: EffectRef | null, };

export type ProfileMeta = { name: string, modified: string, device_count: number, };

export type ApplyReport = { applied: number, missing: Array<MatchKey>, };

export type OpenRgbSettings = { host: string, port: number, auto_launch: boolean, exe_path: string | null, };

export type Settings = { start_minimized: boolean, autostart: boolean, apply_last_on_boot: boolean, last_profile: string | null, openrgb: OpenRgbSettings, prefer_backend: Array<string>, destroy_webview_when_hidden: boolean, skin_color: Color, 
/**
 * Check GitHub for a newer version after startup (at most once a day).
 */
auto_update: boolean, 
/**
 * Unix seconds of the last update check; 0 when never checked.
 */
last_update_check: number, 
/**
 * Sound output the Reactive scenes listen to: `auto`, `default` or an endpoint id.
 */
audio_source: string, };

export type SceneCategory = "fps" | "racing" | "cyber" | "ambient" | "nature" | "focus" | "night" | "party" | "reactive";

export type EffectMeta = { id: string, name: string, description: string, category: SceneCategory | null, };

export type Hint = "InstallOpenRgb" | "StartOpenRgbServer" | "EnableDynamicLighting" | "MakeAmbientController";

export type BackendStatus = "Disabled" | "Connecting" | { "Connected": { detail: string, } } | { "Unavailable": { reason: string, hint: Hint | null, } };

export type BackendStatusEvent = { backend: string, status: BackendStatus, };

export type AvailabilityEvent = { id: DeviceId, available: boolean, };

export type StateChangedEvent = { id: DeviceId, state: DeviceState, };

export type ProfileAppliedEvent = { name: string, report: ApplyReport, };

export type ApiError = { code: string, message: string, };

