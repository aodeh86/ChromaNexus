# Third-party notices

Chroma Nexus is copyright (c) 2026 Adel Odeh. It includes or depends on the open-source software below.

## OpenRGB (bundled, GPL-2.0)

The installer bundles an unmodified copy of **OpenRGB 1.1.0** in the `openrgb` folder next to the app. Chroma Nexus starts it as a separate process and talks to it over its network SDK protocol.

- License: GNU General Public License v2.0. Full text: `COPYING-GPL-2.0.txt` in the `openrgb` folder (also `resources/licenses/OpenRGB-COPYING-GPL-2.0.txt` in the repository).
- Source code: https://gitlab.com/CalcProgrammer1/OpenRGB (release 1.1.0; releases at https://gitlab.com/CalcProgrammer1/OpenRGB/-/releases). Source offer: `SOURCE-OFFER.txt`.
- Bundled libraries inside that folder keep their own licenses: Qt 6 (LGPL-3.0), libusb (LGPL-2.1), hidapi (BSD / GPL / public domain), PawnIO library.

## Fonts (SIL Open Font License 1.1)

Bundled locally in `src/theme/fonts/`. The OFL 1.1 permits bundling and redistribution with software; the fonts are not sold on their own.

- **Inter**: Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter). Licence text: `LICENSE-Inter.txt`.
- **Doto**: Copyright 2024 The Doto Project Authors (https://github.com/oliverlalan/Doto). Licence text: `LICENSE-Doto.txt`.
- **JetBrains Mono**: Copyright 2020 The JetBrains Mono Project Authors (https://github.com/JetBrains/JetBrainsMono). SIL Open Font License 1.1, https://openfontlicense.org.

## Rust crates (permissive)

| Crate | License |
|---|---|
| tauri, tauri-build, tauri-plugin-autostart, -single-instance, -window-state, -opener, -dialog | MIT OR Apache-2.0 |
| tokio | MIT |
| serde, serde_json | MIT OR Apache-2.0 |
| thiserror | MIT OR Apache-2.0 |
| async-trait | MIT OR Apache-2.0 |
| tracing, tracing-subscriber, tracing-appender | MIT |
| ts-rs | MIT |
| windows (windows-rs) | MIT OR Apache-2.0 |
| winreg | MIT |

Transitive crates are under MIT, Apache-2.0, BSD, ISC, MPL-2.0 or similar licenses. Run `cargo license` (or `cargo about`) in `src-tauri/` for the complete list.

## npm packages

| Package | License |
|---|---|
| svelte, vite, @sveltejs/vite-plugin-svelte | MIT |
| @tauri-apps/api, @tauri-apps/cli, @tauri-apps/plugin-* | MIT OR Apache-2.0 |
| typescript | Apache-2.0 |
| svelte-check, @tsconfig/svelte | MIT |

Transitive packages are under MIT, Apache-2.0, BSD, ISC or similar licenses. Run `npx license-checker` for the complete list.

## Windows

Windows, WebView2 and the Dynamic Lighting APIs are Microsoft components used through documented public APIs and are not redistributed, except that the installer can download the WebView2 runtime when it is missing.
