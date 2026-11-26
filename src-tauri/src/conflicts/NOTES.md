# Conflict detection and exclusions (WP4)

Module: `src-tauri/src/conflicts/`. Data: `known_apps.json` (embedded, 32 entries). Types are exported to `src/lib/conflicts.gen.ts` by the test `export_conflict_bindings`.

## Wiring needed outside this module

`src-tauri/src/lib.rs`: `pub mod conflicts;`

`src-tauri/Cargo.toml`, `[target.'cfg(windows)'.dependencies].windows` features, add:
`"Win32_Foundation"`, `"Win32_System_Diagnostics_ToolHelp"`, `"Win32_System_Services"`. `winreg` is already a dependency.

## Public API

```rust
conflicts::known_apps() -> &'static [KnownApp]
conflicts::evaluate(known: &[KnownApp], procs: &[String], svcs: &[String], devices: &[Device]) -> Vec<Conflict>   // pure
conflicts::scan(devices: &[Device]) -> Vec<Conflict>                                  // live system, blocking, ~ms
conflicts::is_excluded(dev: &Device, rules: &[ExclusionRule], conflicts: &[Conflict]) -> bool
conflicts::should_yield(dev: &Device, settings: &ConflictSettings, conflicts: &[Conflict]) -> bool  // rules + auto_yield
conflicts::visible(conflicts: &[Conflict], settings: &ConflictSettings) -> Vec<Conflict>            // drops dismissed / Ignore
```

`scan` is blocking; call it from `spawn_blocking`.

## Matching rules

- Names are case-insensitive, `.exe` is optional, a trailing `*` is a prefix wildcard.
- Services are matched against both the short name and the display name (both are collected).
- Running kernel drivers are included in the service list (needed for Vanguard `vgk`).
- A conflict is reported when a process or service matches AND (at least one device is affected OR the entry has `always_report`). Anti-cheat and multi-vendor tools use `always_report`.
- Affected devices: `hw.vid` in `vids`, OR vendor/name substring in `vendors`, OR (no vendors listed and `device_types` matches). Entries with no VIDs but both vendors and types (DRAM tools) need vendor AND type, because OpenRGB reports many DRAM kits as "ASUS Aura DRAM".
- `multi_backend_only` (Windows Dynamic Lighting) limits matches to devices with `also_seen_in` set or on the `dynlight` backend.
- Windows Dynamic Lighting has no process. `scan` injects the marker `@os:dynamic_lighting` into the process list when `HKCU\Software\Microsoft\Lighting\AmbientLightingEnabled` is non-zero. The key name is not officially documented (marked uncertain); a missing value counts as off.

## Exclusion semantics

- `Device`, `Vendor`, `DeviceType`: always excluded.
- `App{YieldDevices}`: excluded only while that app is in the current conflict list and owns the device.
- `App{Ignore}`: never excludes. `visible()` hides the conflict and `should_yield` skips it.
- `ConflictSettings.auto_yield` (default true): `should_yield` also yields devices affected by any `Severity::Block` conflict. `Warn` conflicts never auto-yield.
- `dismissed` only hides the banner; yielding is unchanged.

"Yield" means the engine must not write to the device and must not fight for it: skip it in render and apply paths, report it as excluded, resume when the conflict clears.

## Scan strategy (chosen)

Options considered:

| Option | Verdict |
|---|---|
| Constant polling | Rejected (resource rule). |
| WMI `Win32_ProcessStartTrace` / `Win32_ProcessStopTrace` | Needs administrator (ETW kernel provider). Rejected: the app runs unelevated. |
| WMI `__InstanceCreationEvent WITHIN n` on `Win32_Process` | Works unelevated but WMI polls internally and needs a COM/WMI client; not cheaper than doing the scan ourselves. Rejected. |
| Event-driven scans plus a 30 s timer only while needed | Chosen. |

Core engine contract:

1. Scan on startup, after the first device enumeration, on window show, on manual rescan, and after any backend reconnect or device list change.
2. Run a 30 s timer ONLY while (a) the window is visible, or (b) the last scan reported at least one conflict. With the window hidden and no conflict, no timer runs and no scan happens.
3. Emit `conflicts://changed` only when the new list differs from the previous one (compare `app_id`, `running_*`, `affected_devices`).
4. On a new Block conflict while a profile or effect is running, drop the affected devices from the render target immediately (`should_yield`), without waiting for the user.

Cost per scan: one `CreateToolhelp32Snapshot` (about 300 processes), one `EnumServicesStatusExW` over active services and drivers (one or two calls with a 128 KiB buffer), one registry read. No handles are kept open.

## Integration spec

