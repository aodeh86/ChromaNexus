// Draws the Chroma Nexus app icon (1024x1024 PNG): near-black rounded square,
// white dot-matrix "CN", small red dot. No dependencies.
// Usage: node scripts/gen-icon.mjs [out.png]  then: npx tauri icon <out.png>
import { deflateSync } from "node:zlib";
import { writeFileSync, mkdirSync } from "node:fs";
import { dirname } from "node:path";

const S = 1024;
const out = process.argv[2] ?? "src-tauri/icons/source/icon-1024.png";
const G = {
  C: ["01110", "10001", "10000", "10000", "10000", "10001", "01110"],
  N: ["10001", "11001", "10101", "10101", "10011", "10001", "10001"],
};
const pitch = 62, r = 23, cols = 11, rows = 7;
const x0 = (S - (cols - 1) * pitch) / 2, y0 = (S - (rows - 1) * pitch) / 2 + 20;
const dots = [];
[["C", 0], ["N", 6]].forEach(([ch, off]) =>
  G[ch].forEach((row, j) => [...row].forEach((v, i) => v === "1" && dots.push([x0 + (i + off) * pitch, y0 + j * pitch]))));
const red = [790, 236, 38];

const inset = 36, rad = 230, bg = [10, 10, 10];
const cov = (d) => Math.min(1, Math.max(0, 0.5 - d)); // 1px AA edge
const px = Buffer.alloc(S * S * 4);
for (let y = 0; y < S; y++) for (let x = 0; x < S; x++) {
  const cx = x + 0.5, cy = y + 0.5;
  // rounded rect SDF
  const qx = Math.abs(cx - S / 2) - (S / 2 - inset - rad), qy = Math.abs(cy - S / 2) - (S / 2 - inset - rad);
  const sd = Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - rad;
  const a = cov(sd);
  let col = bg.slice();
  // subtle rim
  const rim = cov(Math.abs(sd + 6) - 3) * 0.18;
  col = col.map((c) => c + (255 - c) * rim);
  // white dots
  let w = 0;
  for (const [dx, dy] of dots) { const d = Math.hypot(cx - dx, cy - dy) - r; if (d < 2) w = Math.max(w, cov(d)); }
  col = col.map((c) => c + (255 - c) * w);
  const rd = cov(Math.hypot(cx - red[0], cy - red[1]) - red[2]);
  col = col.map((c, k) => c + ([255, 45, 45][k] - c) * rd);
  const o = (y * S + x) * 4;
  px[o] = col[0]; px[o + 1] = col[1]; px[o + 2] = col[2]; px[o + 3] = Math.round(a * 255);
}

const crcT = new Int32Array(256).map((_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c; });
const crc = (b) => { let c = -1; for (const v of b) c = crcT[(c ^ v) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; };
const chunk = (t, d) => { const l = Buffer.alloc(4); l.writeUInt32BE(d.length); const td = Buffer.concat([Buffer.from(t), d]); const c = Buffer.alloc(4); c.writeUInt32BE(crc(td)); return Buffer.concat([l, td, c]); };
const raw = Buffer.alloc((S * 4 + 1) * S);
for (let y = 0; y < S; y++) { raw[y * (S * 4 + 1)] = 0; px.copy(raw, y * (S * 4 + 1) + 1, y * S * 4, (y + 1) * S * 4); }
const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(S, 0); ihdr.writeUInt32BE(S, 4); ihdr[8] = 8; ihdr[9] = 6;
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0))]));
console.log("wrote", out);
