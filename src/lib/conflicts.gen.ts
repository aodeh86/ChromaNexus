// Chroma Nexus - TypeScript bindings for conflict detection.
// Author: Adel Odeh (AO). Regenerate with `cargo test export_conflict_bindings`; do not edit by hand.

import type { DeviceId, DeviceType } from "./types.gen";

export type Severity = "Block" | "Warn";

export type FixKind = "CloseApp" | "StopService" | "DisableModule" | "DisablePlugin" | "DisableOsSetting" | "Other";

export type Fix = { kind: FixKind, text: string, };

export type BiosHint = { 
/**
 * Board vendor: "MSI", "ASUS" or "Gigabyte".
 */
vendor: string, 
/**
 * Name of the BIOS option to disable.
 */
setting: string, 
/**
 * Where to find it (menu path; varies by board).
 */
path_hint: string, };

export type Affects = { 
/**
 * USB vendor ids (decimal in JSON).
 */
vids: Array<number>, 
/**
 * Case-insensitive substrings of `Device.vendor`.
 */
vendors: Array<string>, device_types: Array<DeviceType>, 
/**
 * Every device.
 */
all: boolean, 
/**
 * Only devices with `also_seen_in` set or on the `dynlight` backend.
 */
multi_backend_only: boolean, };

export type KnownApp = { id: string, name: string, vendor: string, 
/**
 * Process image names. Case-insensitive, `.exe` optional, trailing `*` wildcard.
 */
processes: Array<string>, 
/**
 * Service short names or display names. Same matching rules.
 */
services: Array<string>, affects: Affects, severity: Severity, fix: Fix, 
/**
 * Report even when no affected device is currently known (anti-cheat, multi-vendor tools).
 */
always_report: boolean, 
/**
 * Fields of this entry that were not verified against an installed copy.
 */
uncertain: Array<string>, sources: Array<string>, 
/**
 * The "Close app" action may act on this entry. Off for anti-cheat and OS features.
 */
closable: boolean, 
/**
 * Services (same matching rules) that "Close app" never stops, e.g. fan control.
 * They are shown as left running and never start a conflict on their own.
 */
never_stop: Array<string>, 
/**
 * Process kill order, same matching rules. Parent tray/launcher first so it cannot
 * respawn its children. Processes matching nothing here are closed last.
 */
close_order: Array<string>, 
/**
 * Consequences shown in the confirm dialog (for example, audio routing stops).
 */
warnings: Array<string>, 
/**
 * BIOS option that reinstalls this app after an uninstall (MSI, ASUS, Gigabyte boards).
 */
bios_reinstall: BiosHint | null, 
/**
 * Text for the Windows "Change device installation settings" step.
 */
windows_auto_install_hint: string | null, };

export type Conflict = { app_id: string, name: string, running_processes: Array<string>, running_services: Array<string>, affected_devices: Array<DeviceId>, severity: Severity, fix: Fix, 
/**
 * Mirrors `KnownApp::closable`: the UI shows "Close app" only when true.
 */
closable: boolean, warnings: Array<string>, 
/**
 * Set when the vendor BIOS may reinstall this app: the board matches the vendor
 * or the WPBT binary is present.
 */
bios_reinstall: BiosHint | null, 
/**
 * True when `Wpbbin.exe` exists in System32 (firmware injects software at boot).
 */
reinstall_likely: boolean, 
/**
 * Windows device-installation step; absent when Windows already downloads nothing.
 */
windows_auto_install_hint: string | null, };

export type ExclusionMode = "YieldDevices" | "Ignore";

export type ExclusionRule = { "Device": DeviceId } | { "Vendor": { vid: number, } } | { "DeviceType": DeviceType } | { "App": { app_id: string, mode: ExclusionMode, } };

export type ConflictSettings = { rules: Array<ExclusionRule>, 
/**
 * Automatically yield devices affected by `Severity::Block` conflicts.
 */
auto_yield: boolean, 
/**
 * App ids whose banner the user dismissed.
 */
dismissed: Array<string>, };

export type CloseReport = { 
/**
 * Process names that were terminated (repeated names are collapsed: `Name.exe x8`).
 */
killed: Array<string>, stopped_services: Array<string>, 
/**
 * (name, reason)
 */
failed: Array<[string, string]>, 
/**
 * A service refused the stop because the app is not elevated.
 */
needs_admin: boolean, };

export type ServiceView = { name: string, display: string, };

export type ClosePreview = { app_id: string, name: string, closable: boolean, 
/**
 * Process names in kill order (repeated names collapsed: `Name.exe x8`).
 */
processes: Array<string>, 
/**
 * Services that will be stopped when the user opts in.
 */
services: Array<ServiceView>, 
/**
 * Matching services that are never stopped (listed as "left running").
 */
kept_services: Array<ServiceView>, warnings: Array<string>, };

