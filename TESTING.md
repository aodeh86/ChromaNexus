# Testing Chroma Nexus

Author: Adel Odeh (AO)

## Automated

`scripts\test-all.ps1` runs, in order, and stops at the first failure:
`cargo fmt --check`, `cargo clippy --all-targets -D warnings`, `cargo test`, `npm run check`, `npm run test`.

Run the UI against simulated devices: `npm run tauri dev -- -- --mock`.

## Manual hardware checklist

Run on a machine with real devices, with and without OpenRGB installed.

1. First launch without OpenRGB: Devices page shows the setup guide; "Install OpenRGB" opens openrgb.org.
2. With OpenRGB installed but closed: the app starts the SDK server on its own (no window); devices appear.
3. If OpenRGB is already running with its server, the app connects and never closes it.
4. Set a color on All, on one device, and on one zone: only the target changes.
5. Drag the color ring quickly: lights follow smoothly, no lag after release.
6. Brightness slider: 0 turns lights off, 100 restores the color. Check one device with hardware brightness (if any).
7. Pick a hardware mode (Breathing, Wave): it runs; then set a color: the device returns to a static color.
8. Device in an Off mode: setting a color turns it on.
9. Save a profile, change colors, apply the profile: colors return. Rename, export, import, delete.
10. Unplug a USB device: it is marked unavailable; replug: it returns and gets its saved color.
11. Quit OpenRGB while the app runs: status turns Unavailable; restart OpenRGB: it reconnects and re-applies colors.
12. Dynamic Lighting (Windows 11): enable it in Settings > Personalization > Dynamic Lighting; compatible devices show up. Unpackaged apps need to be the ambient controller (hint is shown otherwise).
13. A device seen by both backends appears once, with the other backend noted.
14. Start a vendor app that conflicts (iCUE, Armoury Crate, ...): a banner appears within 30 s while the window is open, and the affected devices stop receiving writes. Close the app: devices resume.
15. Close the window: it hides to the tray. After 60 s the webview is destroyed (Task Manager: memory drops); tray left click brings it back.
16. Tray: Show, Scenes (apply), All off, Quit. Starting a second copy focuses the first.
17. Settings: "Start with Windows" adds/removes the Run entry; with "Start minimized" the app starts in the tray only.
18. Reboot with "Apply last profile on boot": lights come up in the saved colors.
19. Idle check: window hidden, no conflicts: CPU 0 % and under 25 MB in Task Manager.
20. Logs are in `%APPDATA%\com.adelodeh.chromanexus\logs`.
