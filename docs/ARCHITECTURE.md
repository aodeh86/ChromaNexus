# Chroma Nexus Architecture

This document describes how Chroma Nexus is built: the components, how they communicate, and the rules that keep resource use low. It is the reference for developers working on the codebase.

## Overview

```
UI (Svelte 5)  <->  Tauri commands  <->  Engine actor  <->  Backends
                                            |                 |- OpenRgb
                                            |                 |- DynLight
                                            |                 |- Nzxt (native HID)
                                            |                 '- Mock (--mock)
                                            +--> Effect ticker (software effects, runs only while active)
                                            +--> Storage (settings, scenes, zone sizes, setup state, logs)
                                            +--> Conflicts (detection, yield rules, close)
                                            +--> Setup (first run, background automation)
```

- The **UI** renders state and sends user intent. It holds no device logic.
- **Tauri commands** are thin. Each one forwards a request to the engine and returns the result.
- The **engine** is a single tokio task that owns all state. It receives messages over an mpsc channel. Each request carries a oneshot channel for the reply.
- **Backends** talk to hardware or the operating system. Each backend implements the same trait and reports changes as events.
- The **setup** module and the **conflict** module react to engine and conflict events. They do not poll.

## Engine

The engine is an actor. Only the engine task mutates device state, so no locks are needed around device data.

Responsibilities:

