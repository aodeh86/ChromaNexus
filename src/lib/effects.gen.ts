// Chroma Nexus - TypeScript bindings for effects.
// Author: Adel Odeh (AO). Regenerate with `cargo test export_effect_bindings`; do not edit by hand.

import type { Color, DeviceId, EffectRef, SceneCategory } from "./types.gen";

export type EffectParams = { 
/**
 * Effect colors in slot order; missing slots use the effect defaults.
 */
colors: Array<Color>, 
/**
 * 0..=100, 50 is the natural speed.
 */
speed: number, 
/**
 * 0..=100.
 */
brightness: number, 
/**
 * Devices to light; `None` means every device.
 */
targets: Array<DeviceId> | null, 
/**
 * Frame rate cap: 15 or 30.
 */
fps: number, 
/**
 * Prefer a matching hardware mode on devices that have one (zero CPU).
 */
hardware: boolean, };

export type EffectInfo = { id: string, name: string, description: string, 
/**
 * One label per color slot ("Color", "Head", ...). Empty: the effect has no colors.
 */
color_labels: Array<string>, default_colors: Array<Color>, 
/**
 * `false` for effects that do not move (speed has no meaning).
 */
animated: boolean, 
/**
 * Hardware mode names that can stand in for this effect, best first.
 */
hardware_modes: Array<string>, };

export type BuiltinScene = { name: string, description: string, category: SceneCategory, effect: EffectRef, };

