# Chroma Nexus User Guide

This guide explains each page of Chroma Nexus. For installation and an overview, see the [README](../README.md).

The navigation bar on the left has four pages: **Devices**, **Lighting**, **Sync**, and **Settings**. The number next to Devices shows how many devices are present, and the number next to Lighting shows how many scenes are saved. Lighting shows **ON** while an effect is running.

## Setup wizard

The setup wizard opens the first time you start Chroma Nexus. It prepares the lighting engine and your devices in five steps. The steps are listed on the left side of the wizard, and you can return to any step you have already reached.

1. **Lighting engine.** Chroma Nexus drives your lights through OpenRGB, a free open-source driver layer. A copy of OpenRGB is included, and it starts quietly in the background. If OpenRGB is already running, or a copy is installed on this PC, the wizard uses that one. If no copy is found, choose **Install OpenRGB** to open openrgb.org, install it, then choose **Check again**.
   - **Motherboard and memory lighting** (shown when this option is available). These parts need administrator access once. Choose **Allow access to motherboard & memory lighting**, and Windows asks for your permission. The choice is remembered. Skipping it keeps your fans, strips, mouse and keyboard working.
2. **Other RGB apps.** Lists RGB apps that are running and fighting over your devices, such as vendor utilities from motherboard or device makers. For each app, choose **Close** or **Keep**. Apps that would break something else, such as audio routing, are kept unless you choose Close. Choose **Close selected** to close the apps you picked now.
   - **Always close these on startup.** When you turn this on, the apps you closed are closed again whenever they return. Apps with warnings are included only if you chose Close for them.
   - Apps that cannot be closed from Chroma Nexus are marked **Kept**.
3. **Find devices.** Lists the devices Chroma Nexus found, with their channels and LED counts. Fans and strips on a hub report no lights until they are sized, so Chroma Nexus sets each empty channel to its maximum automatically (up to 120 LEDs). Extra lights that do not exist are harmless. Choose **Scan again** to search once more.
4. **Light test.** Lights each device in turn, one at a time, so you can see that everything responds. Answer the question on screen:
   - **Yes, all lit** continues to the next step.
   - **Something's dark** starts a guided fix. Pick the device that is dark, and Chroma Nexus lights its channels one at a time. When you see the channel that is lit, the wizard offers **Send again**, **Set channel size**, or **Done**. Use **Set channel size** when only part of a channel glows.
5. **Pick your look.** Choose a starting color, applied to all your devices now. Choose **Open Lighting** to go to the Lighting page, or **Finish** to close the wizard.

Choose **Skip for now** in the left panel to leave the wizard without finishing. Finished steps still apply. The wizard opens again at the next start until setup is complete.

**Run setup again.** To run the whole wizard again, open **Settings**, then choose **Run setup again** in the Setup section.

## Devices

![Devices page](../design/screens/1-devices.jpg)

The Devices page shows the active scene at the top, with the number of devices, LEDs, and the current sync state (Synced, Partial, or Offline).

Below it:

