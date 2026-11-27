// Chroma Nexus - TypeScript bindings for the audio source picker.
// Author: Adel Odeh (AO). Regenerate with `cargo test export_audio_bindings`; do not edit by hand.

export type AudioOutput = { id: string, name: string, is_default: boolean, };

export type AudioOutputs = { outputs: Array<AudioOutput>, 
/**
 * The id the current choice resolves to right now.
 */
resolved_id: string | null, };

export type AudioLevel = { 
/**
 * Overall level, 0 to 1.
 */
level: number, 
/**
 * `off`, `starting`, `active` or `no_device`.
 */
status: string, };