Commands (all `Result<_, ApiError>`):

- `list_conflicts() -> Vec<Conflict>`: cached list, filtered with `visible`. Add `list_conflicts(rescan: bool)` or a separate `rescan_conflicts` if the UI wants a forced scan; a forced scan is the "on rescan" trigger.
- `get_conflict_settings() -> ConflictSettings`
- `set_conflict_settings(settings: ConflictSettings)`: persist (store inside `Settings` or a sibling `conflicts.json` in the config dir; WP4 does not touch `model::Settings`), then recompute yields and emit `conflicts://changed`.
- `dismiss_conflict(app_id: String)`: push to `dismissed`, persist, emit.
- Event `conflicts://changed`, payload `Vec<Conflict>` (unfiltered, so the Settings page can show ignored ones; the UI filters with the same rules or the backend sends two lists).

Engine: hold `Arc<RwLock<Vec<Conflict>>>` plus `ConflictSettings`. Before any write to a device call `should_yield(dev, &settings, &conflicts)`. Also useful: a `device_excluded(id) -> bool` map in `get_devices` results, or a separate `excluded_devices` field, so the UI can badge devices.

UI hooks (frontend is not touched here):

- Devices page: a banner listing visible conflicts (severity colour, app name, running process names, fix text, buttons "Rescan", "Dismiss", "Yield these devices" which adds `App{YieldDevices}`, "Ignore this app" which adds `App{Ignore}`).
- Device card: "Excluded" badge when `should_yield` is true, with a tooltip naming the reason (rule or app).
- Settings > Conflicts: auto-yield toggle, list of rules with remove buttons, add rule forms (device, vendor VID, device type, app), list of dismissed apps with restore, and the full known-app list with currently running state.

## Data caveats

Process and service names for many vendors are not publicly documented. Every entry carries `uncertain` (fields that were not verified against an installed copy) and `sources` (URLs). Prefer to fix names after testing on a machine with the app installed. VIDs are decimal in JSON (iCUE 6940 = 0x1B1C, SteelSeries 4152 = 0x1038, Razer 5426 = 0x1532, Logitech 1133 = 0x046D, ASUS 2821 = 0x0B05, MSI 5218 = 0x1462, Gigabyte 4164 = 0x1044, NZXT 7793 = 0x1E71, Cooler Master 9494 = 0x2516, Thermaltake 9802 = 0x264A, Alienware 6012 = 0x187C, ASRock 9934 = 0x26CE, Lian Li 3314 = 0x0CF2, HyperX 2385 = 0x0951).

Deliberately not listed: Wallpaper Engine (it drives lighting through the vendor apps above, so those apps are the conflict), and OpenRGB itself (managed by the OpenRGB launcher in the backend).

SMBus note: OpenRGB can use an SMBus mutex on Windows for coexistence with other SMBus users (HWiNFO and similar). Enabling it is a backend concern, not handled here.

## Close app (WP7)

Module `close.rs`; commands `preview_close_conflicting_app`, `close_conflicting_app(appId, includeServices)`, `close_conflicting_app_elevated(appId)`.

- The webview sends only an app id. Targets are the intersection of that entry's `processes` / `services` and a fresh snapshot of what runs now. Unknown ids and entries with `closable: false` (anti-cheat, Windows Dynamic Lighting, the Logitech LampArray bridge) are refused. Kernel drivers are never stopped.
- Per-entry fields: `closable`, `never_stop` (services shown as "left running", never stopped, and never a reason to report a conflict by themselves; must also appear in `services`), `close_order` (kill order, parent tray/launcher first; unlisted processes go last), `warnings` (shown in the confirm dialog).
- Order: processes (ordered, `TerminateProcess`, waits up to 2 s for exit), then services (`ControlService` STOP, waits up to 5 s), then a second snapshot: a process that failed but is gone counts as closed, a respawned matching process is killed once more.
- Access denied on a service sets `needs_admin`. `close_conflicting_app_elevated` then runs `%SystemRoot%\System32\sc.exe stop "<name>"` through `ShellExecuteExW` with verb `runas` (one UAC prompt per service), only for names that pass `safe_service_name`. Service start types are never changed.
- After a close the core waits 600 ms, rescans devices, rescans conflicts (emits `conflicts://changed`, resumes yielded devices) and asks the engine to rewrite the known state of the app's affected devices (`EngineHandle::reapply`).
- Live check: `cargo test --lib live_scan_prints -- --ignored --nocapture` prints the scan for the development PC's devices and the close previews. It closes nothing.
- OpenRGB: `launcher::openrgb_running` also treats a running Windows service named `OpenRGB` as running, so the launcher never spawns a second copy.