- Holds the merged device list and the last known state of every device and zone.
- Renders colors into frames. Applies the brightness scale (see Rendering).
- Sends writes to backends. Keeps only the latest pending write per target, and skips writes that match the current state.
- Runs the software effect ticker (see [Software effects](#software-effects)).
- Applies scenes and reapplies saved state when devices return.
- Emits Tauri events when state changes.

Shrinking a resizable zone first writes black over the whole zone at its old size, so LEDs beyond the new size are not left on an old color. The zone wizard does this blanking on the UI side (`resizeBlanking` in `src/lib/wizard.ts`, a `setLedColors` call followed by `resizeZone`). When a hub channel is set below its maximum, the wizard shows a hint that LEDs beyond the count keep their last color (`partialHint`).

Write coalescing: when the user drags the color ring, the UI sends at most about 30 updates per second. The engine keeps only the newest pending value for each target.

### Rendering

Brightness is applied at render time. The stored state keeps the unscaled colors, so changing brightness never loses the chosen color.

- If the device supports hardware brightness (`caps.hw_brightness`), the brightness is sent to the mode's brightness range.
- Otherwise the RGB values are scaled in `engine/render.rs`.

### Excluded devices

Before any write, the engine asks the conflict rules whether the device may be written. A yielded device receives no writes from the render, apply, or effect paths. It is reported as excluded and resumes when the conflict clears.

### Software effects

The effect ticker lives in `engine/fx.rs`, as part of the engine actor. It is designed to cost nothing while idle.

- The ticker exists only while an effect is active. The actor's `select!` has a timer arm that stays `pending` forever when there is no next tick. That is the case when no effect runs, when a static effect has sent its single frame, or when there is no device to draw on.
- Each tick renders one frame with the effect's `Runner` and sends it. Frames go out through `Backend::apply_frame`, one batched call per backend. A frame must reach the backend within 750 ms or the tick is dropped. A failed write is retried after 1 s.
- Only devices whose colors changed are sent. The runner keeps the last sent colors per device and marks the rest as clean.
- Devices with a matching hardware mode (`hardware: true`) run that mode through `set_mode` and receive no frames. Their previous state is restored when the effect stops.
- **Compatibility mode.** A device with `compat_static` on (stored in `device_prefs.json`) receives one solid color per frame, the average of its frame, through `set_colors` (the hardware Static path on OpenRGB) instead of `apply_frame`. Updates are limited to 10 per second per device and unchanged colors are skipped. The Cooler Master mouse (VID_2516 PID_0101) is seeded on.
- **Live tuning.** `update_effect_params` retunes the running `Runner` (speed, brightness) without restarting the effect. The UI coalesces calls to 10 per second.
- Devices that cannot take frames are skipped. `eligible()` in `engine/fx.rs` drops a device when its backend reports `excluded_from_effects` (the NZXT keyboard, see [NZXT backend](#nzxt-backend)). Such a device gets the scene as one onboard animation or one static color (never frames) while effects run on the others.
- A device the user takes over manually while an effect runs is released from the effect.
- Stopping the effect, or **All off**, clears the next tick. `EffectChanged` is emitted with the new state.

## Backends

Every backend implements the `Backend` trait:

| Method | Purpose |
|---|---|
| `id()` | Stable backend identifier (`openrgb`, `dynlight`, `nzxt`, `mock`). |
| `start(events)` | Connects and starts sending `BackendEvent`s on the channel. |
| `stop()` | Releases the connection. |
| `status()` | Returns `BackendStatus` for the UI. |
| `devices()` | Returns the device list. |
| `rescan()` | Re-enumerates devices. |
| `set_colors(device, zone, colors)` | Writes a solid or per-LED color. |
| `set_mode(device, mode, params)` | Selects a hardware mode. |
| `set_hw_brightness(device, value)` | Optional. Default returns `Unsupported`. |
| `apply_frame(frame)` | Writes a batch of device frames in one call. |

Backends report `BackendEvent::DevicesChanged`, `Status`, or `Availability`. The engine merges and deduplicates the results.

### OpenRGB backend

- Connects to the OpenRGB SDK server (default `127.0.0.1:6742`) with a 500 ms connect timeout. The client name is "Chroma Nexus".
- Listens for `DEVICE_LIST_UPDATED` and rescans when it arrives.
- Reconnects with a backoff from 2 s up to 60 s. While connected, it waits for events and does not poll.
- **Solid colors.** For a solid color on the whole device (or on a single-zone device), the backend uses the hardware "Static" mode with that color, because it is the most widely honoured path. Some devices, such as certain Cooler Master mice, ignore Direct after a mode change. Devices without a Static mode take the per-LED path.
- **Per-LED colors.** The first per-LED write after a mode change switches the device through Static (or Off) and then to Direct, which forces a real mode switch. Later writes go straight to Direct.
- Stable device key: location and serial, with name and index as fallback. VID and PID are parsed from the HID location string.
- **Launcher.** If the server is not reachable and auto-launch is enabled, the launcher finds `OpenRGB.exe` and starts it with `--server --startminimized --server-port <port>` without a console window. The search order is the copy bundled with the app, then an installed copy (settings path, uninstall registry, standard install folders, PATH, WinGet packages). It retries the connection up to 10 times. A server that Chroma Nexus did not start is never stopped by the app.
- **Bundled copy configuration.** Only the bundled `OpenRGB.exe` is started with `--config <app config>/openrgb`. Chroma Nexus writes `OpenRGB.json` there once, adding the hash of OpenRGB's Windows "I2C/SMBus interfaces failed to initialize" popup to `LogManager.dialog_no_show_hashes` (the hash is the MSVC `std::hash<std::string>`, 64-bit FNV-1a, of the dialog text in OpenRGB 1.1.0; a test checks it). A missing PawnIO driver is explained by Chroma Nexus itself. A user's own OpenRGB install and its configuration are never touched.
- **PawnIO.** `pawnio.rs` reads the `PawnIO` driver service from the Service Control Manager (with an Uninstall registry fallback). `pawnio_status` returns `{installed, running}`. `pawnio_install` runs `winget install --id namazso.PawnIO -e` through one UAC prompt; the UI then restarts OpenRGB with administrator rights (`setup_start_engine`) and rescans. Wizard step 1 and Settings show a card while the driver is missing.
- **Elevated start.** For motherboard and memory (SMBus) lighting, the launcher can restart the copy it started with administrator rights through a UAC prompt. The choice is stored as `smbus_elevated` in `setup.json`, and it sets the launcher's elevation preference on load and on every save.

### Dynamic Lighting backend

- Uses `Windows.Devices.Lights.LampArray` through a `DeviceWatcher`.
- All WinRT objects live on one dedicated MTA thread. The thread blocks on a channel, so idle cost is zero. Watcher callbacks only enqueue messages.
- Detection requires the LampArray type and Windows build 22000 or later. Older systems report the backend as `Disabled`.
- Lamps are grouped into zones by `LampPurposes`. A single group becomes one zone named "All".
- Stable key: the device interface identifier.
- Unpackaged applications control LampArray devices only while they are in the foreground. Background control requires package identity. See `src-tauri/src/backends/dynlight/NOTES.md`.

### NZXT backend

`src-tauri/src/backends/nzxt/` drives the NZXT Function Elite MiniTKL keyboard (USB VID 0x1E71, PID 0x212A) over raw HID. It is native: OpenRGB is not used for this keyboard. The design notes and the packet captures are in `NOTES.md` in the same folder.

| File | Role |
|---|---|
| `mod.rs` | The `NzxtBackend` (the `Backend` trait), the worker thread, the device model, and the conflict unit test. |
| `hid.rs` | Enumeration, interface opening, writes, and hotplug notifications. Windows HID and configuration-manager calls. |
| `proto.rs` | The packet builders, the opcode whitelist, the model table (`MODELS`), and the `Limiter`. The only place that builds packets. |

- **Interface.** The keyboard exposes a vendor interface (`MI_01`) with usage page 0xFFCA. Discovery is read-only: a SetupDi enumeration of HID interfaces, a VID and PID check on the device path, then a `HidP_GetCaps` check of the usage page. The interface is opened with access 0 for this check, so nothing is sent.
- **Reports.** Every packet is a 64-byte report with report ID 0x43. `Packet` has a private field, and `is_allowed` accepts only report ID 0x43 in three shapes, all for profile byte 0: opcode 0x30 (key color), opcode 0x33 (perimeter color in static mode, full mask), and opcode 0x41 (brightness for area 0, keys, or area 1, perimeter). Unit tests check every other opcode is refused.
- **Writes.** `WriteFile` is overlapped, on a handle opened for read and write. The keyboard answers with an echo and an acknowledgement. Both are read with a 150 ms timeout and discarded. A missing reply is logged as a warning.
- **Model.** One device of kind Keyboard with two zones, each holding one static color: "Keys" (88 logical LEDs) and "Perimeter" (45 logical LEDs, the edge strip). Capabilities: `hw_brightness` and `per_zone`, with no per-LED or modes. Brightness is a separate control, sent for the keys area and the perimeter area. The stable id is `nzxt:1e71_212a_<serial>`, with the serial taken from the HID string when present.
- **Rate limiter.** The keyboard saves every value to its memory, so `Limiter` allows at most one write per second per opcode and area (keys color, perimeter color, keys brightness, perimeter brightness). It keeps only the newest value and drops values that have not changed. After a failed write it keeps the value as owed and retries. After a replug it writes the wanted values once more, still paced by the limiter.
- **Effects.** `excluded_from_effects` returns true for this backend. The engine never sends frames to it, and `apply_frame` is a no-op. Static colors reach the keyboard through `set_colors`. A per-LED list is reduced to its first color.
- **Hotplug.** `hid::watch` registers `CM_Register_Notification` on the HID interface class. Each notification only sends a `Hotplug` command to the worker, which schedules a rescan. The worker thread blocks on a channel and wakes only for commands, notifications, or the limiter deadline, so it does not poll.
- **Conflicts.** NZXT CAM (`NZXT CAM.exe`) is listed in `conflicts/known_apps.json` as `nzxt_cam`, with severity Block and closable. While it runs it blocks the keyboard, so the engine excludes the device. Closing it through the banner uses the normal close path.
- **Not done.** Per-key colors, for which no command is known. Perimeter modes other than static (breathing, wave, multi-stop) are never sent, and effects exclude the keyboard.

### Mock backend

`MockBackend` is built from a fixed device list and records every call. It can simulate failures and disconnects. It runs when the app starts with `--mock`, and it supports UI development without hardware.

## Device deduplication

A device can be reported by more than one backend. The registry merges the lists with a pure function that is covered by unit tests.

- Two entries are the same device when vendor ID and product ID match, and serial numbers are equal or both empty. If that does not match, a normalized HID path match also counts.
- A backend is never deduplicated against itself.
- The winner is chosen by backend preference (default `openrgb`, then `dynlight`). A device without Direct mode in OpenRGB yields to Dynamic Lighting.
- The losing entry is hidden. Its backend name is added to `also_seen_in` on the winner.

## Setup and background automation

First-run setup and its background automation live in `src-tauri/src/setup.rs`. The wizard itself is `src/components/SetupWizard.svelte`, with its step logic in `src/lib/setup.ts` and its store in `src/lib/stores/setup.svelte.ts`.

### Setup state

Setup state is kept in its own file, `setup.json`, not in `settings.json`.

| Field | Meaning |
|---|---|
| `completed` | The wizard ran to its end at least once. The wizard opens on startup while this is `false`. |
| `smbus_elevated` | The user allowed the elevated OpenRGB start (motherboard and memory lighting). |
| `always_close` | App identifiers closed automatically whenever they appear. |
| `allow_warned` | Apps with warnings (for example, audio routing) that the user allowed to be closed. |

Missing or unreadable files load as the defaults. Writes are atomic. "Skip for now" in the wizard only hides it for the session. "Run setup again" in Settings reopens it from the first step.

### Automatic channel sizing

`on_devices_changed` runs on every `DevicesChanged` event, with or without a window.

- It plans a size for each resizable zone of an available device that has 0 LEDs. The target is `max.min(ARGB_CAP).max(min)`, where `ARGB_CAP` is 120. A device that reports 500 LEDs on an ARGB header therefore gets 120, and a fan with a fixed maximum of 96 gets 96.
- Zones with a saved size in `zone_sizes.json` are skipped, because the engine restores the user's choice.
- Each zone is tried once per session, which prevents retry loops. A `sizing` flag keeps only one pass running at a time.
- The engine applies each size through `resize_zone`, then reapplies the known state of the changed devices. A notice is sent to the window.

The wizard's **Find devices** step calls the same logic on demand (`setup_auto_size`).

### Automatic closing

`on_conflicts` runs whenever the conflict list changes.

- Targets are apps in `always_close` that are closable, that are not blocked by warnings unless listed in `allow_warned`, and that are not dismissed or ignored.
- Closing uses the same close path as the banner (see [Closing an application](#closing-an-application)), with processes only. Services need administrator rights, so they are left alone here.
- An app is marked as in progress while its close is attempted, and that mark is cleared when the app leaves the list. A later reappearance is handled again.

### Events and commands

- `setup://notice` carries a short text for the UI to show as a toast.
- Commands: `setup_get`, `setup_set`, `setup_engine_probe` (returns the engine source: `Bundled`, `Installed`, `Running`, or `Missing`, plus reachability and elevation options), `setup_start_engine` (with an `elevated` flag), `setup_auto_size`, and `setup_reapply`.

Setup automation never polls and owns no timer.

## Software effects

The effect code lives in `src-tauri/src/effects/`.

| File | Role |
|---|---|
| `mod.rs` | The `Effect` trait, the parameter type `EffectParams`, the catalog of the software effects, color resolution, the speed curve, and the mapping to hardware modes. |
| `library.rs` | The nine core effect implementations (including Gradient). Each is a pure function of effect time and the device layout. |
| `extra.rs` | The other 19 software effects. Same rules as `library.rs`. |
| `audio/` | Sound-reactive effects and scenes: WASAPI loopback capture, analysis, the nine reactive effects, and the 13 Reactive scenes. See Audio-reactive effects below. |
| `color.rs` | Shared color helpers (HSV conversion, interpolation, palette, noise). |
| `runner.rs` | `Runner`: the speed-scaled clock, device brightness and the global brightness scale, and change tracking for each device. |
| `builtin.rs` | The 44 built-in scenes in six categories. They are read-only and are referenced as `builtin:<name>`. `scenes()` also returns the four Reactive scenes from `audio/scenes.rs`, 48 in all. |

Key rules:

- **Effects are pure.** An effect fills a pre-sized frame for a given time. Speed is applied by the runner (the clock is multiplied, from x0.25 at speed 0 to x4 at speed 100, with 50 as x1). Brightness is applied after the effect. The same time always gives the same frame.
- **Parameters** (`EffectParams`): up to 8 color slots, speed (0 to 100, default 50), brightness (0 to 100, default 100), targets (`None` for all devices, or a list of device identifiers), fps (15 or 30, default 30), and `hardware` (prefer a matching hardware mode). Values are clamped by `sanitized()`.
- **Frame timing.** 15 fps is about 66.7 ms per frame and 30 fps about 33.3 ms. The runner caps the time step it accepts at 250 ms, so a stalled process does not make an effect jump.
- **Hardware modes.** Each effect lists the names of hardware modes that can stand in for it (for example, Neon Pulse can use "Breathing"). The first match on the device is used. Its speed and brightness are scaled from the device's own ranges, and its colors come from the effect's color slots. Effects with no matching mode (Neon, Aurora, Static Gradient) are always software.
- **Layout.** LEDs are numbered across a device's zones in zone order. Positions along the device are normalized to 0..1 from the real LED positions when every LED reports one, otherwise from the LED index. Rainbow Wave is continuous across zones for this reason.

### The nine core effects

| Id | Name | Notes |
|---|---|---|
| `neon` | Neon | Steady saturated color with slight shimmer. |
| `neon_pulse` | Neon Pulse | Two colors, one 6 s cycle. Hardware: Breathing, Breathe, Pulse. |
| `breathing` | Breathing | One color, 4 s cycle, shaped curve. Hardware: Breathing, Breathe, Pulse. |
| `color_cycle` | Color Cycle | All lights share one hue, 12 s per turn. Hardware: Spectrum Cycle, Color Cycle, and others. |
| `rainbow_wave` | Rainbow Wave | Hue varies along each device, continuous across zones. Hardware: Rainbow Wave, and others. |
| `comet` | Comet | Head and tail per zone, 2.4 s per pass. Hardware: Comet, Chase, Scan. |
| `fire` | Fire | Flickering two-layer noise, always warm. Hardware: Fire, Flame. |
| `aurora` | Aurora | Up to three colors drifting with noise. |
| `static_gradient` | Static Gradient | Two colors blended along the LEDs. `animated() == false`: the ticker sends one frame and stops. |

### Other software effects

`extra.rs` implements 19 more: `heartbeat`, `strobe`, `scanner`, `police_siren`, `lightning`, `rain`, `plasma`, `lava_lamp`, `waves`, `twinkle`, `meteor`, `ripple`, `tachometer`, `radar`, `glitch`, `candle`, `fireworks`, `team_split`, and `flashbang`. With the nine core effects, that makes 28 software effects. The editor offers all of them as animation chips, grouped by category.

### Audio-reactive effects

`effects/audio/` holds the nine reactive effects (`reactive_beat_pulse`, `reactive_spectrum_bars`, `reactive_bass_hit`, `reactive_volume_meter`, and the game effects `reactive_muzzle_flash`, `reactive_shockwave`, `reactive_rev_sync`, `reactive_dread`, `reactive_shimmer`) and the 13 Reactive scenes.

| File | Role |
|---|---|
| `capture.rs` | WASAPI loopback of the default render endpoint, in shared mode, on its own thread. Event driven. |
| `analysis.rs` | Turns the captured samples into a few numbers: level, peak, 16 bands, and beats. |
| `mod.rs` | The `Hub`, `Lease`, and `Feed` types that connect effects to the capture thread. |
| `reactive.rs` | The nine reactive effects. |
| `scenes.rs` | The 13 Reactive scenes (Beat Pulse, Spectrum Bars, Bass Drop, VU Meter, and nine game scenes). |

- **Lease.** A reactive effect acquires a `Lease` on the global `Hub` when it renders its first frame. The first lease starts the capture thread, and the last one stops it. Replacing one reactive effect with another keeps the thread running.
- **Privacy.** Capture runs only while a reactive effect is alive. Samples are reduced to numbers and dropped at once. Nothing is recorded, stored, or sent.
- **No sound device.** A reactive effect then shows a static dim glow, so the lights never look broken.

### Built-in scenes

`builtin.rs` holds 44 scenes: FPS (7), Racing (6), Cyber (9), Ambient (7), Nature (8), and Party (7). `audio/scenes.rs` adds the four Reactive scenes, and `scenes()` returns all 48. Each is an effect reference with a fixed set of parameters.

- `to_profile` turns a scene into a profile with the `builtin:` prefix in its name. That prefix never collides with a saved scene name.
- `from_ref` resolves a `builtin:<name>` reference. Settings such as `last_profile` may hold these references.
- Duplicating a built-in scene (`duplicate_builtin_scene`) saves an editable copy under a new name.

### Effect commands

`effect_catalog`, `start_effect`, `stop_effect`, `get_effect`, `list_builtin_scenes`, `apply_builtin_scene`, `duplicate_builtin_scene`, and `list_scene_effects`. See the [command table](#commands). `list_effects` returns the short catalog (id, name, description) of the software effects.

### Lights on/off switch

The Lighting page switch (`setOn` in `src/lib/stores/effects.svelte.ts`) uses existing commands. Off calls `stop_effect`, then `set_brightness` with target `All` and value 0, so keyboards that hold their own color go dark too. On sets `All` to 100, then starts the last look, or the first built-in scene when there is none. The tray **All off** item sets `All` to 0, and the engine ends the running effect in that case.

## Conflict detection

Chroma Nexus detects other software that controls the same lighting hardware. The rules live in `src-tauri/src/conflicts/`, and the known application list is embedded from `known_apps.json` (32 entries).

Matching:

- Process and service names are case-insensitive. The `.exe` suffix is optional. A trailing `*` matches a prefix.
- A conflict is reported when a process or service matches and at least one device is affected (or the entry sets `always_report`).
- Windows Dynamic Lighting is detected from a registry value. It has no process, so the scan adds a marker to the process list.

Scan schedule (event-driven):

1. Scan at startup, after the first device enumeration, when the window is shown, on manual rescan, and after any backend reconnect or device list change.
2. A 30-second timer runs only while the window is visible, or while the last scan reported a conflict. With the window hidden and no conflict, nothing runs.
3. `conflicts://changed` is emitted only when the list differs from the previous list.

Each scan takes one process snapshot, one service enumeration, and one registry read. No handles are kept open.

Yield rules:

- `App` exclusion with "yield devices" applies while that application is active and owns the device.
- "Ignore" hides the conflict and never excludes devices.
- Automatic yield (on by default) pauses devices affected by a blocking conflict.
- Dismissing a banner only hides it. It does not change yielding.

### Closing an application

`src-tauri/src/conflicts/close.rs` implements "Close app". Its safety model:

- The webview sends only an `app_id`. Everything that may be terminated is derived in the core from (a) that app's entry in `known_apps.json` and (b) a fresh snapshot of what is running now.
- `plan_close` takes the intersection of the entry's `processes` and `services` with the running set. Anything not listed, and anything in the entry's `never_stop` list, is never touched.
- Entries with `closable: false` (anti-cheat, Windows Dynamic Lighting, the Logitech LampArray bridge) are refused. Kernel drivers are never stopped.
- Processes are stopped in the entry's `close_order`, with unlisted processes last. Service names must pass `safe_service_name` before they reach `sc.exe`. Service start types are never changed.
- `preview_close_conflicting_app` returns the plan for the confirm dialog without changing anything.
- `close_conflicting_app` (with `include_services`) runs the plan. Services that need administrator rights are stopped only through `close_conflicting_app_elevated`, after the user confirms the Windows elevation prompt.
- After a close, the core rescans devices and conflicts and reapplies the known state.

## Persistence

Data lives in the application config directory (`app_config_dir()`):

| Path | Content |
|---|---|
| `settings.json` | Application settings (startup, autostart, OpenRGB, backend preference, conflict settings). |
| `setup.json` | First-run setup state: completed flag, elevation choice, always-close and allowed-warned apps. |
| `device_prefs.json` | Per-device options (`compat_static`). Known devices are seeded once. |
| `zone_sizes.json` | LED counts chosen for resizable zones (by wizard, or by automatic sizing). |
| `profiles/<slug>.json` | One file per scene. Stores device match keys, state, and an optional effect. |
| `logs/` | Application log files. |

- Writes are atomic: data goes to a temporary file, which is then renamed over the target.
- Scenes store a match key for each device (identifier, name, vendor, hardware IDs, location). On load, devices are matched by these keys, so a scene still applies after the device ID changes.
- On startup, the application loads settings, starts backends, and waits up to 10 seconds for the first device list from each backend. It then applies the last scene if enabled. Devices that appear later receive their saved state when they are added.

## Efficiency rules

These rules are part of the design. Changes must keep them.

- No idle timers. Timers run only while they are needed (for example, the conflict scan while the window is visible, or the effect ticker while an animated effect is active).
- Software effects send a frame only when a device's colors change. Static effects send one frame. Hardware-mode devices receive no frames.
- Writes to devices that store their state in memory (the NZXT keyboard) are paced by a limiter, at most one write per second for each opcode and area, and unchanged values are skipped.
- Closing the window hides it to the tray. With Memory saver enabled, the webview is destroyed one minute after hiding and recreated when the window is shown.
- With "Start minimized", no webview is created at startup.
- Backends start lazily where possible.
- Device writes are batched into frames.
- The UI animates only subtly, and respects `prefers-reduced-motion`.
- Release profile: `opt-level = "s"`, LTO, one codegen unit, stripped symbols, and `panic = "abort"`.
- Target: 0 % CPU and under 25 MB of memory while hidden with no conflict and no effect.

## Command and event API

Commands are asynchronous and return `Result<T, ApiError>`, where `ApiError` has a `code` and a `message`.

### Commands

| Command | Arguments | Returns | Purpose |
|---|---|---|---|
| `list_devices` | none | `Vec<Device>` | Current merged device list. |
| `rescan` | none | none | Re-enumerate all backends. |
| `backend_status` | none | `Vec<(String, BackendStatus)>` | Status of each backend. |
| `set_color` | `target`, `color` | none | Set color for all devices, one device, or one zone. |
| `set_led_colors` | `device`, `zone` (optional), `colors` | none | Per-LED colors for a zone. |
| `set_brightness` | `target`, `value` | none | Brightness 0 to 100. |
| `set_mode` | `device`, `mode`, `params` | none | Select a hardware mode. |
| `resize_zone` | `device`, `zone`, `size` | `Device` | Change the LED count of a resizable zone (wizard, automatic sizing). |
| `get_state` | none | map of `DeviceId` to `DeviceState` | Last known state of every device. |
| `list_profiles` | none | `Vec<ProfileMeta>` | Saved scenes. |
| `load_profile` | `name` | `Profile` | Read one scene. |
| `save_profile` | `name` | none | Save the current state as a scene. |
| `apply_profile` | `name` | `ApplyReport` | Apply a scene. Reports saved devices that are not connected. |
| `delete_profile` | `name` | none | Delete a scene. |
| `rename_profile` | `from`, `to` | none | Rename a scene. |
| `import_profile` | `path` | none | Import a scene file. |
| `export_profile` | `name`, `path` | none | Export a scene file. |
| `get_settings` | none | `Settings` | Read settings. |
| `set_settings` | `settings` | none | Update settings (toggles autostart). |
| `openrgb_locate` | none | `Option<String>` | Find `OpenRGB.exe`. |
| `openrgb_launch` | none | none | Start the OpenRGB server. |
| `list_effects` | none | `Vec<EffectMeta>` | Short catalog of the software effects. |
| `effect_catalog` | none | `Vec<EffectInfo>` | Full catalog: names, descriptions, color labels, default colors, animated flag, hardware mode names. |
| `start_effect` | `id`, `params` | `u32` | Start or replace an effect on the chosen devices. Returns the number of devices it drives. |
| `update_effect_params` | `params` | none | Change speed and brightness of the running effect without a restart (other changes restart it). |
| `list_compat_devices` | none | `Vec<DeviceId>` | Devices with compatibility mode on. |
| `set_compat_static` | `device`, `enabled` | none | Turn compatibility mode on or off for a device. |
| `stop_effect` | none | none | Stop the running effect and restore hardware devices. |
| `get_effect` | none | `Option<EffectRef>` | The running effect, if any. |
| `list_builtin_scenes` | none | `Vec<BuiltinScene>` | All 48 built-in scenes, including the four Reactive scenes. |
| `apply_builtin_scene` | `name` | `ApplyReport` | Apply a built-in scene. |
| `duplicate_builtin_scene` | `name`, `new_name` (optional), `params` (optional, tuned settings) | `ProfileMeta` | Save an editable copy of a built-in scene. |
| `list_scene_effects` | none | `Vec<(String, EffectRef)>` | Effect of each saved scene that has one. |
| `list_conflicts` | none | `Vec<Conflict>` | Cached visible conflicts. |
| `rescan_conflicts` | none | `Vec<Conflict>` | Force a conflict scan. |
| `get_conflict_settings` | none | `ConflictSettings` | Read conflict settings. |
| `set_conflict_settings` | `settings` | none | Save conflict settings and recompute yields. |
| `dismiss_conflict` | `app_id` | none | Hide a banner. |
| `list_excluded` | none | `Vec<DeviceId>` | Devices currently yielded. |
| `preview_close_conflicting_app` | `app_id` | close preview | Show what would be stopped. |
| `close_conflicting_app` | `app_id`, `include_services` | close result | Stop the application's processes and services. |
| `close_conflicting_app_elevated` | `app_id` | close result | Stop services that need administrator rights (Windows elevation prompt). |
| `setup_get` | none | `SetupState` | Read first-run setup state. |
| `setup_set` | `state` | none | Replace the user-editable setup state. |
| `setup_engine_probe` | none | `EngineProbe` | Where the lighting engine comes from and whether it answers. |
| `setup_start_engine` | `elevated` | `EngineProbe` | Start the OpenRGB server, optionally with administrator rights. |
| `pawnio_status` | none | `PawnioStatus` | Read-only PawnIO driver state. |
| `pawnio_install` | none | `PawnioStatus` | Install PawnIO with winget (UAC prompt). |
| `export_diagnostics` | `path` | `String` | Write the debug bundle (.zip): last 7 days of logs, `diagnostics.txt` (versions, PawnIO, OpenRGB, backends, devices without serials, conflicts) and the settings files. User names, profile paths and serial numbers are removed. |
| `setup_auto_size` | none | `AutoSizeReport` | Size every empty resizable zone now. |
| `setup_reapply` | `devices` | none | Write the known state to these devices again. |

### Events

| Event | Payload | Emitted when |
|---|---|---|
| `devices://changed` | `Vec<Device>` | The device list changes (debounced 250 ms). |
| `backend://status` | `{ backend, status }` | A backend status changes. |
| `device://availability` | `{ id, available }` | A device connects or disconnects. |
| `state://changed` | `{ id, state }` | A device state changes. |
| `profile://applied` | `{ name, report }` | A scene is applied. |
| `effect://changed` | `Option<EffectRef>` | An effect starts, is replaced, or stops. |
| `conflicts://changed` | `Vec<Conflict>` | The conflict list changes. |
| `setup://notice` | `String` | Setup automation did something the user should know (for example, a zone was sized or an app was closed). |

Types shared with the UI are exported from Rust into `src/lib/types.gen.ts`, `src/lib/conflicts.gen.ts`, `src/lib/effects.gen.ts`, and `src/lib/setup.gen.ts` by the Rust test suite (`npm run gen:types`, which runs the `export_*_bindings` tests). Do not edit these files by hand.

## Packaging and signing

- `scripts/make-cert.ps1` creates a self-signed code-signing certificate (CN=Adel Odeh (AO)) in `Cert:\CurrentUser\My`, valid for three years. It is not added to any trusted store. The public certificate is exported to the untracked `.signing` folder, and its thumbprint is saved to the untracked `scripts\.signing.local`.
- `scripts/fetch-openrgb.ps1` copies the OpenRGB program files (not the user's config, logs, or plugins, and not the uninstaller) into `src-tauri/resources/openrgb`. Its license texts are copied alongside. The binaries are not committed.
- Tauri calls `scripts/sign.ps1` for the executable and the installer (`bundle.windows.signCommand`). The hook uses the thumbprint from `CHROMA_CERT_THUMBPRINT` or `.signing.local`, and it adds a timestamp. If the timestamp server fails, it signs again without one. It skips files under an `openrgb` folder, which keep their original publisher.
- `scripts/build-release.ps1` runs the whole release: fetch OpenRGB, `npm ci`, `npm run tauri build` (a per-user NSIS installer, `installMode: currentUser`), then checks the signature of the executable and the OpenRGB copy inside the installer.
- Auto-update uses `tauri-plugin-updater` (`plugins.updater` in `tauri.conf.json`: public key, endpoint `https://github.com/aodeh86/ChromaNexus/releases/latest/download/latest.json`, Windows `installMode: passive`) and `tauri-plugin-process` for the restart. With `bundle.createUpdaterArtifacts`, the build signs the installer with the private key in `.signing/updater.key` (untracked; back it up, because a new key stops updates for installed copies) and writes `<installer>.sig`.
- `build-release.ps1` sets `TAURI_SIGNING_PRIVATE_KEY` from that file and writes `latest.json` (version, notes, `windows-x86_64` signature and URL) next to the installer. `publish-release.ps1 -NotesFile <file>` builds (or `-UseBuilt`) and creates the GitHub release `vX.Y.Z` with the installer and `latest.json`. GitHub turns spaces in asset names into dots, so the feed URL uses `Chroma.Nexus_X.Y.Z_x64-setup.exe`.
- In the app, `UpdatesStore` (`src/lib/stores/updates.svelte.ts`) checks 10 seconds after start when `auto_update` is on and the last check (`last_update_check`, Unix seconds) is over 24 hours old. A manual check lives in Settings > About. A found update shows `UpdateBanner`; install downloads with progress, runs the installer passively, and restarts. Silent checks never show errors.
- Third-party components and their licenses are listed in `THIRD_PARTY_NOTICES.md`.

## Source layout

```
src/                     Svelte 5 user interface
  components/            Views and controls (Devices, Lighting, Sync, Settings, SetupWizard, ...)
  lib/stores/            Reactive state (devices, scenes, effects, settings, conflicts, setup, status)
  lib/api.ts             Typed wrapper around Tauri commands
  lib/api.mock.ts        Simulated API for browser development
  lib/*.gen.ts           Type bindings exported from Rust (do not edit)
  theme/                 Design tokens and base styles
src-tauri/src/
  engine/                Engine actor, registry (deduplication), render, effect ticker (fx.rs)
  backend/               Backend trait and mock backend
  backends/              OpenRGB, Dynamic Lighting, and NZXT (HID) implementations
  effects/               Software effects, parameters, runner, built-in and reactive scenes, audio capture
  conflicts/             Detection, yield rules, close logic, known application list
  setup.rs               First-run setup state and automation
  storage/               Settings, scenes, zone sizes, paths
  commands.rs            Tauri command handlers
  tray.rs                Tray menu
  model.rs               Shared data model
src-tauri/tests/         Integration tests
scripts/                 Build, signing, OpenRGB fetch, and test scripts
```

## Testing

See [TESTING.md](../TESTING.md) for the automated suite (`scripts\test-all.ps1`) and the manual hardware checklist.
