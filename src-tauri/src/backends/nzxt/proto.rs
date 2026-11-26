//! NZXT HID protocol: packet building, the opcode whitelist and the flash-wear limiter.
//! Pure code, no I/O. Author: Adel Odeh (AO).
//!
//! The keyboard stores what it receives, so only a few commands exist here and no other packet
//! can be built: key color (0x30), perimeter color (0x33, static mode, full mask) and
//! brightness (0x41, area keys or perimeter), all for profile slot 0.

use std::time::{Duration, Instant};

use crate::model::Color;

pub const VID: u16 = 0x1E71;
/// HID usage page of the vendor interface (MI_01).
pub const USAGE_PAGE: u16 = 0xFFCA;
pub const REPORT_ID: u8 = 0x43;
pub const REPORT_LEN: usize = 64;

/// Supported products: (PID, marketing name).
pub const MODELS: &[(u16, &str)] = &[(0x212A, "NZXT Function Elite MiniTKL")];

/// Gap between two writes of the same opcode and area (the keyboard saves them to its memory).
pub const MIN_GAP: Duration = Duration::from_millis(1000);

const OP_KEYS_COLOR: u8 = 0x30;
const OP_PERIM_COLOR: u8 = 0x33;
const OP_BRIGHTNESS: u8 = 0x41;

/// Per-key bitmap CAM sends with every color command (88 bits set = every physical key).
const KEY_MASK: [u8; 18] = [
    0xff, 0xff, 0xff, 0x5f, 0xff, 0xff, 0xff, 0x6f, 0xfd, 0x6f, 0x27, 0x76, 0x08, 0x43, 0x08, 0x40,
    0x00, 0x00,
];

/// Full 45-bit perimeter mask CAM sends with every perimeter color command.
const PERIM_MASK: [u8; 6] = [0xff, 0xff, 0xff, 0xff, 0xff, 0x1f];

/// Product name for a supported PID.
pub fn model_name(pid: u16) -> Option<&'static str> {
    MODELS.iter().find(|(p, _)| *p == pid).map(|(_, n)| *n)
}

/// Read VID and PID out of a HID interface path (`...#vid_1e71&pid_212a&mi_01#...`).
pub fn parse_vid_pid(path: &str) -> Option<(u16, u16)> {
    let l = path.to_ascii_lowercase();
    let hex = |tag: &str| {
        let i = l.find(tag)? + tag.len();
        u16::from_str_radix(l.get(i..i + 4)?, 16).ok()
    };
    Some((hex("vid_")?, hex("pid_")?))
}

/// Lighting area addressed by a brightness command (the byte after the opcode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Keys = 0,
    Perimeter = 1,
}

impl Area {
    pub const ALL: [Area; 2] = [Area::Keys, Area::Perimeter];
}

/// The commands this backend may send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    KeysColor(Color),
    /// Static color of the whole perimeter strip.
    PerimeterColor(Color),
    /// Brightness of one area, 0..=100.
    Brightness(Area, u8),
}

impl Command {
    /// The 64-byte output report. The only way to obtain a [`Packet`].
    pub fn packet(&self) -> Packet {
        let mut b = [0u8; REPORT_LEN];
        b[0] = REPORT_ID;
        match self {
            Command::KeysColor(c) => {
                b[1] = 0x80 | 24;
                b[3] = OP_KEYS_COLOR;
                b[4] = 0x00; // profile slot
                b[5] = 0x01; // static
                b[6..24].copy_from_slice(&KEY_MASK);
                b[24] = c.r;
                b[25] = c.g;
                b[26] = c.b;
            }
            Command::PerimeterColor(c) => {
                b[1] = 0x80 | 24;
                b[3] = OP_PERIM_COLOR;
                b[4] = 0x00; // profile slot
                b[5] = 0x01; // static
                b[6..12].copy_from_slice(&PERIM_MASK);
                // b[12..24] stay zero
                b[24] = c.r;
                b[25] = c.g;
                b[26] = c.b;
            }
            Command::Brightness(area, v) => {
                b[1] = 0x80 | 3;
                b[3] = OP_BRIGHTNESS;
                b[4] = *area as u8;
                b[5] = (*v).min(100);
            }
        }
        debug_assert!(is_allowed(&b));
        Packet(b)
    }
}

/// A validated output report. The field is private: only [`Command::packet`] creates one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet([u8; REPORT_LEN]);

impl Packet {
    pub fn bytes(&self) -> &[u8; REPORT_LEN] {
        &self.0
    }
}