- **Conflict banner.** Appears when other RGB software is running. See [Conflicts](#conflicts).
- **Device list.** One row per device, with a strip of dots that shows its LEDs and its status. Unavailable devices are marked as such. A device paused by another app is marked **Paused**.

Select a device to open its detail panel:

- **Color.** Use the color ring to pick a color for the whole device. Drag to change it live.
- **Brightness.** The slider scales the brightness. 0 turns the lights off. 100 restores the color.
- **Zones.** Each zone (for example, one fan or one strip) can have its own color. Select a zone to change only that zone.
- **Hardware modes.** The mode control lists the effects built into the device, such as Static, Breathing, or Wave. When a mode has a speed setting, a slider appears. Choosing a color returns the device to a static color.
- **Compatibility mode (single color effects).** Turn this on for a device that stays dark during effects, such as some mice that ignore per-LED color. The device then receives one solid color per frame, the average color of the effect, instead of per-light colors. The setting is saved for that device.
- **Set up LEDs.** Available for zones that can be resized. Opens the [Zone setup wizard](#zone-setup-wizard).

A solid color on an OpenRGB device uses the device's hardware **Static** mode when it has one. Some devices, such as certain mice, ignore the other color modes. The first time an individual LED is set, Chroma Nexus briefly switches through Static so the device really changes mode.

### NZXT Function Elite MiniTKL keyboard

The NZXT keyboard is supported directly, without OpenRGB. It has two zones, **Keys** and **Perimeter** (the edge light). Its detail panel offers:

- **Color.** One static color for each zone.
- **Brightness.** The keyboard's own brightness.

The keyboard does not draw effects frame by frame (it saves every write), and per-key colors are not supported yet. While a scene runs on your other devices, the keyboard plays a matching built-in animation (wave, color cycle or two-color flow) when it has one, otherwise it holds the scene's main color. Changing the speed updates the animation at most every two seconds.

The keyboard stores each color in its own memory, so Chroma Nexus sends a change to it at most once per second for each setting, and it skips a value that has not changed. A color or brightness change may therefore take a moment to appear. NZXT CAM must be closed while Chroma Nexus controls the keyboard. See [Conflicts](#conflicts).

## Lighting

![Lighting page](../design/screens/10-lighting.jpg)

The Lighting page holds your scenes and the live editor. A scene is a saved look: a set of colors, brightness, and modes for your devices, which can also include an effect.

The page has three parts:

- **Category tabs** across the top: Favourites, FPS / Battle, Racing, Cyber, Ambient, Nature, Focus, Night, Party, Reactive, and My Scenes. Each tab shows how many scenes it holds. The page reopens on the tab you used last.
- **Scene grid** below the tabs. It lists the scenes of the selected tab. Click a tile to apply the scene at once. The tile that is running shows **Live**.
- **Live editor** pinned on the right. It shows the look that is running, and lets you change it.

At the top right of the page, the **Lights on / off** switch turns the lighting effect on or off.

### Built-in scenes

Chroma Nexus includes 96 built-in scenes, sorted into the category tabs. They are read-only. To change one, adjust it in the editor, then choose **Save as my scene** to keep your copy under a new name.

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

Each tile shows a short description of its look. The Reactive scenes follow the sound your PC plays. See **Reactive scenes** below.

### Favourites

Hover a tile and choose the star to add the scene to the **Favourites** tab, the first tab. This works for built-in scenes and for your own. The star stays visible on a starred tile. Choose it again to remove the scene. Until you star one, the tab shows a hint. Favourites are stored in `favorites.json` in the app config folder. If you rename or delete one of your scenes, its star no longer shows.

### My Scenes

Your saved scenes appear on the My Scenes tab. A tile shows its effect name when the scene has one, and the number of devices it covers otherwise.

Each of your scenes has a **...** menu with these actions:

- **Rename.**
- **Use at startup.** Tags the scene **Startup**, and Chroma Nexus applies it when your devices appear after you start the application. The option "Apply last scene on boot" in Settings controls whether this happens.
- **Export.** Saves the scene to a `.json` file, to share it or back it up.
- **Delete.** Choose **Delete**, then **Confirm delete**. The scene is removed.

Choose **Import** at the top of the My Scenes tab to load a scene from a `.json` file. If the file picker is not available, the page asks for the file path instead.

### Live editor

The editor on the right shows the look that is running. The heading reads **Live now** when a look runs, and **Nothing running** when none does. Everything you change in the editor applies to the devices as you change it. You do not need to press a button first.

- **Animation.** Choose the look type from the chips. They are grouped by category and include all 28 software effects and **Solid color**. Changing the type keeps your colors where the new type uses them. See [Effects](#effects).
- **Colors.** The color ring and preset dots set the color. Looks with more than one color show one slot for each color (for example, Head and Tail for Comet). Choose a slot, then pick its color. **Solid color** sets one color for the whole device.
- **Gradient.** Blends two colors across the LEDs. It does not move, so it has no speed or frame rate setting.
- **Speed.** Shown for looks that move. Slow to Fast.
- **Brightness.** Scales the whole look. 0 turns it off.
- **Advanced.** Opens the less common settings:
  - **Devices.** **All devices** runs the look on every device. **Choose** lets you pick the devices from a list. The line under the list shows which devices are selected. The NZXT keyboard is listed but cannot be chosen, because it does not run effects.
  - **Use hardware mode (zero CPU).** Shown when at least one selected device has a matching hardware mode. Those devices run the mode themselves, so the computer does no work for them. The other devices stay in software. Turning this on hides the frame rate control.
  - **Frame rate.** 15 or 30 frames per second, for looks that move. A lower rate uses less CPU than 30.

### Saving

- **Save as my scene.** Type a name in the field and choose **Save as my scene**. The current look is stored. If the name already exists, the button reads **Replace**, and saving updates that scene.
- **Save changes.** When you edit one of your own scenes, **Save changes** appears. Choose it to store the edits in that scene.
- **Built-in scenes.** A built-in scene is changed in the editor like any other, but it cannot be saved in place. The name field asks for a name for your copy, and **Save as my scene** stores an editable copy of the built-in scene.

### On / Off switch

The switch at the top right of the Lighting page turns the lighting effect on or off.

- **Off** stops the effect and sets brightness to 0 on every device, including keyboards that keep their own color.
- **On** sets brightness back to 100 and starts the last look you used. If there is none, it starts the first built-in scene.

The **All off** tray command also turns every device off and ends the running effect.

### Reactive scenes

The 13 Reactive scenes follow the sound your PC plays. Four follow music in general (Beat Pulse, Spectrum Bars, Bass Drop, and VU Meter), and nine are tuned for games (see **Game-reactive scenes** below). Chroma Nexus listens to the sound output chosen under **Settings > Audio source** (see below) only while a Reactive scene is on. It turns the sound into a few numbers, such as level and beats, and discards the audio at once. Nothing is recorded, stored, or sent anywhere. Listening stops when the scene is turned off or replaced by a look that is not reactive.

#### Game-reactive scenes

Nine Reactive scenes listen for particular game sounds instead of the beat:

| Scene | What it reacts to |
|---|---|
| Gunfire, Tactical Fire | Gunshots and other sharp cracks flash the lights for a split second. Voices, footsteps, and quiet clicks are ignored. Tactical Fire is amber on grey and dimmer. |
| Storm Blast, War Zone | Loud, deep explosions send a ring of light outward along each device. Steady heavy bass adds a low glow. |
| Engine Rev | A rev counter follows the pitch of an engine, from green through yellow to red. At the top it flashes red. |
| Jump Scare | A dim, slow breathing glow. A sudden loud sound after quiet flashes red, then fades over about a second. |
| Spellcast, Warp Drive | Sparkles get busier with high-pitched sound. Deep bass swells a soft glow underneath. |
| Rhythm Game | Fast flashes on every beat. |

These scenes work best when the game's sound is on its own output. Pick that output under **Settings > Audio source**. Flashes are limited to three a second. Raising the speed setting above normal has no effect on these scenes (except Rhythm Game), so the limit always holds. When there is no sound, each scene shows a dim glow and never goes dark.

#### Audio source

Reactive scenes listen to one sound output. Choose it in **Settings > Audio source**:

- **Auto (Sonar Gaming if present)** is the default. It uses the "SteelSeries Sonar - Gaming" output when it exists, and the Windows default output when it does not.
- **Windows default** always follows the output set in Windows.
- Any other entry is a specific sound output. If it is unplugged or disabled, Chroma Nexus falls back to the Auto rule.

If you use SteelSeries Sonar, games play into the Sonar Gaming output, not the Windows default, so Auto picks it for you. A thin bar under the list shows the live level while the Settings page is open, so you can confirm the right output is being heard. Changing the choice takes effect within a moment, even while a Reactive scene is running.

### Effects

Effects are animations that Chroma Nexus draws and sends to your devices while they run. There are 28 software effects. The nine core effects are described in the table below, and the others are listed after it.

| Effect | What it does | Colors | Hardware mode used |
|---|---|---|---|
| Neon | A steady, saturated glow with a slow, subtle shimmer | Glow | none |
| Neon Pulse | Breathes between two neon colors | Color A, Color B | Breathing, where available |
| Breathing | One color fading softly in and out | Color | Breathing, where available |
| Color Cycle | Every light rotates through the whole spectrum together | none | Spectrum Cycle, where available |
| Rainbow Wave | A rainbow flowing across each device, continuous across its zones | none | Rainbow Wave, where available |
| Comet | A bright head with a fading tail chasing along every strip and fan | Head, Tail | Comet or Chase, where available |
| Fire | Warm flickering embers | Ember, Flame tip | Fire, where available |
| Aurora | Slowly drifting greens, teals and purples | Color 1, Color 2, Color 3 | none |
| Gradient | Two colors blended across the LEDs. No motion, no CPU | Start, End | none |

**Solid color** is the Gradient effect with one color, and it uses the device's hardware Static mode where available.

**Other effects.** Heartbeat, Strobe, Scanner, Police Siren, Lightning, Rain, Plasma, Lava Lamp, Waves, Twinkle, Meteor, Ripple, Tachometer, Radar, Glitch, Candle, Fireworks, Team Split, and Flashbang. Each one is an animation chip in the editor.

### Efficiency

Effects are designed to use no CPU when they are not running:

- The effect engine runs only while a software effect is active. A static look sends one frame and stops. When no effect runs, nothing is drawn.
- Frames are sent only when a device's colors change.
- A device running a hardware mode needs no frames at all.
- A reactive scene opens sound capture only while it is on.

## Sync

![Sync page](../design/screens/3-sync.jpg)

Sync applies one color and brightness to several devices at once.

1. Select the devices in the list. Use **Select all** to pick every device, or select none to clear.
2. Pick a color and brightness in the side panel.
3. Choose **Apply to selected** for the checked devices, or **Apply to all** for every device.

## Settings

![Settings page](../design/screens/4-settings.jpg)

**General**

- **Start minimized.** The application starts in the tray, without opening the window.
- **Start with Windows.** Starts Chroma Nexus when you sign in.
- **Apply last scene on boot.** Restores the startup scene when your devices appear.
- **Memory saver.** Releases the window from memory one minute after it is hidden to the tray. Lighting keeps running. The window reopens when you select it from the tray.

**Setup**

- **Run setup again.** Opens the [setup wizard](#setup-wizard) from the first step.
- **Always closed on startup.** Shown when you have chosen apps to close automatically. Choose **Remove** next to an app to stop closing it.

**OpenRGB**

- **Status.** Shows whether the OpenRGB server is connected.
- **Server.** The host and port of the OpenRGB SDK server. The defaults (127.0.0.1 and 6742) work for most setups.
- **OpenRGB.exe.** Leave it empty to search the standard install locations. Use **Locate** to search again, or **Browse** to choose the file.
- **Launch automatically.** Starts OpenRGB in the background when its server is not running. **Launch OpenRGB** starts it now, and **Rescan devices** searches for devices again.

If OpenRGB is not installed, this section shows a setup guide with **Get OpenRGB** (opens openrgb.org), **Find on this PC**, and **Browse for OpenRGB.exe**. Install it with `winget install OpenRGB.OpenRGB`, then choose **Find on this PC**. The NZXT keyboard does not need OpenRGB.

**Backend priority**

When the same device is reported by more than one source, Chroma Nexus uses the source listed first. Use **Up** and **Down** to change the order.

**Windows Dynamic Lighting**

Shows whether Windows Dynamic Lighting is available. **Open Lighting settings** opens the Windows settings page for Dynamic Lighting.

**Conflicts**

The conflict section (see the screenshot in [Conflicts](#conflicts)) lets you turn automatic yielding on or off, review rules with **Remove**, restore dismissed apps with **Restore**, and use **Close app** for a running application.

## Conflicts

![Conflict banner](../design/screens/5-conflict.jpg)

Some software controls the same RGB hardware as Chroma Nexus, for example iCUE, Armoury Crate, NZXT CAM, or Windows Dynamic Lighting. When Chroma Nexus detects a running application that affects your devices, a banner appears on the Devices page. It names the application, the affected devices, and a suggested fix.

NZXT CAM blocks the NZXT keyboard while it runs. Close NZXT CAM, or choose **Yield devices** to let it keep control.

The buttons on the banner:

- **Close [application].** Stops the application's processes and services. A dialog lists what will be stopped and asks you to confirm. Some services need administrator rights. In that case, Windows asks you to confirm an elevation prompt.
- **Yield devices.** Chroma Nexus stops writing to the affected devices while the application runs. The devices are marked **Devices paused**. Chroma Nexus resumes control when the application closes.
- **Ignore.** Chroma Nexus stops reporting this application and does not pause devices for it.
- **Dismiss.** Hides the banner until that app closes or Chroma Nexus restarts. If the app starts again later, the banner comes back. Devices stay paused if they were paused. To never see it again, choose **Ignore**.
- **Rescan.** Checks again for running applications now.

Choose **Yield devices** when you want the other application to keep control of its devices. Choose **Close** only when you are sure the application can be stopped safely.

### Vendor app keeps coming back

MSI, ASUS and Gigabyte motherboards can reinstall the vendor app (MSI Center, Armoury Crate, Gigabyte Control Center) at every boot. The BIOS does this through the Windows Platform Binary Table, so uninstalling the app does not last. When Chroma Nexus detects such an app on a matching board (or finds `Wpbbin.exe` in System32), the banner, the Close dialog and Settings > Conflicts show **Comes back after uninstalling?** with a **How to** list.

1. Restart the PC and press Del (or F2) while the logo shows.
2. Open the setting and set it to **Disabled**:
   - MSI: "MSI Driver Utility Installer", under Settings > Advanced > Windows OS Configuration (press F7 for Advanced mode).
   - ASUS: "Download & Install ARMOURY CRATE app", under Advanced > Onboard Devices Configuration, or the Tool menu, depending on the board.
   - Gigabyte: "Gigabyte Utilities Downloader Configuration", under Settings > IO Ports or Miscellaneous, depending on the board.
3. Press F10 and confirm to save and exit.
4. In Windows, open Start, search for "Change device installation settings", and choose **No**. Chroma Nexus hides this step when it is already set.
5. Uninstall the vendor app again.

Chroma Nexus only reads the board name, the Windows setting and the presence of `Wpbbin.exe`. It never changes them.

### What Close does

Close stops only what Chroma Nexus knows belongs to that application. Chroma Nexus takes the application's list of processes and services, compares it with what is running now, and stops only the matches, in a fixed order (for example, the tray launcher first). It never stops kernel drivers or anti-cheat components, and it never changes how a service starts. Some applications are marked as not closable (for example, anti-cheat components and Windows Dynamic Lighting), so Close is not offered for them. Services that need administrator rights are stopped only after you confirm the Windows elevation prompt.

### Automatic closing

In the setup wizard, or in Settings, you can choose apps to **always close on startup**. When one of these apps starts again, Chroma Nexus closes it without asking and shows a short notice. Apps with warnings are included only if you chose to close them. Apps you have ignored or dismissed are not closed automatically.

### Settings for conflicts

![Conflict settings](../design/screens/7-settings-conflicts.jpg)

In Settings, the conflict section lets you:

- Turn automatic yielding on or off. When on, devices affected by a blocking conflict are paused automatically.
- Review and remove rules created by **Yield devices** or **Ignore**.
- Restore an application that you dismissed.
- See the full list of known applications and whether each one is running.

## Zone setup wizard

![Zone setup wizard](../design/screens/6-wizard.jpg)

Chroma Nexus sizes new fan and strip channels automatically, up to 120 LEDs each. Use this wizard when a fan or strip does not line up with the expected blocks.

Fans and LED strips connected to an ARGB hub or header are often seen as one long LED chain. The wizard tells Chroma Nexus how many LEDs belong to each fan, so that effects and colors apply to each fan correctly.

To run the wizard:

1. Open the device on the Devices page and select the zone that has the fans or strip. Choose **Set up LEDs**.
2. **Step 1 of 3: LEDs per fan and fans.** Pick the number of LEDs on each fan from the presets (8, 12, 16, 20, 24, or 40), then the number of fans. You can also move the slider to set the total LED count directly. Choose **Start** to light the zone.
3. **Step 2 of 3: Check the lights.** The LEDs light in blocks. Each fan should light as one block, with the red LED last. If it does not, choose **Back** and adjust the LEDs per fan or the fan count. Otherwise choose **Next**.
4. **Step 3 of 3: Confirm.** Choose **Confirm** to save the new LED count. The zone keeps this setting.

Choose **Close**, **Cancel**, or press Escape at any time to leave the wizard. If the zone was lit, it returns to its previous color.

When you lower the LED count, the wizard first turns off the LEDs at the old size, so none of them keeps an old color. On a fan hub, if the count you choose is below the channel's maximum, a note explains that the LEDs beyond your count keep their last color. Choose the highest count that lights every fan fully.

Tips:

- Use the preset that matches your fans. The LED count of the presets is typical, not a guarantee. Check the number on the fan's packaging or the hub's documentation if the blocks do not line up.
- If a fan has a different count than the others, set up each fan group as a separate zone where the hardware allows it.

## Tray

The tray icon gives quick access to the application:

- **Show** opens the window. Selecting the icon with the left mouse button also toggles the window.
- **Scenes** applies a saved scene.
- **All off** turns off every device and ends any running effect.
- **Quit** closes Chroma Nexus.

Closing the window with the close button hides the application to the tray. It keeps running so your lighting stays in effect. To exit the application completely, use **Quit** in the tray menu.

### MSI boards: ARGB header stays dark

On MSI boards with Mystic Light (for example the MPG Z790 EDGE WIFI), OpenRGB can only drive the JRAINBOW headers reliably up to 40 LEDs (JRAINBOW1 and JRAINBOW2) and 120 LEDs (JRAINBOW3). Chroma Nexus caps those zones at these counts, both for automatic sizing and in the zone setup wizard, and lowers an older saved size that is higher. If an ARGB device on one of these headers stays dark, check that the zone is not set above the cap, then export diagnostics from Settings: the report lists each device's active mode, its modes, and the allowed LED range of each zone.

## Logs

Log files are stored in `%APPDATA%\com.adelodeh.chromanexus\logs`. Include the latest log file when you report a problem.
