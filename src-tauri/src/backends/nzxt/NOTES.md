# NZXT backend notes

Author: Adel Odeh (AO).

## Device

- NZXT Function Elite MiniTKL, VID 1E71, PID 212A (table in `proto.rs`, `MODELS`; add PIDs there).
- Vendor interface `MI_01`, usage page 0xFFCA, report ID 0x43, 64-byte reports.
- Discovery: SetupDi enumeration of HID interfaces, VID/PID prefilter on the path, then
  `HidP_GetCaps` usage page check (opened with access 0, nothing is sent). Hotplug uses
  `CM_Register_Notification` on the HID interface class; the worker thread blocks on a channel
  and wakes only for commands, notifications or the limiter deadline (no polling).
- Model: one device, kind Keyboard, two zones, each Single (one color for all its LEDs):
  0 "Keys" (88 logical LEDs) and 1 "Perimeter" (45 logical LEDs, the edge strip).
  Caps: `per_led=false`, `per_zone=true`, `hw_brightness=true`, `modes=false`. No modes.
  `set_colors(zone=None)` writes both zones (two packets), `Some(0)` keys, `Some(1)` perimeter,
  any other zone is a protocol error. A scene follower sends one Solid with zone `None`, so both
  zones follow with one `set_colors` call. `set_hw_brightness` writes both areas.
- Stable id: `nzxt:1e71_212a_<serial>` (serial from the HID string, if present).

## Protocol (only this is sent)

- `43 98 00 30 00 01 <18-byte key mask> RR GG BB`: static color for all keys. Verified on hardware.
- `43 98 00 33 00 01 ff ff ff ff ff 1f <12 x 00> RR GG BB`: static color for the whole perimeter.
  Verified on hardware: the strip turned red, keys unaffected.
- `43 83 00 41 AA LL`: brightness, LL 0..0x64, area AA 00 = keys, 01 = perimeter (from captures).
- Writes use an overlapped `WriteFile` on a handle opened for read and write. The device answers
  with an echo (`43 e5 ...`) and an ack (`43 82 ...` / `43 81 ...`); both are read with a 150 ms
  shared 150 ms deadline and discarded; `send` returns after the second reply (`43 82 00 01`) or
  at the deadline, so writes never overlap. A missing reply is logged as a warning.
- `proto.rs` is the only place that builds packets. `Packet` has a private field and
  `is_allowed` enforces report ID 0x43 and: 0x30 with profile 0; 0x33 only with profile 0, mode 01,
  the exact mask `ffffffffff1f` and 12 zero bytes; 0x41 with area 0 or 1. Every other opcode
  (including the CAM init/read opcodes 03,02,01,09,44,40,48,54,56,5c,5a,75,53,51,97,88,31,34,38,
  55,57) is rejected (unit tests).

## Flash wear

The keyboard saves every color to its memory (the color survived unplug and replug), so:

- `Limiter`: at most one write per second per (opcode, area): keys color, perimeter color,
  brightness keys, brightness perimeter, newest value only, unchanged values dropped.
- Effect frames never reach the device: `engine/fx.rs` `eligible()` skips it
  (`excluded_from_effects`), and `apply_frame` is a no-op. It gets the scene as one onboard
  animation or one static color while effects run on other devices. The UI says so in Device detail and in the Advanced device list.
- After a replug the wanted values are written once more, still paced by the limiter.

## Onboard effects

`proto.rs` also builds three animations (keys 0x30 and perimeter 0x33, same layouts on both):
mode 03 wave `speed 04 n <n x RGB POS>` (n 2..5), mode 04 color cycle `speed 03 0a <10 x RGB>`,
mode 0b duo `00 02 <2 x RGB POS>`. The keys frames of all three were verified on the keyboard;
the perimeter ones reuse the layouts (03 and 0b seen in the capture, 04 inferred). Length byte =
0x80 | bytes after `43 LL 00`. A color and an effect on one area share a limiter slot, so the
newest write wins and order is kept.

- `fx_map.rs` maps an effect id + params to a wave (0a, moving), a fade (03, whole keyboard), the cycle, the duo, or one static color.
- The engine's follower path (`engine/fx.rs`) calls `Backend::apply_onboard` once per effect
  start, replace or color change; a speed change is coalesced to one write per 2 s. Never per
  frame. On stop it restores the stored color (black when none, so an animation cannot outlive
  the scene).
- Speed byte: observed 0x16..=0x64. App speed 0 maps to 0x16 and 100 to 0x64. VERIFIED on the
  keyboard: a larger byte is faster.
- The UI keeps a copy of the animated ids (`KEYBOARD_ANIMATED` in `src/lib/effects.ts`); a Rust
  test compares it with `fx_map.rs`.

## Not done

- Other onboard modes (05, key-reactive 0x37): never sent. Wave (0a) always sends direction 0.
- Per-key colors: the mask is all-on in every capture. No per-key command is known.

## Conflicts

NZXT CAM (`NZXT CAM.exe`, VID 0x1E71 = 7793) is in `conflicts/known_apps.json` as `nzxt_cam`:
severity Block, closable. A unit test checks the match against this device.