/// Whitelist check: report ID 0x43 and exactly one of
/// - 0x30 key color, profile byte 0;
/// - 0x33 perimeter color: profile 0, mode 01 (static), mask `ffffffffff1f`, 12 zero bytes;
/// - 0x41 brightness, area 0 (keys) or 1 (perimeter).
pub fn is_allowed(b: &[u8]) -> bool {
    if b.len() != REPORT_LEN || b[0] != REPORT_ID || b[2] != 0 {
        return false;
    }
    match b[3] {
        OP_KEYS_COLOR => b[4] == 0,
        OP_PERIM_COLOR => {
            b[4] == 0 && b[5] == 0x01 && b[6..12] == PERIM_MASK && b[12..24].iter().all(|x| *x == 0)
        }
        OP_BRIGHTNESS => b[4] <= 1,
        _ => false,
    }
}

/// Coalescing rate limiter, one slot per (opcode, area): at most one write per [`MIN_GAP`], only
/// the newest value is kept, and a value equal to the one on the keyboard is dropped.
#[derive(Debug, Default)]
pub struct Limiter {
    keys: Slot<Color>,
    perim: Slot<Color>,
    bright: [Slot<u8>; 2],
}

#[derive(Debug)]
struct Slot<T> {
    sent_at: Option<Instant>,
    sent: Option<T>,
    pending: Option<T>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            sent_at: None,
            sent: None,
            pending: None,
        }
    }
}

impl<T: Copy + PartialEq> Slot<T> {
    fn submit(&mut self, v: T) {
        self.pending = if self.sent == Some(v) { None } else { Some(v) };
    }

    fn due(&self) -> Option<Instant> {
        self.pending?;
        Some(self.sent_at.map_or_else(Instant::now, |t| t + MIN_GAP))
    }

    fn take(&mut self, now: Instant) -> Option<T> {
        let v = self.pending?;
        if self.sent_at.is_some_and(|t| now < t + MIN_GAP) {
            return None;
        }
        self.pending = None;
        self.sent = Some(v);
        self.sent_at = Some(now);
        Some(v)
    }

    fn failed(&mut self, v: T) {
        self.sent = None;
        if self.pending.is_none() {
            self.pending = Some(v);
        }
    }

    fn forget(&mut self) {
        let sent = self.sent.take();
        if self.pending.is_none() {
            self.pending = sent;
        }
    }
}

impl Limiter {
    pub fn submit(&mut self, c: Command) {
        match c {
            Command::KeysColor(v) => self.keys.submit(v),
            Command::PerimeterColor(v) => self.perim.submit(v),
            Command::Brightness(a, v) => self.bright[a as usize].submit(v.min(100)),
        }
    }

