// Chroma Nexus - TypeScript bindings for first-run setup.
// Author: Adel Odeh (AO). Regenerate with `cargo test export_setup_bindings`; do not edit by hand.

import type { DeviceId } from "./types.gen";

export type SetupState = { 
/**
 * The wizard ran to its end at least once.
 */
completed: boolean, 
/**
 * The user allowed the elevated OpenRGB start (SMBus: motherboard and memory lighting).
 */
smbus_elevated: boolean, 
/**
 * Apps closed automatically whenever they appear.
 */
always_close: Array<string>, 
/**
 * Apps with warnings (for example audio routing) that the user allowed to be closed.
 */
allow_warned: Array<string>, };

export type SizedZone = { device: DeviceId, zone: number, name: string, size: number, };

export type AutoSizeReport = { sized: Array<SizedZone>, 
/**
 * Zones that could not be resized (name, reason).
 */
failed: Array<[string, string]>, };

export type EngineSource = "Bundled" | "Installed" | "Running" | "Missing";

export type EngineProbe = { source: EngineSource, path: string | null, 
/**
 * The SDK server answers.
 */
reachable: boolean, 
/**
 * Chroma Nexus started the running copy itself (so it may restart it elevated).
 */
ours: boolean, 
/**
 * The elevated start is possible right now.
 */
can_elevate: boolean, };

export type PawnioStatus = { 
/**
 * The driver service exists (or an uninstall entry names PawnIO).
 */
installed: boolean, 
/**
 * The driver service is running right now. It may start on demand, so `false` with
 * `installed` is normal.
 */
running: boolean, };

