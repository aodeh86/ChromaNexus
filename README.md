# Chroma Nexus

**Hardware-agnostic RGB control for Windows. One light-weight window for motherboards, memory, fans, strips, keyboards, and mice.**

![Chroma Nexus Lighting page with category tabs and the live editor](docs/screenshots/lighting.jpg)

## Highlights

- **Automatic discovery.** Finds devices through OpenRGB, Windows Dynamic Lighting, and the native NZXT driver. A device seen by more than one source is listed once.
- **Broad hardware support.** Controls OpenRGB-supported motherboards, RAM, graphics cards, fans, fan hubs, LED controllers, and peripherals. Windows Dynamic Lighting devices are supported on Windows 11. The NZXT Function Elite MiniTKL keyboard is supported natively, for its keys and its perimeter light.
- **First-run setup wizard.** Starts the lighting engine, closes conflicting apps (with your choice), sizes fan and strip channels, runs a light test, and helps you pick a starting color.
- **Lighting page.** Category tabs (Favourites, FPS / Battle, Racing, Cyber, Ambient, Nature, Focus, Night, Party, Reactive, My Scenes) with 96 built-in scenes. Click a scene to apply it at once.
- **28 software effects and 13 audio-reactive scenes.** Effects can run on all devices or on chosen ones. Devices with a matching hardware mode can run the effect themselves, with no CPU cost.
- **Live editing.** Colors, speed, and brightness apply as you change them. Save any look as a named scene.
- **Compatibility mode.** For devices that ignore per-LED colors, effects are sent as one solid color per frame so the device still responds.
- **Conflict detection.** Recognizes 32 known RGB control applications and Windows Dynamic Lighting. Pauses writes to affected devices, and can close a conflicting app safely after you confirm.
- **LED zone setup.** Sizes fan and strip channels automatically. A zone wizard handles fans that do not line up.
- **Tray and startup.** Closing the window hides the app to the system tray. You can start with Windows, and start minimized.
- **Low resource use.** No polling while idle. The window is released from memory a minute after it is hidden.

## Screenshots

| Devices | Sync |
|---|---|
| ![Devices page](docs/screenshots/devices.jpg) | ![Sync page](docs/screenshots/sync.jpg) |

| Settings | Reactive scenes |
|---|---|
| ![Settings page](docs/screenshots/settings.jpg) | ![Reactive scenes](design/screens/12-lighting-reactive.jpg) |

| Setup wizard | Conflict banner |
|---|---|
| ![Setup wizard](design/screens/6-wizard.jpg) | ![Conflict banner](design/screens/5-conflict.jpg) |

## Install

