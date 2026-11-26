// Mock scene catalog with categories, for browser development before the backend ships them.
// Author: Adel Odeh (AO).
import { BUILTIN_SCENES } from './effects';
import type { SceneMeta } from './scenes';
import type { Color, SceneCategory } from './types.gen';

const c = (r: number, g: number, b: number): Color => ({ r, g, b });

const CATEGORY: Record<string, SceneCategory> = {
  'Neon Tokyo': 'cyber',
  'Synth Sunset': 'ambient',
  Arctic: 'ambient',
  Toxic: 'cyber',
  Inferno: 'nature',
  Aurora: 'nature',
  Midnight: 'ambient',
  Stealth: 'ambient',
  'Rainbow Wave': 'party',
  Ember: 'nature',
  Ocean: 'nature',
  'Cyber Lime': 'cyber',
  Spectrum: 'party'
};

const extra = (name: string, category: SceneCategory, description: string, id: string, colors: Color[], speed: number, brightness = 100): SceneMeta => ({
  name,
  category,
  description,
  effect: { id, params: { colors, speed, brightness, targets: null, fps: 30, hardware: false } }
});

/** Only used while the real catalog has no categories of its own. */
const EXTRAS: SceneMeta[] = [
  extra('Low HP', 'fps', 'Red heartbeat that quickens as you push the speed.', 'breathing', [c(255, 26, 26)], 60, 85),
  extra('Flashbang', 'fps', 'Blinding white burst, slow fade back.', 'breathing', [c(255, 255, 255)], 30),
  extra('Killstreak', 'fps', 'Gold ripple from center.', 'comet', [c(255, 184, 0), c(255, 217, 102)], 65),
  extra('Night Ops', 'fps', 'Dim tactical green scan.', 'comet', [c(0, 170, 51), c(0, 80, 34)], 35, 60),
  extra('Pole Position', 'racing', 'Green comet down the straight.', 'comet', [c(0, 255, 120), c(0, 90, 40)], 80),
  extra('Red Line', 'racing', 'Redline fire at full revs.', 'fire', [c(255, 20, 20), c(255, 120, 0)], 85),
  extra('Pulse Beat', 'reactive', 'Pulses with the bass of whatever you play.', 'neon_pulse', [c(255, 0, 170), c(0, 229, 255)], 60),
  extra('Spectrum Rain', 'reactive', 'Colors ripple with the music.', 'rainbow_wave', [], 55)
];

export function mockBuiltinScenes(): SceneMeta[] {
  const tagged: SceneMeta[] = BUILTIN_SCENES.map((s) => {
    const m = s as SceneMeta;
    return m.category ? m : { ...m, category: CATEGORY[s.name] ?? 'ambient' };
  });
  const hasReal = tagged.some((s) => s.category === 'fps' || s.category === 'reactive');
  return structuredClone(hasReal ? tagged : [...EXTRAS, ...tagged]);
}
