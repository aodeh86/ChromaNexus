# Dynamic Lighting backend notes

Author: Adel Odeh (AO).

## Findings: foreground vs ambient control for an unpackaged app

Source: Microsoft Learn, "Dynamic lighting" (LampArray), plus live check on this PC (Windows 11 build 26300).

- Windows hands a LampArray to the foreground app by default (Windows 10 1809+).
  `LampArray.IsAvailable` is true only while we hold control. `AvailabilityChanged`
  fires when control is gained or lost (user alt-tabs away, another app takes over).
- Background ("ambient") control exists on Windows 11 (build 23466+). The system only
  accepts ambient clients that run **with package identity** and declare the
  `com.microsoft.windows.lighting` AppExtension. The user then ranks such apps in
  Settings > Personalization > Dynamic lighting > Background light control.
- A plain unpackaged Win32 exe (how Chroma Nexus ships today) has no package identity, so it
  cannot register as an ambient controller. Result: Chroma Nexus can drive LampArray devices
  only while its window is the foreground app. Once hidden to tray, `IsAvailable` goes false.
  Unless the user turns off "Compatible apps in the foreground always control lighting", which
  lets any app control devices from the background.
- Options to get real background control: (1) sparse MSIX package with external location
  (adds identity, keeps the exe unpackaged) plus the AppExtension and a side-by-side
  manifest; (2) full MSIX; (3) user disables the foreground-priority toggle.
- The settings toggle "Use Dynamic Lighting on my devices" off puts devices in autonomous
  (firmware) mode; they are still enumerated but writes have no visible effect.

## Backend behaviour

- Detection: `ApiInformation::IsTypePresent("Windows.Devices.Lights.LampArray")` and
  Windows build >= 22000, else status `Disabled` (Windows 10 and older).
- One dedicated MTA thread (`dynlight-mta`) owns every WinRT object. It blocks on a channel,
  so idle cost is zero. `DeviceWatcher` handlers only enqueue messages.
- Status mapping once enumeration completes:
  - no arrays: `Unavailable` + `EnableDynamicLighting`
  - arrays but none controllable now: `Unavailable` + `MakeAmbientController`
    (devices stay listed with `available = false`; writes return an error)
  - otherwise `Connected`.
- Per-device `AvailabilityChanged` emits `BackendEvent::Availability`.
- Zones are built from `LampPurposes` (Control = "Keys", Illumination, Accent, Branding,
  Status, Presentation, Other); a single group becomes one zone "All".
  `Led.index` is the lamp index, `Led.pos` the lamp position in meters.
- Writes: `SetColor` (whole device), `SetSingleColorForIndices` (zone), `SetColorsForIndices`
  (per LED / frames). Brightness: `BrightnessLevel` (0.0..1.0 from percent).
- No hardware modes: `set_mode` returns `Unsupported`.
- Stable key = device interface id. `hw.hid_path` carries the same id for dedupe.