    /// When the next pending write may go out (`None` when nothing waits).
    pub fn next_due(&self) -> Option<Instant> {
        [
            self.keys.due(),
            self.perim.due(),
            self.bright[0].due(),
            self.bright[1].due(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Commands that may be written at `now`. They count as sent until [`Limiter::failed`].
    pub fn take_ready(&mut self, now: Instant) -> Vec<Command> {
        let mut out = Vec::new();
        if let Some(c) = self.keys.take(now) {
            out.push(Command::KeysColor(c));
        }
        if let Some(c) = self.perim.take(now) {
            out.push(Command::PerimeterColor(c));
        }
        for a in Area::ALL {
            if let Some(v) = self.bright[a as usize].take(now) {
                out.push(Command::Brightness(a, v));
            }
        }
        out
    }

    /// A write did not reach the keyboard: queue the value again (unless a newer one waits).
    pub fn failed(&mut self, c: Command) {
        match c {
            Command::KeysColor(v) => self.keys.failed(v),
            Command::PerimeterColor(v) => self.perim.failed(v),
            Command::Brightness(a, v) => self.bright[a as usize].failed(v),
        }
    }

    /// The keyboard (re)appeared and may hold anything: forget what was sent. The rate limit
    /// clock stays, so a flapping cable cannot cause a write burst.
    pub fn forget_sent(&mut self) {
        self.keys.forget();
        self.perim.forget();
        self.bright.iter_mut().for_each(Slot::forget);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn red_packet_matches_verified_bytes() {
        let p = Command::KeysColor(Color::new(255, 0, 0)).packet();
        let want = "439800300001ffffff5fffffff6ffd6f2776084308400000ff0000";
        let got = hex(p.bytes());
        assert!(got.starts_with(want), "{got}");
        assert!(p.bytes()[27..].iter().all(|b| *b == 0));
        assert_eq!(p.bytes().len(), 64);
    }

    #[test]
    fn perimeter_red_packet_matches_verified_bytes() {
        let p = Command::PerimeterColor(Color::new(255, 0, 0)).packet();
        let want = "439800330001ffffffffff1f000000000000000000000000ff0000";
        let got = hex(p.bytes());
        assert!(got.starts_with(want), "{got}");
        assert!(p.bytes()[27..].iter().all(|b| *b == 0));
        assert_eq!(p.bytes().len(), 64);
        assert!(is_allowed(p.bytes()));
    }

    #[test]
    fn color_packet_carries_rgb_after_the_mask() {
        let p = Command::KeysColor(Color::new(0x28, 0xff, 0x00)).packet();
        assert_eq!(&p.bytes()[24..27], &[0x28, 0xff, 0x00]);
    }

    #[test]
    fn brightness_packet() {
        let p = Command::Brightness(Area::Keys, 0x13).packet();
        assert_eq!(&p.bytes()[..6], &[0x43, 0x83, 0x00, 0x41, 0x00, 0x13]);
        assert!(p.bytes()[6..].iter().all(|b| *b == 0));
        let hi = Command::Brightness(Area::Keys, 250).packet();
        assert_eq!(hi.bytes()[5], 100);
    }

    #[test]
    fn perimeter_brightness_packet() {
        let p = Command::Brightness(Area::Perimeter, 0x64).packet();
        assert_eq!(&p.bytes()[..6], &[0x43, 0x83, 0x00, 0x41, 0x01, 0x64]);
        assert!(p.bytes()[6..].iter().all(|b| *b == 0));
        assert!(is_allowed(p.bytes()));
        let hi = Command::Brightness(Area::Perimeter, 200).packet();
        assert_eq!(hi.bytes()[5], 100);
    }

    #[test]
    fn only_whitelisted_packets_exist() {
        for v in 0..=255u8 {
            for p in [
                Command::Brightness(Area::Keys, v).packet(),
                Command::Brightness(Area::Perimeter, v).packet(),
                Command::KeysColor(Color::new(v, v / 2, 255 - v)).packet(),
                Command::PerimeterColor(Color::new(v, 255 - v, v / 3)).packet(),
            ] {
                let b = p.bytes();
                assert!(is_allowed(b));
                assert_eq!(b[0], 0x43);
                assert!(matches!(b[3], 0x30 | 0x33 | 0x41));
                assert_eq!(b[2], 0);
                if b[3] == 0x41 {
                    assert!(b[4] <= 1, "area must be keys or perimeter");
                } else {
                    assert_eq!(b[4], 0, "profile slot must be 0");
                }
            }
        }
    }

    #[test]
    fn whitelist_rejects_everything_else() {
        let ok = Command::Brightness(Area::Keys, 10).packet();
        let mut b = *ok.bytes();
        assert!(is_allowed(&b));
        for op in (0..=255u8).filter(|o| !matches!(*o, 0x30 | 0x33 | 0x41)) {
            b[3] = op;
            assert!(!is_allowed(&b), "opcode {op:#x}");
        }
        let mut b = *ok.bytes();
        b[0] = 0x44;
        assert!(!is_allowed(&b));
        let mut b = *ok.bytes();
        b[4] = 2; // unknown area
        assert!(!is_allowed(&b));
        let mut b = *Command::KeysColor(Color::new(1, 2, 3)).packet().bytes();
        b[4] = 1; // other profile
        assert!(!is_allowed(&b));
        assert!(!is_allowed(&b[..63]));
    }

    #[test]
    fn init_and_read_opcodes_are_rejected() {
        let ok = Command::Brightness(Area::Keys, 10).packet();
        for op in [
            0x03u8, 0x02, 0x01, 0x09, 0x44, 0x40, 0x48, 0x54, 0x56, 0x5c, 0x5a, 0x75, 0x53, 0x51,
            0x97, 0x88, 0x31, 0x34, 0x38, 0x55, 0x57,
        ] {
            for area in [0u8, 1, 2] {
                let mut b = *ok.bytes();
                b[3] = op;
                b[4] = area;
                assert!(!is_allowed(&b), "opcode {op:#x} area {area}");
            }
        }
    }

    #[test]
    fn perimeter_opcode_needs_exact_shape() {
        let good = *Command::PerimeterColor(Color::new(1, 2, 3))
            .packet()
            .bytes();
        assert!(is_allowed(&good));
        let mut b = good;
        b[4] = 1; // profile
        assert!(!is_allowed(&b));
        for mode in (0..=255u8).filter(|m| *m != 1) {
            let mut b = good;
            b[5] = mode;
            assert!(!is_allowed(&b), "mode {mode:#x}");
        }
        for i in 6..12 {
            let mut b = good;
            b[i] ^= 0x01;
            assert!(!is_allowed(&b), "mask byte {i}");
        }
        for i in 12..24 {
            let mut b = good;
            b[i] = 1;
            assert!(!is_allowed(&b), "pad byte {i}");
        }
        let mut b = good;
        b[2] = 1;
        assert!(!is_allowed(&b));
    }

    #[test]
    fn path_parsing() {
        let p =
            r"\\?\hid#vid_1e71&pid_212a&mi_01#8&1f&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(parse_vid_pid(p), Some((0x1E71, 0x212A)));
        assert_eq!(parse_vid_pid(&p.to_uppercase()), Some((0x1E71, 0x212A)));
        assert_eq!(parse_vid_pid("nothing"), None);
        assert_eq!(model_name(0x212A), Some("NZXT Function Elite MiniTKL"));
        assert_eq!(model_name(0x2105), None);
    }

    #[test]
    fn first_write_goes_out_at_once_then_one_per_second() {
        let t0 = Instant::now();
        let mut l = Limiter::default();
        l.submit(Command::KeysColor(Color::new(1, 2, 3)));
        assert_eq!(l.take_ready(t0).len(), 1);
        // A burst coalesces into the newest value, released after the gap.
        for i in 0..50u8 {
            l.submit(Command::KeysColor(Color::new(i, 0, 0)));
        }
        assert!(l.take_ready(t0 + Duration::from_millis(999)).is_empty());
        assert!(l.next_due().is_some());
        let out = l.take_ready(t0 + MIN_GAP);
        assert_eq!(out, vec![Command::KeysColor(Color::new(49, 0, 0))]);
        assert!(l.next_due().is_none());
    }

    #[test]
    fn unchanged_values_are_skipped() {
        let t0 = Instant::now();
        let mut l = Limiter::default();
        let c = Command::KeysColor(Color::new(9, 9, 9));
        l.submit(c);
        assert_eq!(l.take_ready(t0), vec![c]);
        l.submit(c);
        assert!(l.next_due().is_none());
        assert!(l.take_ready(t0 + Duration::from_secs(5)).is_empty());
        // A change that returns to the sent value before the gap ends cancels the write.
        l.submit(Command::KeysColor(Color::new(1, 1, 1)));
        l.submit(c);
        assert!(l.take_ready(t0 + Duration::from_secs(9)).is_empty());
    }

    #[test]
    fn opcodes_are_limited_independently() {
        let t0 = Instant::now();
        let mut l = Limiter::default();
        l.submit(Command::KeysColor(Color::new(1, 0, 0)));
        l.submit(Command::Brightness(Area::Keys, 50));
        assert_eq!(l.take_ready(t0).len(), 2);
        l.submit(Command::Brightness(Area::Keys, 60));
        assert!(l.take_ready(t0 + Duration::from_millis(10)).is_empty());
        assert_eq!(
            l.take_ready(t0 + MIN_GAP),
            vec![Command::Brightness(Area::Keys, 60)]
        );
    }

    #[test]
    fn limiter_is_per_area() {
        let t0 = Instant::now();
        let mut l = Limiter::default();
        let red = Color::new(255, 0, 0);
        l.submit(Command::KeysColor(red));
        l.submit(Command::PerimeterColor(red));
        l.submit(Command::Brightness(Area::Keys, 50));
        l.submit(Command::Brightness(Area::Perimeter, 50));
        // The same value on every slot is still four distinct writes.
        assert_eq!(l.take_ready(t0).len(), 4);
        // Perimeter changes alone: keys stay quiet, perimeter waits for its own gap.
        let blue = Color::new(0, 0, 255);
        l.submit(Command::PerimeterColor(blue));
        l.submit(Command::Brightness(Area::Perimeter, 70));
        assert!(l.take_ready(t0 + Duration::from_millis(500)).is_empty());
        assert_eq!(
            l.take_ready(t0 + MIN_GAP),
            vec![
                Command::PerimeterColor(blue),
                Command::Brightness(Area::Perimeter, 70)
            ]
        );
        // An unchanged keys value is skipped; a changed one does not touch the perimeter.
        l.submit(Command::KeysColor(red));
        l.submit(Command::Brightness(Area::Keys, 50));
        assert!(l.next_due().is_none());
        l.submit(Command::Brightness(Area::Keys, 70));
        assert_eq!(
            l.take_ready(t0 + MIN_GAP * 2),
            vec![Command::Brightness(Area::Keys, 70)]
        );
    }

    #[test]
    fn failure_requeues_and_reconnect_resends() {
        let t0 = Instant::now();
        let mut l = Limiter::default();
        let c = Command::KeysColor(Color::new(5, 5, 5));
        l.submit(c);
        assert_eq!(l.take_ready(t0), vec![c]);
        l.failed(c);
        assert!(l.next_due().is_some());
        assert_eq!(l.take_ready(t0 + MIN_GAP), vec![c]);
        // Replug: the same value is written once more, still paced.
        l.forget_sent();
        assert!(l
            .take_ready(t0 + MIN_GAP + Duration::from_millis(5))
            .is_empty());
        assert_eq!(l.take_ready(t0 + MIN_GAP * 2), vec![c]);
    }
}