1. Download `Chroma Nexus_<version>_x64-setup.exe` from the [Releases page](https://github.com/aodeh86/ChromaNexus/releases).
2. Run the installer. Windows SmartScreen may show **"Windows protected your PC"**, because the app is signed with a self-signed certificate rather than a commercial one. Click **More info**, then **Run anyway**.
3. The installer is per-user and does not require administrator rights. OpenRGB is included, so there is nothing else to install.
4. Versions from 0.1.2 update themselves: the app checks for a new release shortly after start and offers it in a small prompt (turn it off in Settings > About). If you have 0.1.1 or older, install 0.1.2 manually once.

**Smart App Control.** On Windows 11, Smart App Control blocks self-signed apps, and it offers no **Run anyway** option. You can check it in **Settings > Privacy & security > Windows Security > App & browser control**. Turning it off cannot be undone without reinstalling Windows.

**Requirements**

- Windows 10 or Windows 11, 64-bit.
- Windows Dynamic Lighting support requires Windows 11.
- Motherboard and memory lighting may ask for administrator access once. See [Setup wizard](docs/USER_GUIDE.md#setup-wizard).

## Quick start

1. **Follow the setup wizard.** It opens on first launch and has five steps:
   - **Lighting engine.** Starts the bundled OpenRGB quietly in the background. Optionally allow administrator access once for motherboard and memory lighting.
   - **Other RGB apps.** Lists running RGB apps. For each one, choose **Close** or **Keep**.
   - **Find devices.** Detects devices and sizes empty fan and strip channels automatically.
   - **Light test.** Lights each device in turn. If something stays dark, a guided fix finds its channel.
   - **Pick your look.** Choose a starting color for all devices.

   Choose **Skip for now** to leave the wizard. It opens again at the next start until setup is complete. You can run it again from **Settings > Run setup again**.
2. **Devices.** Select a device to set its color, brightness, zones, and hardware modes. Set a color for one zone, one device, or all devices. Compatibility mode is available for devices that stay dark during effects.
3. **Lighting.** Click a scene to apply it. To build your own look, pick an animation in the editor on the right, then adjust colors, speed, and brightness. Choose **Save as scene** to keep it. Use **...** on a saved scene to rename, export, set it for startup, or delete it. Import loads a scene from a `.json` file.
4. **Sync.** Select any set of devices and apply one color and brightness to all of them at once.
5. **Settings.** Set startup behavior, memory saver, the OpenRGB server, backend priority, and conflict rules.
6. **Zone setup for fans and strips.** If a fan does not light as one block, select its zone and choose **Set up LEDs**. Enter the LEDs per fan and the fan count. See [Zone setup wizard](docs/USER_GUIDE.md#zone-setup-wizard).
7. **Conflicts.** If another RGB app is running, a banner on the Devices page names it and the devices it affects. Choose **Yield devices**, **Close**, **Ignore**, or **Dismiss**. See [Conflicts](docs/USER_GUIDE.md#conflicts).

**Notes for specific hardware**

- **SteelSeries GG.** Closing GG also stops audio routed through Sonar until GG starts again. The app is marked with a warning, and it is kept unless you choose Close.
- **NZXT Function Elite MiniTKL.** Close NZXT CAM while Chroma Nexus controls the keyboard. Keys and perimeter each take one color, plus keyboard brightness. Effects do not animate on the keyboard, which keeps the scene's main color. Changes are paced to at most one per second, because the keyboard stores colors in its own memory.
- **Reactive scenes.** Listens to your PC's sound output only while a Reactive scene is on. Nothing is recorded.
- **Game-reactive scenes.** Nine of the Reactive scenes are tuned for games: gunshot flashes, explosion shockwaves, an engine rev counter, jump-scare flashes, and sparkles that follow the treble. Every flash is limited to three a second.

## Built-in scenes

Chroma Nexus includes 96 built-in scenes. Built-in scenes are read-only. To change one, duplicate it from the editor and save the copy under a new name.

| Category | Scenes |
|---|---|
| FPS / Battle | Flashbang, Low HP, Team Red vs Blue, Killstreak, Night Ops, Tactical, Sniper Scope, Battle Royale Storm, Horror, Night Vision |
| Racing | Tachometer, Nitro, Pit Lane, Checkered Flag, Neon Underglow, Brake Lights, Rally Dawn, Drift Night |
| Cyber | Neon Tokyo, Synth Sunset, Toxic, Cyber Lime, Glitch, Hyperspace, Matrix Rain, Synthwave, Hologram, Space Sim, Mech Pilot |
| Ambient | Lava Lamp, Ocean Waves, Candle, Sunset Fade, Arctic, Midnight, Stealth, MOBA Blue Side, MOBA Red Side |
| Nature | Lightning Storm, Aurora, Inferno, Rain, Starfield, Forest, Ember, Ocean, Fantasy RPG, Poison Swamp |
| Focus | Deep Work, Calm Focus, Bias Light, Reading, Stream Safe, Meeting |
| Night | Night Shift, Wind Down, Moonlight, Campfire, Red Night |
| Party | Strobe, Fireworks, Police Siren, Rainbow Wave, Disco, Color Bounce, Spectrum, Lo-fi Chill |
| Reactive | Beat Pulse, Spectrum Bars, Bass Drop, VU Meter, Gunfire, Tactical Fire, Storm Blast, War Zone, Engine Rev, Jump Scare, Spellcast, Warp Drive, Rhythm Game |

**Software effects.** Neon, Neon Pulse, Breathing, Color Cycle, Rainbow Wave, Comet, Fire, Aurora, Gradient, Heartbeat, Strobe, Scanner, Police Siren, Lightning, Rain, Plasma, Lava Lamp, Waves, Twinkle, Meteor, Ripple, Tachometer, Radar, Glitch, Candle, Fireworks, Team Split, and Flashbang.

## Troubleshooting

**A device is not detected.**
Check that the device is listed in OpenRGB, or that Windows Dynamic Lighting is on for it. Use **Rescan devices** in Settings. For OpenRGB devices, Chroma Nexus starts OpenRGB automatically if it is not running. If the Devices page shows a setup guide, choose **Find on this PC** or **Get OpenRGB**.

**Some LEDs on a fan or strip stay dark, or only part of a fan lights.**
The channel size does not match your hardware. Select the zone, choose **Set up LEDs**, and set the LEDs per fan and the fan count. Choose the highest count that lights every fan fully. See [Zone setup wizard](docs/USER_GUIDE.md#zone-setup-wizard).

**A device ignores effects, or stays dark during animations.**
Turn on **Compatibility mode** for that device in its detail panel. The device then receives one solid color per frame.

**Colors keep reverting to another app's colors.**
Another RGB app is running and writing to the same device. Check the conflict banner. Choose **Yield devices** to let Chroma Nexus pause writes, or **Close** to stop the app.

**A vendor app keeps coming back after I uninstall it.**
MSI, ASUS and Gigabyte boards can have a BIOS option that reinstalls the vendor app (MSI Center, Armoury Crate, Gigabyte Control Center) at every boot through the Windows Platform Binary Table. In the BIOS, disable "MSI Driver Utility Installer" (Settings > Advanced > Windows OS Configuration, or Advanced mode with F7), "Download & Install ARMOURY CRATE app" (Advanced > Onboard Devices Configuration, or the Tool menu), or "Gigabyte Utilities Downloader Configuration" (Settings > IO Ports or Miscellaneous). Restart, press Del, set the option to Disabled, then press F10 to save. Also set Windows Start > "Change device installation settings" to No, then uninstall the app again. The conflict banner shows this guidance when it applies.

**The app is blocked on startup.**
Smart App Control is on. See [Install](#install). Turning it off cannot be undone without reinstalling Windows.

**The NZXT keyboard does not change color.**
NZXT CAM is open and blocks the keyboard. Close it, or choose **Yield devices** on the conflict banner. The keyboard may take up to a second to show a change.

**Dynamic Lighting devices stop changing when I switch apps.**
An unpackaged desktop app can control Dynamic Lighting devices only while its window is in the foreground. Keep the Chroma Nexus window in front, or turn on "Compatible apps in the foreground always control lighting" in Windows settings.

For logs, see `%APPDATA%\com.adelodeh.chromanexus\logs`. Include the latest log file when you report a problem.

## Build from source

**Requirements**

- Node.js 20 or later
- Rust (stable toolchain, installed with [rustup](https://rustup.rs))
- Microsoft C++ Build Tools with the MSVC toolchain (the "Desktop development with C++" workload)

**Steps**

```powershell
npm install
npm run tauri dev                     # run in development mode
npm run tauri dev -- -- --mock        # run with simulated devices, no hardware needed
npm run tauri build                   # build the installer and executable
```

**Tests**

```powershell
scripts\test-all.ps1                  # format, lint, and unit tests (Rust and UI)
```

See [TESTING.md](TESTING.md) for the test suite and the manual hardware checklist.

**Release builds (maintainers)**

```powershell
powershell -ExecutionPolicy Bypass -File scripts\make-cert.ps1       # optional, once: self-signed code-signing certificate
powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1   # copy OpenRGB, build, sign, and verify
```

- `scripts\fetch-openrgb.ps1` copies an installed OpenRGB into the build. Binaries are not committed to the repository.
- `scripts\make-cert.ps1` creates the optional self-signed certificate. It is not added to any trusted store.
- `scripts\sign.ps1` is the signing hook used for the executable and installer. Signing needs the Windows SDK (`signtool.exe`), for example `winget install Microsoft.WindowsSDK.10.0.26100`.

## Architecture

Chroma Nexus is a [Tauri](https://tauri.app) application with a Rust core and a Svelte 5 interface.

- **Engine.** A single actor owns all device state. Writes are coalesced, so only the newest value for each device is sent. The software effect ticker runs only while an animated effect is active.
- **Backends.** OpenRGB (over its SDK server), Windows Dynamic Lighting (`LampArray`), and the NZXT keyboard (raw HID). Each backend reports changes as events. Nothing polls.
- **Conflicts.** Detects known apps by process and service name. Closing an app stops only the processes and services listed for it in the known-app list.
- **Storage.** Settings, scenes, and zone sizes are stored as JSON in the app config folder. Writes are atomic.

```
src/              Svelte 5 interface (components, stores, API layer)
src-tauri/src/    Rust core
  engine/         Engine actor, device registry, rendering, effect ticker
  effects/        Software effects, effect parameters, built-in scenes
  backends/       OpenRGB, Windows Dynamic Lighting, and NZXT (HID)
  conflicts/      Conflict detection, known-app list, close logic
  setup.rs        First-run setup and background automation
  storage/        Settings and scene persistence
design/           Screenshots and design mockups
docs/             Architecture and user guide
scripts/          Build, signing, OpenRGB fetch, and test scripts
```

- [Architecture](docs/ARCHITECTURE.md): design, rules for resource use, and the command and event API.
- [User guide](docs/USER_GUIDE.md): a guide to each page.
- [Testing](TESTING.md): the automated suite and the hardware checklist.

## Roadmap

- **Trusted code signing.** Signed releases that pass Smart App Control.
- **More native drivers.** Direct support for more devices, without OpenRGB.
- **Per-key keyboard color.** Per-key control for the NZXT Function Elite MiniTKL.
- **Game integrations.** Lighting support for specific games.

## Credits

Created by Adel Odeh (AO).

Third-party software, including the bundled OpenRGB (GPL-2.0) and bundled fonts (SIL Open Font License), is listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). OpenRGB is bundled unmodified. Its source is available at [gitlab.com/CalcProgrammer1/OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB).

## License

Released under the [MIT License](LICENSE). Copyright © 2026 Adel Odeh (AO).

Bundled third-party components keep their own licenses (OpenRGB is GPL-2.0, fonts are OFL); see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
