# Chroma Nexus — Stage 1 Build Plan (approved)

No tool or vendor attribution in any file; credit Adel Odeh (AO).
App name: Chroma Nexus. Identifier: `com.adelodeh.chromanexus`. OpenRGB client name: "Chroma Nexus". Windows 10/11 only.
Approved UI: `design/mockup-v4.html` (monochrome, Inter + Doto dot-matrix fonts bundled locally, user's light color is the only accent, soft ambient glow, device rows with LED dot strips, ring color picker, Tesla-style wide slider, segmented mode control, red dot in logo). Match it closely.

## Stack
- Tauri 2 (`tray-icon` feature) + plugins: autostart, single-instance, window-state.
- Rust: tokio (rt-multi-thread, 2 workers, sync,time,net,macros), serde/serde_json, thiserror, async-trait, tracing(+subscriber file log), winreg, `openrgb2` crate (confined to backends/openrgb; fallback own proto), `windows` crate (Devices_Lights, Devices_Enumeration, Foundation, Foundation_Collections, UI, Foundation_Metadata), ts-rs (export types to `src/lib/types.gen.ts`). Dev: tempfile.
- Frontend: Svelte 5 runes + Vite + TS strict, @tauri-apps/api v2, plugin-autostart. Plain CSS tokens, no CSS framework, own color ring component. svelte-check, vitest.
- Verify crate versions with `cargo search` before pinning. Cargo is at `%USERPROFILE%\.cargo\bin` (may need PATH added in shell). MSVC build tools installed.

## Architecture
UI ⇄ thin Tauri commands ⇄ Engine actor (single tokio task owning state, `EngineMsg` over mpsc + oneshot reply) ⇄ `Vec<Box<dyn Backend>>` (OpenRgb, DynLight, Mock via `--mock` flag).
Backends push `BackendEvent` over channel; engine merges/dedupes, emits Tauri events. No polling/timers while idle. Stage-2 extension: `effects/mod.rs` stub `trait Effect { fn frame(&mut self, t: Duration, layout:&Layout)->Option<Frame> }`, ticker only while effect active.

## Folder layout
```
package.json vite.config.ts tsconfig.json svelte.config.js index.html .gitignore .editorconfig
scripts/test-all.ps1  TESTING.md
src/ main.ts App.svelte
  lib/ types.gen.ts api.ts api.mock.ts color.ts color.test.ts
  lib/stores/ devices.svelte.ts profiles.svelte.ts settings.svelte.ts status.svelte.ts
  components/ Shell Nav DeviceList DeviceRow DeviceDetail ZoneRow ColorRing BrightnessSlider ModeSegment PresetDots SyncView ScenesView SettingsView BackendStatus OpenRgbSetupGuide (.svelte)
  theme/ tokens.css base.css fonts/
src-tauri/ Cargo.toml build.rs tauri.conf.json capabilities/default.json icons/
  src/ main.rs lib.rs model.rs error.rs commands.rs tray.rs
  src/backend/ mod.rs mock.rs
  src/backends/ mod.rs openrgb/{mod,convert,launcher}.rs dynlight/{mod,convert}.rs
  src/engine/ mod.rs registry.rs render.rs
  src/effects/mod.rs
  src/storage/ profiles.rs settings.rs paths.rs
  tests/ engine_mock.rs profiles_roundtrip.rs
```

## Data model (model.rs; all Serialize+Deserialize+TS, Clone, Debug)
```rust
DeviceId(String) // "{backend}:{stable_key}"
Color{r,g,b:u8}
enum DeviceType{Motherboard,Dram,Gpu,Cooler,LedStrip,Keyboard,Mouse,Mousemat,Headset,HeadsetStand,Gamepad,Light,Speaker,Virtual,Storage,Case,Microphone,Accessory,Keypad,Laptop,Monitor,Unknown}
HardwareKey{vid:Option<u16>,pid:Option<u16>,serial:Option<String>,hid_path:Option<String>}
Device{id,backend:String,name,vendor,kind:DeviceType,description,location,hw:HardwareKey,zones:Vec<Zone>,led_count:u32,modes:Vec<Mode>,active_mode:Option<u32>,caps:DeviceCaps,available:bool,also_seen_in:Vec<String>}
DeviceCaps{per_led,per_zone,hw_brightness,modes:bool}
enum ZoneKind{Single,Linear,Matrix{w:u32,h:u32}}
Zone{id:u32,name,kind,leds:Vec<Led>,resizable:Option<(u32,u32)>}
Led{index:u32,name,pos:Option<(f32,f32,f32)>}
Mode{index:u32,name,flags:u32,speed:Option<Range3>,brightness:Option<Range3>,direction:Option<u8>,color_mode:ColorMode,colors:Vec<Color>,colors_min_max:(u32,u32)}
Range3{min,max,value:u32}; enum ColorMode{None,PerLed,ModeSpecific,Random}
enum ColorSpec{Solid(Color),PerLed(Vec<Color>)}
enum Target{All,Device(DeviceId),Zone(DeviceId,u32)}
DeviceState{mode:Option<u32>,mode_params:Option<ModeParams>,brightness:u8,zones:Vec<ZoneState>}
ZoneState{zone:u32,color:ColorSpec}
ModeParams{speed:Option<u32>,brightness:Option<u32>,direction:Option<u8>,colors:Vec<Color>}
Profile{schema:u32=1,name,created,modified,global_brightness:u8,devices:Vec<ProfileDevice>,effect:Option<EffectRef>}
ProfileDevice{match_key:MatchKey,state:DeviceState}
MatchKey{device_id,name,vendor,hw,location}
EffectRef{id:String,params:serde_json::Value}
ProfileMeta{name,modified,device_count:u32}
ApplyReport{applied:u32,missing:Vec<MatchKey>}
Settings{start_minimized,autostart,apply_last_on_boot:bool,last_profile:Option<String>,openrgb:OpenRgbSettings,prefer_backend:Vec<String>,destroy_webview_when_hidden:bool,skin_color:Color}
OpenRgbSettings{host:String="127.0.0.1",port:u16=6742,auto_launch:bool=true,exe_path:Option<String>}
```
Brightness: if caps.hw_brightness use mode brightness range, else scale RGB in render.rs (state keeps unscaled).

## Backend trait (backend/mod.rs)
```rust
#[async_trait] pub trait Backend: Send+Sync {
 fn id(&self)->&'static str;
 async fn start(&mut self, events: mpsc::Sender<BackendEvent>)->Result<(),BackendError>;
 async fn stop(&mut self);
 fn status(&self)->BackendStatus;
 async fn devices(&self)->Result<Vec<Device>,BackendError>;
 async fn rescan(&mut self)->Result<(),BackendError>;
 async fn set_colors(&self, dev:&DeviceId, zone:Option<u32>, colors:&ColorSpec)->Result<(),BackendError>;
 async fn set_mode(&self, dev:&DeviceId, mode:u32, params:&ModeParams)->Result<(),BackendError>;
 async fn set_hw_brightness(&self,_d:&DeviceId,_v:u8)->Result<(),BackendError>{Err(BackendError::Unsupported)}
 async fn apply_frame(&self, frame:&[(DeviceId,Vec<Color>)])->Result<(),BackendError>;
}
enum BackendStatus{Disabled,Connecting,Connected{detail:String},Unavailable{reason:String,hint:Option<Hint>}}
enum Hint{InstallOpenRgb,StartOpenRgbServer,EnableDynamicLighting,MakeAmbientController}
enum BackendEvent{DevicesChanged(&'static str),Status(&'static str,BackendStatus),Availability(DeviceId,bool)}
enum BackendError{NotConnected,NotFound(DeviceId),Unsupported,Io(String),Protocol(String)} // thiserror
```
MockBackend: built from Vec<Device>, records calls in Arc<Mutex<Vec<Call>>>, can inject failure/disconnect; `MockBackend::demo()` gives 6 devices matching the mockup.

## OpenRGB backend
Connect 500ms timeout, client name "Chroma Nexus", load controllers, listen DEVICE_LIST_UPDATED → rescan; reconnect backoff 2s→60s (sleep loop, no polling when connected). Static color: switch to "Direct" mode if present else "Static", then UPDATEZONELEDS/UPDATELEDS. Stable key location+serial, fallback name+index. VID/PID parsed from location `HID: \\?\HID#VID_xxxx&PID_yyyy`.
Launcher: try TCP; if fail and auto_launch, find OpenRGB.exe (settings exe_path → Uninstall registry InstallLocation → %ProgramFiles%\OpenRGB → PATH → winget location `%LOCALAPPDATA%\Microsoft\WinGet\Packages\OpenRGB*`), spawn `--server --startminimized --server-port <port>` with CREATE_NO_WINDOW, retry connect 10×500ms. Not found → Unavailable{hint:InstallOpenRgb}. Never kill a server we didn't spawn.

## Dynamic Lighting backend
DeviceWatcher on `LampArray::GetDeviceSelector()`; `LampArray::FromIdAsync`; lamps→LEDs with positions; zone per LampPurposes or single; SetColor/SetColorsForIndices; BrightnessLevel; AvailabilityChanged → available. WinRT on dedicated MTA thread bridged by channel. Stable key = device interface id. Detect via ApiInformation; Win10 → Disabled. Unpackaged apps only control while foreground unless set as ambient controller → available=false + hint MakeAmbientController. Note findings in `src-tauri/src/backends/dynlight/NOTES.md`.

## Dedupe (engine/registry.rs, pure `merge(lists,&prefs)->Vec<Device>`, unit tested)
Same device if vid+pid match and serials equal/both empty, else normalized hid_path match. Never dedupe within one backend. Winner per prefer_backend (default ["openrgb","dynlight"]), except if OpenRGB device lacks Direct mode prefer dynlight. Loser hidden, name pushed to also_seen_in.

## Tauri commands (async, Result<T,ApiError{code,message}>)
list_devices, rescan, backend_status->Vec<(String,BackendStatus)>, set_color(target,color), set_led_colors(device,zone,colors), set_brightness(target,value), set_mode(device,mode,params), get_state->HashMap<DeviceId,DeviceState>, list_profiles, load_profile(name), save_profile(name), apply_profile(name)->ApplyReport, delete_profile, rename_profile(from,to), import_profile(path), export_profile(name,path), get_settings, set_settings(settings) (toggles autostart), openrgb_locate->Option<String>, openrgb_launch, list_effects->Vec<EffectMeta> (empty stub).
Events: `devices://changed` (Vec<Device>, debounced 250ms), `backend://status` {backend,status}, `device://availability` {id,available}, `state://changed` {id,state}, `profile://applied` {name,report}.
UI coalesces picker drags via rAF ≤30/s; engine keeps only latest pending write per target; skip unchanged writes.

## Efficiency rules
No idle timers. Close → hide to tray; after 60s hidden destroy webview (setting, default on), recreate on show. start_minimized → no webview at boot. Batch packets. Lazy backend start. CSS: no infinite animations except subtle, respects prefers-reduced-motion; backdrop-filter only on the static side panel. Release profile: opt-level="s", lto=true, codegen-units=1, strip=true, panic="abort". Target idle CPU 0%, <25MB RSS hidden.

## Persistence
`app_config_dir()` → settings.json, profiles/<slug>.json, logs/. Atomic writes (tmp+rename). Boot: load settings, start backends, wait first DevicesChanged per backend (≤10s), apply last_profile if enabled; late devices re-applied on add.

## Tray
Show, Scenes submenu (apply), All off, Quit. Left-click toggles window. Single instance focuses existing.

## Tests
cargo test (registry merge/dedupe tables, render brightness, profile roundtrip+MatchKey rematch, engine+mock: set_color All reaches all, zone targeting, unchanged-write skip, disconnect status, apply_profile missing report, openrgb convert fixtures + VID/PID parse), cargo clippy -D warnings, cargo fmt --check, npm run check, npm run test, gen types. `npm run tauri dev -- -- --mock` runs UI on mock. scripts/test-all.ps1 runs all, stops on first failure.

## Work packages
- WP0 (first): scaffold whole project (Tauri+Svelte template, configs, Cargo.toml with all deps, folder skeleton with compiling stubs), model.rs, error.rs, backend/mod.rs, backend/mock.rs, types.gen.ts, api.ts signatures, backends/mod.rs factory stubs. Must `cargo build` and `npm run check` green.
- WP1 core: lib.rs, main.rs, engine/*, effects/mod.rs, storage/*, commands.rs, tray.rs, tests/*, tauri.conf.json, capabilities, icons, scripts/test-all.ps1, TESTING.md. Owns Cargo.toml.
- WP2 backends: src-tauri/src/backends/** only. Request Cargo.toml changes from lead in final report (or edit only the [dependencies] lines for openrgb2/windows already present).
- WP3 frontend: everything in src/ except types.gen.ts, plus package.json, vite/ts/svelte configs, index.html. api.mock.ts for browser dev.
Contract files (model.rs, backend/mod.rs, types.gen.ts) frozen after WP0.
