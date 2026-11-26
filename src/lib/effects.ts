// Effect catalog helpers and the preview renderer. Author: Adel Odeh (AO).
//
// The preview math mirrors `src-tauri/src/effects/library.rs` for a single strip, so a tile
// looks like what the lights will do. The real frames are always computed in Rust.

import type { BuiltinScene, EffectInfo, EffectParams } from './effects.gen';
import type { Color, Device, DeviceId, SceneCategory } from './types.gen';

export type { EffectInfo, EffectParams, SceneCategory };

const c = (r: number, g: number, b: number): Color => ({ r, g, b });

const clamp01 = (v: number): number => Math.min(1, Math.max(0, v));

/** Same list as the Rust catalog; the mock backend and the tests use it. */
export const EFFECT_CATALOG: EffectInfo[] = [
  {
    id: 'neon',
    name: 'Neon',
    description: 'A steady saturated glow with a slow, subtle shimmer.',
    color_labels: ['Glow'],
    default_colors: [c(255, 0, 170)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'neon_pulse',
    name: 'Neon Pulse',
    description: 'Breathes between two neon colors.',
    color_labels: ['Color A', 'Color B'],
    default_colors: [c(255, 0, 170), c(0, 229, 255)],
    animated: true,
    hardware_modes: ['Breathing', 'Breathe', 'Pulse']
  },
  {
    id: 'breathing',
    name: 'Breathing',
    description: 'One color fading softly in and out.',
    color_labels: ['Color'],
    default_colors: [c(123, 92, 255)],
    animated: true,
    hardware_modes: ['Breathing', 'Breathe', 'Pulse']
  },
  {
    id: 'color_cycle',
    name: 'Color Cycle',
    description: 'Every light rotates through the whole spectrum together.',
    color_labels: [],
    default_colors: [],
    animated: true,
    hardware_modes: ['Spectrum Cycle', 'Color Cycle', 'Colour Cycle', 'Spectrum']
  },
  {
    id: 'rainbow_wave',
    name: 'Rainbow Wave',
    description: 'A rainbow flowing across each device, continuous across its zones.',
    color_labels: [],
    default_colors: [],
    animated: true,
    hardware_modes: ['Rainbow Wave', 'Rainbow', 'Spectrum Wave']
  },
  {
    id: 'comet',
    name: 'Comet',
    description: 'A bright head with a fading tail chasing along every strip and fan.',
    color_labels: ['Head', 'Tail'],
    default_colors: [c(0, 229, 255), c(123, 92, 255)],
    animated: true,
    hardware_modes: ['Comet', 'Chase', 'Scan']
  },
  {
    id: 'fire',
    name: 'Fire',
    description: 'Warm flickering embers.',
    color_labels: ['Ember', 'Flame tip'],
    default_colors: [c(255, 50, 0), c(255, 190, 40)],
    animated: true,
    hardware_modes: ['Fire', 'Flame']
  },
  {
    id: 'aurora',
    name: 'Aurora',
    description: 'Slowly drifting greens, teals and purples.',
    color_labels: ['Color 1', 'Color 2', 'Color 3'],
    default_colors: [c(0, 255, 140), c(0, 200, 210), c(140, 60, 255)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'static_gradient',
    name: 'Static Gradient',
    description: 'Two colors blended across the LEDs. No motion, no CPU.',
    color_labels: ['Start', 'End'],
    default_colors: [c(255, 0, 170), c(0, 200, 255)],
    animated: false,
    hardware_modes: []
  },
  {
    id: 'heartbeat',
    name: 'Heartbeat',
    description: 'A double thump, like a pulse. Great for low health.',
    color_labels: ['Pulse'],
    default_colors: [c(255, 20, 30)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'strobe',
    name: 'Strobe',
    description: 'Hard on/off flashes. Starts at a safe 3 per second and never exceeds 8.',
    color_labels: ['Flash'],
    default_colors: [c(255, 255, 255)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'scanner',
    name: 'Scanner',
    description: 'A bright eye bouncing end to end with a fading tail.',
    color_labels: ['Eye'],
    default_colors: [c(255, 0, 0)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'police_siren',
    name: 'Police Siren',
    description: 'Red and blue flashing on alternating halves.',
    color_labels: ['Side A', 'Side B'],
    default_colors: [c(255, 0, 0), c(0, 60, 255)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'lightning',
    name: 'Lightning',
    description: 'Random flashes with a fast decay over a dim stormy sky.',
    color_labels: ['Bolt'],
    default_colors: [c(200, 220, 255)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'rain',
    name: 'Rain',
    description: 'Drops with fading tails running along each strip.',
    color_labels: ['Drop'],
    default_colors: [c(0, 255, 70)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'plasma',
    name: 'Plasma',
    description: 'Overlapping sine fields blended through a palette.',
    color_labels: ['Color 1', 'Color 2', 'Color 3'],
    default_colors: [c(255, 0, 170), c(123, 92, 255), c(0, 229, 255)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'lava_lamp',
    name: 'Lava Lamp',
    description: 'Slow blobs of warm color drifting through the dark.',
    color_labels: ['Blob', 'Glow'],
    default_colors: [c(255, 70, 0), c(255, 0, 100)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'waves',
    name: 'Waves',
    description: 'Overlapping sine bands sliding between two colors.',
    color_labels: ['Crest', 'Trough'],
    default_colors: [c(0, 215, 235), c(0, 110, 255)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'twinkle',
    name: 'Twinkle',
    description: 'Stars blinking on and off across a dark sky.',
    color_labels: ['Star', 'Sky'],
    default_colors: [c(255, 255, 255), c(4, 6, 24)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'meteor',
    name: 'Meteor',
    description: 'A streak across the whole device with a flickering tail, then a pause.',
    color_labels: ['Head', 'Tail'],
    default_colors: [c(255, 200, 120), c(255, 60, 0)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'ripple',
    name: 'Ripple',
    description: 'Rings expanding out from the middle of each device.',
    color_labels: ['Inner', 'Outer'],
    default_colors: [c(0, 229, 255), c(123, 92, 255)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'tachometer',
    name: 'Tachometer',
    description: 'A bar filling up to a flashing redline, then dropping back.',
    color_labels: ['Low', 'Mid', 'Redline'],
    default_colors: [c(0, 255, 80), c(255, 180, 0), c(255, 0, 0)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'radar',
    name: 'Radar Sweep',
    description: 'A rotating sweep that lights up blips as it passes.',
    color_labels: ['Sweep', 'Blip'],
    default_colors: [c(0, 255, 90), c(200, 255, 210)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'glitch',
    name: 'Glitch',
    description: 'Blocks of color jittering and corrupting at random.',
    color_labels: ['Base', 'Glitch', 'Accent'],
    default_colors: [c(123, 92, 255), c(255, 0, 170), c(0, 229, 255)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'candle',
    name: 'Candle',
    description: 'A warm, uneven flame flicker.',
    color_labels: ['Flame'],
    default_colors: [c(255, 147, 41)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'fireworks',
    name: 'Fireworks',
    description: 'Bursts that bloom outward and fade, at random spots.',
    color_labels: ['Burst 1', 'Burst 2', 'Burst 3'],
    default_colors: [c(255, 60, 60), c(255, 200, 40), c(60, 160, 255)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'team_split',
    name: 'Team Split',
    description: 'Two team colors, split by device or by LED half.',
    color_labels: ['Team A', 'Team B'],
    default_colors: [c(255, 30, 30), c(30, 80, 255)],
    animated: true,
    hardware_modes: []
  },
  {
    id: 'flashbang',
    name: 'Flashbang',
    description: 'A white-out burst, a short hold, then a slow fade. Loops.',
    color_labels: ['Flash', 'Tint'],
    default_colors: [c(255, 255, 255), c(190, 210, 255)],
    animated: true,
    hardware_modes: []
  }
];

// ---- parameters ------------------------------------------------------------------------------

export function defaultParams(info: EffectInfo): EffectParams {
  return {
    colors: info.default_colors.map((x) => ({ ...x })),
    speed: 50,
    brightness: 100,
    targets: null,
    fps: 30,
    hardware: false
  };
}

/** Clamp into the ranges the backend accepts. */
export function sanitizeParams(p: EffectParams): EffectParams {
  return {
    ...p,
    speed: Math.round(Math.min(100, Math.max(0, p.speed))),
    brightness: Math.round(Math.min(100, Math.max(0, p.brightness))),
    fps: p.fps <= 15 ? 15 : 30,
    colors: p.colors.slice(0, 8)
  };
}

/** Params as stored in an `EffectRef` (missing fields take the defaults). */
export function paramsFromRef(info: EffectInfo, raw: unknown): EffectParams {
  const base = defaultParams(info);
  if (!raw || typeof raw !== 'object') return base;
  const r = raw as Partial<EffectParams>;
  return sanitizeParams({
    colors: info.default_colors.map((d, i) => ({ ...(r.colors?.[i] ?? d) })),
    speed: typeof r.speed === 'number' ? r.speed : base.speed,
    brightness: typeof r.brightness === 'number' ? r.brightness : base.brightness,
    targets: Array.isArray(r.targets) ? [...r.targets] : null,
    fps: typeof r.fps === 'number' ? r.fps : base.fps,
    hardware: r.hardware === true
  });
}

/** Colors for every slot: the user's, then the defaults. */
export function resolveColors(info: EffectInfo, colors: Color[]): Color[] {
  return info.default_colors.map((d, i) => colors[i] ?? d);
}

function canon(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canon).join(',')}]`;
  if (v && typeof v === 'object') {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canon(o[k])}`)
      .join(',')}}`;
  }
  return JSON.stringify(v);
}

/** Do two effect references describe the same effect with the same settings? */
export function sameEffect(a: { id: string; params: unknown } | null, b: { id: string; params: unknown } | null): boolean {
  if (!a || !b) return a === b;
  return a.id === b.id && canon(a.params) === canon(b.params);
}

/** Devices that have a hardware mode standing in for this effect. */
export function hardwareCapable(info: EffectInfo, devices: Device[], targets: DeviceId[] | null): Device[] {
  if (info.hardware_modes.length === 0) return [];
  return devices.filter(
    (d) =>
      d.available &&
      (targets === null || targets.includes(d.id)) &&
      info.hardware_modes.some((m) => d.modes.some((x) => x.name.toLowerCase() === m.toLowerCase()))
  );
}

/** Add or remove one device in an explicit target list. */
export function toggleTarget(targets: DeviceId[], id: DeviceId): DeviceId[] {
  return targets.includes(id) ? targets.filter((x) => x !== id) : [...targets, id];
}


/** "All devices" or "3 devices". */
export function targetLabel(targets: DeviceId[] | null, total: number): string {
  if (targets === null) return 'All devices';
  const n = targets.length;
  return n === 0 ? 'No devices' : n === total ? 'All devices' : `${n} ${n === 1 ? 'device' : 'devices'}`;
}

// ---- preview math ----------------------------------------------------------------------------

/** Speed setting to a clock multiplier: 0 -> x0.25, 50 -> x1, 100 -> x4. */
export const speedMul = (speed: number): number => 2 ** ((Math.min(100, Math.max(0, speed)) - 50) / 25);

const to255 = (v: number): number => Math.floor(clamp01(v) * 255 + 0.5);

export function hsv(h: number, s: number, v: number): Color {
  h -= Math.floor(h);
  s = clamp01(s);
  v = clamp01(v);
  const x = h * 6;
  const i = Math.floor(x);
  const f = x - i;
  const p = v * (1 - s);
  const q = v * (1 - s * f);
  const t = v * (1 - s * (1 - f));
  const [r, g, b] = [
    [v, t, p],
    [q, v, p],
    [p, v, t],
    [p, q, v],
    [t, p, v],
    [v, p, q]
  ][i % 6];
  return c(to255(r), to255(g), to255(b));
}

export function toHsv(col: Color): [number, number, number] {
  const r = col.r / 255;
  const g = col.g / 255;
  const b = col.b / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  let h = 0;
  if (d !== 0) {
    if (max === r) h = (((g - b) / d) % 6 + 6) % 6;
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
  }
  return [h / 6, max === 0 ? 0 : d / max, max];
}

export function lerp(a: Color, b: Color, t: number): Color {
  t = clamp01(t);
  const m = (x: number, y: number) => to255((x + (y - x) * t) / 255);
  return c(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b));
}

export const scale = (col: Color, k: number): Color => {
  k = clamp01(k);
  return c(Math.floor(col.r * k + 0.5), Math.floor(col.g * k + 0.5), Math.floor(col.b * k + 0.5));
};

const smooth = (t: number): number => {
  t = clamp01(t);
  return t * t * (3 - 2 * t);
};

function palette(colors: Color[], x: number, cyclic: boolean): Color {
  const n = colors.length;
  if (n === 0) return c(0, 0, 0);
  if (n === 1) return colors[0];
  if (cyclic) {
    x -= Math.floor(x);
    const p = x * n;
    const i = Math.floor(p) % n;
    return lerp(colors[i], colors[(i + 1) % n], smooth(p - Math.floor(p)));
  }
  const p = clamp01(x) * (n - 1);
  const i = Math.min(Math.floor(p), n - 2);
  return lerp(colors[i], colors[i + 1], p - i);
}

function hash01(a: number, b: number): number {
  let x = (Math.imul(a, 0x9e3779b1) ^ Math.imul(b, 0x85ebca77) ^ 0xc2b2ae3d) >>> 0;
  x = (x ^ (x >>> 15)) >>> 0;
  x = Math.imul(x, 0x2c1b3c6d) >>> 0;
  x = (x ^ (x >>> 12)) >>> 0;
  x = Math.imul(x, 0x297a2d39) >>> 0;
  x = (x ^ (x >>> 15)) >>> 0;
  return (x >>> 8) / 16777216;
}

function noise(x: number, lane: number): number {
  const i = Math.floor(x);
  const f = smooth(x - i);
  const a = hash01(i | 0, lane);
  const b = hash01((i + 1) | 0, lane);
  return a + (b - a) * f;
}

const fract = (x: number): number => x - Math.floor(x);

const bump = (x: number, center: number, width: number): number => Math.exp(-(((x - center) / width) ** 2));

const brighten = (a: Color, b: Color): Color => c(Math.max(a.r, b.r), Math.max(a.g, b.g), Math.max(a.b, b.b));

const neonize = (col: Color): Color => {
  const [h, s] = toHsv(col);
  return hsv(h, s < 0.15 ? s : Math.max(s, 0.9), 1);
};

/**
 * One strip of `n` LEDs at effect time `t` (seconds, already speed scaled), unscaled by
 * brightness. `colors` must hold every slot (see `resolveColors`).
 */
export function renderEffect(id: string, colors: Color[], t: number, n: number): Color[] {
  const out: Color[] = new Array(n);
  const u = (i: number) => (n > 1 ? i / (n - 1) : 0);
  const fill = (col: Color) => {
    for (let i = 0; i < n; i++) out[i] = col;
  };
  switch (id) {
    case 'neon': {
      const [h, s0] = toHsv(colors[0]);
      const s = s0 < 0.15 ? s0 : Math.max(s0, 0.9);
      for (let i = 0; i < n; i++) {
        const shimmer = noise(t * 0.35 + u(i) * 2, 1);
        const drift = (noise(t * 0.2 + u(i) * 1.3, 2) - 0.5) * 0.02;
        out[i] = hsv(h + drift, s, 0.85 + 0.15 * shimmer);
      }
      break;
    }
    case 'neon_pulse': {
      const m = 0.5 - 0.5 * Math.cos((t / 6) * Math.PI * 2);
      const level = 0.3 + 0.7 * Math.abs(2 * m - 1);
      fill(scale(lerp(neonize(colors[0]), neonize(colors[1]), smooth(m)), level));
      break;
    }
    case 'breathing': {
      const b = (0.5 - 0.5 * Math.cos((t / 4) * Math.PI * 2)) ** 1.6;
      fill(scale(colors[0], 0.06 + 0.94 * b));
      break;
    }
    case 'color_cycle':
      fill(hsv(t / 12, 1, 1));
      break;
    case 'rainbow_wave':
      for (let i = 0; i < n; i++) out[i] = hsv(u(i) - t / 6, 1, 1);
      break;
    case 'comet': {
      const ph0 = t / 2.4;
      const phase = ph0 - Math.floor(ph0);
      const tailLen = Math.max(3, n * 0.45);
      const head = phase * (n + tailLen + 1) - 1;
      const faint = scale(colors[1], 0.04);
      for (let i = 0; i < n; i++) {
        const d = head - i;
        const k = d < -1 || d > tailLen ? 0 : d < 0 ? 1 + d : (1 - d / tailLen) ** 2;
        out[i] = k <= 0 ? faint : scale(lerp(colors[1], colors[0], k), 0.04 + 0.96 * k);
      }
      break;
    }
    case 'fire': {
      const ember = scale(colors[0], 0.12);
      for (let i = 0; i < n; i++) {
        const x = i * 1.7;
        let h = 0.6 * noise(t * 3.2 + x, 10) + 0.4 * noise(t * 7.1 + x * 1.9, 11);
        h = clamp01(h * 1.15);
        out[i] = h < 0.5 ? lerp(ember, colors[0], h * 2) : lerp(colors[0], colors[1], (h - 0.5) * 2);
      }
      break;
    }
    case 'aurora':
      for (let i = 0; i < n; i++) {
        const x = u(i) * 0.9 + t * 0.04 + 0.15 * Math.sin(t * 0.21 + u(i) * 3);
        const glow = 0.55 + 0.45 * noise(t * 0.15 + u(i) * 2.5, 5);
        out[i] = scale(palette(colors, x, true), glow);
      }
      break;
    case 'heartbeat': {
      const p = fract(t / 1.1);
      const k = Math.max(bump(p, 0.07, 0.045), 0.7 * bump(p, 0.27, 0.05));
      fill(scale(colors[0], 0.05 + 0.95 * k));
      break;
    }
    case 'strobe':
      fill(fract(t * 3) < 0.2 ? colors[0] : c(0, 0, 0));
      break;
    case 'scanner': {
      const ph = fract(t / 2.4) * 2;
      const pos = 0.5 - 0.5 * Math.cos(Math.PI * ph);
      const dir = ph < 1 ? 1 : -1;
      const w = Math.max(0.045, n > 1 ? 1.5 / (n - 1) : 1);
      for (let i = 0; i < n; i++) {
        const d = u(i) - pos;
        const eye = bump(d, 0, w);
        const behind = -d * dir;
        const tail = behind > 0 ? 0.8 * Math.exp(-behind / (w * 5)) : 0;
        const k = Math.max(eye, tail);
        out[i] = lerp(scale(colors[0], 0.03 + 0.97 * k), c(255, 255, 255), 0.4 * eye * eye);
      }
      break;
    }
    case 'police_siren': {
      const slot = Math.floor(fract(t / 1.6) * 8);
      for (let i = 0; i < n; i++) {
        const a = i * 2 < n;
        const on = a ? slot === 0 || slot === 2 : slot === 4 || slot === 6;
        const col = a ? colors[0] : colors[1];
        out[i] = on ? col : scale(col, 0.04);
      }
      break;
    }
    case 'lightning': {
      const s = Math.floor(t / 2.6);
      const age = t - s * 2.6;
      const start = 0.3 + 1.3 * hash01(s, 1);
      const center = hash01(s, 2);
      const decay = (a: number) => (a < 0 ? 0 : Math.exp(-a * 7));
      const k = hash01(s, 3) > 0.25 ? Math.max(decay(age - start), 0.7 * decay(age - start - 0.14)) : 0;
      const sky = scale(lerp(colors[0], c(40, 60, 200), 0.6), 0.05);
      for (let i = 0; i < n; i++) out[i] = lerp(sky, colors[0], k * Math.max(0.2, 1 - 0.8 * Math.abs(u(i) - center)));
      break;
    }
    case 'rain': {
      const tail = Math.min(20, 4 + n * 0.03);
      const headCol = lerp(colors[0], c(255, 255, 255), 0.55);
      out.fill(scale(colors[0], 0.03));
      const drops = Math.min(8, Math.max(1, Math.floor(n / 9)));
      for (let j = 0; j < drops; j++) {
        const head = fract(t * (0.22 + 0.2 * hash01(j, 50)) + hash01(j, 90)) * (n + tail + 2) - 1;
        for (let i = Math.max(0, Math.ceil(head - tail)); i <= Math.min(n - 1, Math.floor(head + 0.5)); i++) {
          const dd = head - i;
          const x = 1 - dd / tail;
          out[i] = brighten(out[i], scale(dd < 0.5 ? headCol : colors[0], dd < 0.5 ? 1 : x * x));
        }
      }
      break;
    }
    case 'plasma':
      for (let i = 0; i < n; i++) {
        const x = u(i);
        const v = Math.sin(x * 7 + t * 0.8) + Math.sin(x * 11 - t * 1.3) + Math.sin((x * 5 + t * 0.5) * 1.3);
        out[i] = palette(colors.slice(0, 3), v / 6 + 0.5 + t * 0.03, true);
      }
      break;
    case 'lava_lamp': {
      const bg = scale(colors[1], 0.1);
      for (let i = 0; i < n; i++) {
        const v = 0.65 * noise(u(i) * 2.4 - t * 0.1, 21) + 0.35 * noise(u(i) * 4.8 + t * 0.16, 22);
        out[i] = lerp(bg, lerp(colors[1], colors[0], smooth((v - 0.62) / 0.2)), smooth((v - 0.5) / 0.18));
      }
      break;
    }
    case 'waves':
      for (let i = 0; i < n; i++) {
        const w1 = 0.5 + 0.5 * Math.sin(Math.PI * 2 * (u(i) * 1.6 - t * 0.22));
        const w2 = 0.5 + 0.5 * Math.sin(Math.PI * 2 * (u(i) * 2.9 + t * 0.15));
        const m = 0.6 * w1 + 0.4 * w2;
        out[i] = scale(lerp(colors[1], colors[0], m), 0.3 + 0.7 * m);
      }
      break;
    case 'twinkle':
      for (let i = 0; i < n; i++) {
        const period = 1.2 + 2.8 * hash01(i, 7);
        const x = (t + hash01(i, 8) * period) / period;
        const s = Math.floor(x);
        const b = hash01(i, (s ^ 0x55) >>> 0) < 0.3 ? Math.sin(Math.PI * (x - s)) ** 4 : 0;
        out[i] = lerp(colors[1], colors[0], b);
      }
      break;
    case 'meteor': {
      const q = fract(t / 3.4) / 0.65;
      const bg = scale(colors[1], 0.04);
      const w = Math.max(0.03, n > 1 ? 1.5 / (n - 1) : 1);
      for (let i = 0; i < n; i++) {
        const dd = q * 1.45 - 0.05 - u(i);
        const k = q > 1 || dd < -w ? 0 : dd < 0 ? 1 + dd / w : dd <= 0.35 ? (1 - dd / 0.35) ** 2 : 0;
        out[i] = k <= 0 ? bg : scale(lerp(colors[1], colors[0], k), 0.04 + 0.96 * k);
      }
      break;
    }
    case 'ripple': {
      const bg = scale(colors[0], 0.03);
      const p1 = fract(t / 2.6);
      const p2 = fract(t / 2.6 + 0.5);
      for (let i = 0; i < n; i++) {
        const dist = Math.abs(u(i) - 0.5) * 2;
        const ring = (p: number) => scale(lerp(colors[0], colors[1], p), bump(dist, p * 1.4, 0.1) * (1 - p));
        out[i] = brighten(bg, brighten(ring(p1), ring(p2)));
      }
      break;
    }
    case 'tachometer': {
      const p = fract(t / 5);
      const bg = scale(colors[0], 0.03);
      const level = p < 0.8 ? (p / 0.8) ** 1.5 : 1;
      for (let i = 0; i < n; i++) {
        if (p >= 0.8) out[i] = fract(((p - 0.8) / 0.2) * 2) >= 0.5 ? bg : colors[2];
        else out[i] = lerp(bg, palette(colors.slice(0, 3), u(i), false), smooth((level - u(i)) / 0.04 + 0.5));
      }
      break;
    }
    case 'radar': {
      const head = fract(t / 3);
      const bg = scale(colors[0], 0.03);
      for (let i = 0; i < n; i++) {
        const since = fract(head - u(i));
        let col = brighten(bg, scale(colors[0], Math.exp(-since * 6)));
        if (hash01(i, 77) > 0.9) col = brighten(col, scale(colors[1], 0.9 * Math.exp(-since * 1.6)));
        out[i] = col;
      }
      break;
    }
    case 'glitch': {
      const tick = Math.floor(t * 8);
      const bs = Math.max(1, Math.floor(n / 8));
      for (let i = 0; i < n; i++) {
        const blk = Math.floor(i / bs);
        const r = hash01(blk, tick);
        out[i] =
          r > 0.8
            ? scale(hash01(blk, (tick ^ 0xaaaa) >>> 0) > 0.5 ? colors[1] : colors[2], 0.9)
            : r < 0.06
              ? scale(colors[0], 0.08)
              : scale(colors[0], 0.35 + 0.2 * hash01(blk, (tick ^ 0x5555) >>> 0));
      }
      break;
    }
    case 'candle': {
      const l = 0.55 + 0.45 * (0.5 * noise(t * 4.1, 31) + 0.3 * noise(t * 9.7, 32) + 0.2 * noise(t * 17.3, 33));
      for (let i = 0; i < n; i++) out[i] = scale(colors[0], 0.2 + 0.8 * l * (0.9 + 0.1 * noise(t * 6 + i * 0.9, 34)));
      break;
    }
    case 'fireworks': {
      const s = Math.floor(t / 1.7);
      out.fill(c(0, 0, 0));
      for (const slot of [s, s - 1]) {
        if (slot < 0) continue;
        const age = t - slot * 1.7 - hash01(slot, 2) * 0.5;
        if (age < 0 || age > 2.2) continue;
        const center = 0.1 + 0.8 * hash01(slot, 3);
        const col = colors[Math.floor(hash01(slot, 4) * 3) % 3];
        for (let i = 0; i < n; i++) {
          const dist = Math.abs(u(i) - center);
          const k = bump(dist, age * 0.45, 0.07) * Math.exp(-age * 1.8) + 0.9 * bump(dist, 0, 0.04) * Math.exp(-age * 8);
          out[i] = brighten(out[i], scale(col, k));
        }
      }
      break;
    }
    case 'team_split':
      for (let i = 0; i < n; i++) out[i] = scale(lerp(colors[0], colors[1], smooth((u(i) - 0.5) / 0.06 + 0.5)), 0.92 + 0.08 * Math.sin((Math.PI * 2 * t) / 4));
      break;
    case 'flashbang': {
      const a = fract(t / 9) * 9;
      const level = a < 0.9 ? 1 : (1 - Math.min(1, (a - 0.9) / 4.5)) ** 2.2;
      fill(lerp(scale(colors[1], 0.06), colors[0], level));
      break;
    }
    case 'static_gradient':
      for (let i = 0; i < n; i++) out[i] = lerp(colors[0], colors[1], u(i));
      break;
    default:
      fill(c(0, 0, 0));
  }
  return out;
}

// ---- built-in scenes (mirror of src-tauri/src/effects/builtin.rs; used by the mock) -------------

const scene = (
  category: SceneCategory,
  name: string,
  description: string,
  id: string,
  colors: Color[],
  speed: number,
  brightness: number
): BuiltinScene => ({
  name,
  description,
  category,
  effect: { id, params: { colors, speed, brightness, targets: null, fps: 30, hardware: false } }
});

export const BUILTIN_SCENES: BuiltinScene[] = [
  scene('fps', 'Flashbang', 'One white-out burst, then a slow fade. Loops every few seconds.', 'flashbang', [c(255, 255, 255), c(190, 210, 255)], 50, 100),
  scene('fps', 'Low HP', 'A red heartbeat, thumping twice.', 'heartbeat', [c(255, 20, 30)], 55, 100),
  scene('fps', 'Team Red vs Blue', 'Red on one half, blue on the other.', 'team_split', [c(255, 30, 30), c(30, 80, 255)], 50, 100),
  scene('fps', 'Killstreak', 'Gold shockwaves rolling out from the center.', 'ripple', [c(255, 200, 40), c(255, 60, 0)], 65, 100),
  scene('fps', 'Night Ops', 'A dim green radar sweep with fading blips.', 'radar', [c(0, 255, 90), c(200, 255, 210)], 40, 55),
  scene('fps', 'Tactical', 'Low, muted green. Keeps the room dark.', 'static_gradient', [c(25, 130, 65), c(10, 70, 45)], 50, 50),
  scene('fps', 'Sniper Scope', 'A single red dot sweeping slowly back and forth.', 'scanner', [c(255, 20, 20)], 30, 100),
  scene('racing', 'Tachometer', 'Green to amber to red, revving up to a redline flash.', 'tachometer', [c(0, 255, 80), c(255, 180, 0), c(255, 0, 0)], 50, 100),
  scene('racing', 'Nitro', 'Blue-white streaks with a fiery tail.', 'meteor', [c(150, 215, 255), c(0, 90, 255)], 80, 100),
  scene('racing', 'Pit Lane', 'Amber lights chasing along every strip.', 'comet', [c(255, 170, 0), c(255, 80, 0)], 70, 100),
  scene('racing', 'Checkered Flag', 'Black and white, split down the middle.', 'team_split', [c(255, 255, 255), c(25, 25, 25)], 50, 90),
  scene('racing', 'Neon Underglow', 'Slow teal and violet underglow.', 'neon_pulse', [c(0, 255, 200), c(160, 0, 255)], 35, 100),
  scene('racing', 'Brake Lights', 'Hard red pulses.', 'breathing', [c(255, 0, 0)], 75, 100),
  scene('cyber', 'Neon Tokyo', 'Magenta and cyan neon, pulsing.', 'neon_pulse', [c(255, 0, 170), c(0, 229, 255)], 45, 100),
  scene('cyber', 'Synth Sunset', 'Hot pink, amber and violet drifting slowly.', 'aurora', [c(255, 55, 140), c(255, 140, 30), c(150, 50, 255)], 35, 100),
  scene('cyber', 'Toxic', 'Acid green neon pulse.', 'neon_pulse', [c(0, 255, 70), c(175, 255, 0)], 55, 100),
  scene('cyber', 'Cyber Lime', 'A lime comet chasing a green tail.', 'comet', [c(200, 255, 0), c(0, 255, 120)], 55, 100),
  scene('cyber', 'Glitch', 'Corrupted blocks of violet, pink and cyan.', 'glitch', [c(123, 92, 255), c(255, 0, 170), c(0, 229, 255)], 50, 100),
  scene('cyber', 'Hyperspace', 'Blue-white star lines streaming past.', 'rain', [c(170, 200, 255)], 90, 100),
  scene('cyber', 'Matrix Rain', 'Green code dripping down.', 'rain', [c(0, 255, 70)], 55, 100),
  scene('cyber', 'Synthwave', 'Pink, violet and cyan plasma.', 'plasma', [c(255, 0, 170), c(123, 92, 255), c(0, 229, 255)], 45, 100),
  scene('cyber', 'Hologram', 'Cool cyan waves with a violet shimmer.', 'waves', [c(120, 255, 255), c(80, 120, 255)], 35, 95),
  scene('ambient', 'Lava Lamp', 'Warm blobs rising and sinking slowly.', 'lava_lamp', [c(255, 70, 0), c(255, 0, 100)], 35, 100),
  scene('ambient', 'Ocean Waves', 'Slow sine bands of blue and teal.', 'waves', [c(0, 110, 255), c(0, 215, 235)], 40, 100),
  scene('ambient', 'Candle', 'A warm, flickering candle flame.', 'candle', [c(255, 147, 41)], 50, 70),
  scene('ambient', 'Sunset Fade', 'Orange fading into violet. No motion.', 'static_gradient', [c(255, 90, 30), c(150, 40, 200)], 50, 80),
  scene('ambient', 'Arctic', 'Icy white fading into cold blue.', 'static_gradient', [c(215, 240, 255), c(60, 140, 255)], 50, 85),
  scene('ambient', 'Midnight', 'Deep blue breathing.', 'breathing', [c(20, 40, 210)], 25, 70),
  scene('ambient', 'Stealth', 'Very dim, warm white. Easy on the eyes.', 'static_gradient', [c(255, 244, 229), c(255, 244, 229)], 50, 8),
  scene('nature', 'Lightning Storm', 'Distant lightning over a dark blue sky.', 'lightning', [c(200, 220, 255)], 50, 100),
  scene('nature', 'Aurora', 'Slow greens, teals and purples.', 'aurora', [], 40, 100),
  scene('nature', 'Inferno', 'Roaring flames.', 'fire', [], 70, 100),
  scene('nature', 'Rain', 'Soft blue drops running down.', 'rain', [c(90, 150, 255)], 40, 100),
  scene('nature', 'Starfield', 'Stars twinkling in a dark sky.', 'twinkle', [c(255, 255, 255), c(4, 6, 24)], 45, 100),
  scene('nature', 'Forest', 'Dappled greens shifting slowly.', 'plasma', [c(10, 120, 40), c(80, 200, 60), c(20, 90, 70)], 25, 80),
  scene('nature', 'Ember', 'Low, glowing embers.', 'fire', [c(255, 70, 10), c(255, 150, 30)], 30, 65),
  scene('nature', 'Ocean', 'Slow waves of blue and teal.', 'aurora', [c(0, 110, 255), c(0, 215, 235), c(0, 60, 190)], 35, 100),
  scene('party', 'Strobe', 'Safe-rate white strobe, 3 flashes a second. Capped at 8 per second.', 'strobe', [c(255, 255, 255)], 50, 80),
  scene('party', 'Fireworks', 'Colored bursts blooming and fading.', 'fireworks', [c(255, 60, 60), c(255, 200, 40), c(60, 160, 255)], 50, 100),
  scene('party', 'Police Siren', 'Red and blue alternating halves.', 'police_siren', [c(255, 0, 0), c(0, 60, 255)], 50, 100),
  scene('party', 'Rainbow Wave', 'A rainbow flowing across every device.', 'rainbow_wave', [], 50, 100),
  scene('party', 'Disco', 'Fast, bright pink, yellow and cyan plasma.', 'plasma', [c(255, 0, 170), c(255, 220, 0), c(0, 229, 255)], 85, 100),
  scene('party', 'Color Bounce', 'A hot pink dot bouncing end to end.', 'scanner', [c(255, 0, 170)], 70, 100),
  scene('party', 'Spectrum', 'Every light cycling through all colors together.', 'color_cycle', [], 40, 100)
];

/** Catalog entry for an effect id. */
/**
 * Effects the NZXT keyboard plays with one of its own built-in animations. Mirrors
 * `WAVE_IDS`, `FADE_IDS`, `CYCLE_IDS` and `DUO_IDS` in `src-tauri/src/backends/nzxt/fx_map.rs` (a Rust test
 * compares both). Everything else shows as one static color.
 */
export const KEYBOARD_ANIMATED = [
  'rainbow_wave', 'waves', 'aurora', 'plasma', 'comet', 'scanner', 'meteor', 'rain', 'lava_lamp',
  'twinkle', 'radar', 'ripple', 'tachometer', 'fireworks', 'glitch',
  'breathing', 'heartbeat', 'neon_pulse', 'candle',
  'color_cycle',
  'team_split', 'police_siren'
];

/** Whether the keyboard plays a matching built-in animation for this effect (else static). */
export function keyboardAnimates(id: string, colors: Color[]): boolean {
  if (id === 'static_gradient') return colors.length >= 2 && !sameColor(colors[0], colors[1]);
  if (id === 'neon') return colors.length >= 2;
  return KEYBOARD_ANIMATED.includes(id);
}

export const effectInfo = (id: string, catalog: EffectInfo[] = EFFECT_CATALOG): EffectInfo | undefined => catalog.find((e) => e.id === id);

// ---- the Lighting editor: effect "types" ----------------------------------------------------------

/** What the type chips offer. `solid` is a gradient with one color. */
export interface LookType {
  key: string;
  label: string;
  effect: string;
  /** Same grouping as the scenes; `null` for the plain solid color. */
  category: SceneCategory | null;
}

export const LOOK_TYPES: LookType[] = [
  { key: 'neon', label: 'Neon', effect: 'neon', category: 'cyber' },
  { key: 'neon_pulse', label: 'Neon Pulse', effect: 'neon_pulse', category: 'cyber' },
  { key: 'breathing', label: 'Breathing', effect: 'breathing', category: 'ambient' },
  { key: 'color_cycle', label: 'Color Cycle', effect: 'color_cycle', category: 'party' },
  { key: 'rainbow_wave', label: 'Rainbow Wave', effect: 'rainbow_wave', category: 'party' },
  { key: 'comet', label: 'Comet', effect: 'comet', category: 'cyber' },
  { key: 'fire', label: 'Fire', effect: 'fire', category: 'nature' },
  { key: 'aurora', label: 'Aurora', effect: 'aurora', category: 'nature' },
  { key: 'heartbeat', label: 'Heartbeat', effect: 'heartbeat', category: 'fps' },
  { key: 'strobe', label: 'Strobe', effect: 'strobe', category: 'party' },
  { key: 'scanner', label: 'Scanner', effect: 'scanner', category: 'cyber' },
  { key: 'police_siren', label: 'Police Siren', effect: 'police_siren', category: 'party' },
  { key: 'lightning', label: 'Lightning', effect: 'lightning', category: 'nature' },
  { key: 'rain', label: 'Rain', effect: 'rain', category: 'nature' },
  { key: 'plasma', label: 'Plasma', effect: 'plasma', category: 'cyber' },
  { key: 'lava_lamp', label: 'Lava Lamp', effect: 'lava_lamp', category: 'ambient' },
  { key: 'waves', label: 'Waves', effect: 'waves', category: 'ambient' },
  { key: 'twinkle', label: 'Twinkle', effect: 'twinkle', category: 'nature' },
  { key: 'meteor', label: 'Meteor', effect: 'meteor', category: 'nature' },
  { key: 'ripple', label: 'Ripple', effect: 'ripple', category: 'ambient' },
  { key: 'tachometer', label: 'Tachometer', effect: 'tachometer', category: 'racing' },
  { key: 'radar', label: 'Radar Sweep', effect: 'radar', category: 'fps' },
  { key: 'glitch', label: 'Glitch', effect: 'glitch', category: 'cyber' },
  { key: 'candle', label: 'Candle', effect: 'candle', category: 'ambient' },
  { key: 'fireworks', label: 'Fireworks', effect: 'fireworks', category: 'party' },
  { key: 'team_split', label: 'Team Split', effect: 'team_split', category: 'fps' },
  { key: 'flashbang', label: 'Flashbang', effect: 'flashbang', category: 'fps' },
  { key: 'gradient', label: 'Gradient', effect: 'static_gradient', category: 'ambient' },
  { key: 'solid', label: 'Solid color', effect: 'static_gradient', category: null }
];

const sameColor = (a: Color, b: Color): boolean => a.r === b.r && a.g === b.g && a.b === b.b;

/** Which chip describes this running effect. */
export function lookKey(id: string, colors: Color[]): string {
  if (id !== 'static_gradient') return id;
  return colors.length >= 2 && !sameColor(colors[0], colors[1]) ? 'gradient' : colors.length < 2 ? 'gradient' : 'solid';
}

/**
 * Parameters for switching the live look to another type. Speed, brightness, devices and
 * frame rate stay; colors carry over slot by slot (the new effect's defaults fill the rest).
 */
export function switchLook(catalog: EffectInfo[], type: LookType, from: { colors: Color[] } & Omit<EffectParams, 'colors'>): EffectParams | null {
  const info = catalog.find((e) => e.id === type.effect);
  if (!info) return null;
  let colors = info.default_colors.map((d, i) => ({ ...(from.colors[i] ?? d) }));
  if (type.key === 'solid') {
    const c0 = { ...(from.colors[0] ?? info.default_colors[0]) };
    colors = [c0, { ...c0 }];
  }
  return sanitizeParams({ ...from, colors });
}
