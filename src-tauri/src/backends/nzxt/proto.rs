//! NZXT HID protocol: packet building, the opcode whitelist and the flash-wear limiter.
//! Pure code, no I/O. Author: Adel Odeh (AO).
//!
//! The keyboard stores what it receives, so only a few commands exist here and no other packet
//! can be built: key color (0x30), perimeter color (0x33, static mode, full mask), three
//! onboard effects on either area (modes 03 fade, 04 color cycle, 0a wave, 0b duo; layouts seen
//! in the captures, see `design/nzxt-212a-protocol.md`) and brightness (0x41, area keys or
//! perimeter), all for profile slot 0.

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

/// Observed range of the effect speed byte (0x64 is CAM's wave default, 0x16 the smallest seen).
pub const SPEED_MIN: u8 = 0x16;
pub const SPEED_MAX: u8 = 0x64;

/// App speed 0..=100 to the speed byte (verified on the keyboard: a larger byte is faster), so 0
/// maps to 0x16 and 100 to 0x64 (linear in between).
pub fn speed_byte(app: u8) -> u8 {
    let span = u32::from(SPEED_MAX - SPEED_MIN);
    let off = (u32::from(app.min(100)) * span + 50) / 100;
    SPEED_MIN + off as u8
}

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

/// One gradient stop: a color at a position 0x00..=0xff along the animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop {
    pub color: Color,
    pub pos: u8,
}

/// 2 to 5 gradient stops (the counts seen in the capture), stored inline so commands stay `Copy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stops {
    len: u8,
    items: [Stop; 5],
}

impl Stops {
    /// `None` unless there are 2..=5 stops.
    pub fn new(s: &[Stop]) -> Option<Stops> {
        if !(2..=5).contains(&s.len()) {
            return None;
        }
        let mut items = [Stop {
            color: Color::BLACK,
            pos: 0,
        }; 5];
        items[..s.len()].copy_from_slice(s);
        Some(Stops {
            len: s.len() as u8,
            items,
        })
    }

    pub fn as_slice(&self) -> &[Stop] {
        &self.items[..self.len as usize]
    }
}

/// The onboard effects this backend may start. Each is ONE write; the keyboard then animates
/// on its own (and keeps it in memory).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardEffect {
    /// Mode 03: the whole area fades between the stops (no spatial motion). Params
    /// `speed 04 count <count x R G B POS>`.
    Fade { speed: u8, stops: Stops },
    /// Mode 0a: a real moving wave. Params `dir speed 04 count <count x R G B POS>`; `dir` is
    /// 0 or 1 (the two directions).
    Wave { dir: u8, speed: u8, stops: Stops },
    /// Mode 04: color cycle. Params `speed 03 0a <10 x R G B>`.
    ColorCycle { speed: u8, colors: [Color; 10] },
    /// Mode 0b: flowing two-color wave. Params `00 02 <2 x R G B POS>`.
    Duo { stops: [Stop; 2] },
}

const MODE_STATIC: u8 = 0x01;
const MODE_FADE: u8 = 0x03;
const MODE_WAVE: u8 = 0x0a;
const MODE_CYCLE: u8 = 0x04;
const MODE_DUO: u8 = 0x0b;

/// Write the parameter block at `b[24..]`; returns the end offset.
fn put_params(b: &mut [u8; REPORT_LEN], fx: &OnboardEffect) -> usize {
    let mut i = 24;
    let mut put = |v: &[u8]| {
        b[i..i + v.len()].copy_from_slice(v);
        i += v.len();
    };
    let stop = |s: &Stop| [s.color.r, s.color.g, s.color.b, s.pos];
    match fx {
        OnboardEffect::Fade { speed, stops } => {
            put(&[
                (*speed).clamp(SPEED_MIN, SPEED_MAX),
                0x04,
                stops.as_slice().len() as u8,
            ]);
            for s in stops.as_slice() {
                put(&stop(s));
            }
        }
        OnboardEffect::Wave { dir, speed, stops } => {
            put(&[
                (*dir).min(1),
                (*speed).clamp(SPEED_MIN, SPEED_MAX),
                0x04,
                stops.as_slice().len() as u8,
            ]);
            for s in stops.as_slice() {
                put(&stop(s));
            }
        }
        OnboardEffect::ColorCycle { speed, colors } => {
            put(&[(*speed).clamp(SPEED_MIN, SPEED_MAX), 0x03, 0x0a]);
            for c in colors {
                put(&[c.r, c.g, c.b]);
            }
        }
        OnboardEffect::Duo { stops } => {
            put(&[0x00, 0x02]);
            for s in stops {
                put(&stop(s));
            }
        }
    }
    i
}

fn mode_of(fx: &OnboardEffect) -> u8 {
    match fx {
        OnboardEffect::Fade { .. } => MODE_FADE,
        OnboardEffect::Wave { .. } => MODE_WAVE,
        OnboardEffect::ColorCycle { .. } => MODE_CYCLE,
        OnboardEffect::Duo { .. } => MODE_DUO,
    }
}

/// The commands this backend may send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    KeysColor(Color),
    /// Static color of the whole perimeter strip.
    PerimeterColor(Color),
    /// Onboard effect on all keys.
    KeysEffect(OnboardEffect),
    /// Onboard effect on the whole perimeter strip.
    PerimeterEffect(OnboardEffect),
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
                b[5] = MODE_STATIC;
                b[6..24].copy_from_slice(&KEY_MASK);
                b[24] = c.r;
                b[25] = c.g;
                b[26] = c.b;
            }
            Command::PerimeterColor(c) => {
                b[1] = 0x80 | 24;
                b[3] = OP_PERIM_COLOR;
                b[4] = 0x00; // profile slot
                b[5] = MODE_STATIC;
                b[6..12].copy_from_slice(&PERIM_MASK);
                // b[12..24] stay zero
                b[24] = c.r;
                b[25] = c.g;
                b[26] = c.b;
            }
            Command::KeysEffect(fx) | Command::PerimeterEffect(fx) => {
                let keys = matches!(self, Command::KeysEffect(_));
                b[3] = if keys { OP_KEYS_COLOR } else { OP_PERIM_COLOR };
                b[4] = 0x00; // profile slot
                b[5] = mode_of(fx);
                if keys {
                    b[6..24].copy_from_slice(&KEY_MASK);
                } else {
                    b[6..12].copy_from_slice(&PERIM_MASK);
                }
                let end = put_params(&mut b, fx);
                b[1] = 0x80 | (end - 3) as u8;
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
/// - 0x30 (keys) or 0x33 (perimeter), profile 0, the CAM mask for that area (perimeter: also 12
///   zero bytes), and one of five modes with their fixed structural bytes and length byte:
///   01 static `R G B`; 03 fade `speed 04 n(2..=5) <n x R G B POS>`; 04 cycle `speed 03 0a
///   <10 x R G B>`; 0a wave `dir(0|1) speed 04 n(2..=5) <n x R G B POS>`; 0b duo `00 02 <2 x
///   R G B POS>`. Speed is 0x16..=0x64. Nothing but zeros follows the parameters;
/// - 0x41 brightness, area 0 (keys) or 1 (perimeter).
pub fn is_allowed(b: &[u8]) -> bool {
    if b.len() != REPORT_LEN || b[0] != REPORT_ID || b[2] != 0 {
        return false;
    }
    match b[3] {
        OP_KEYS_COLOR => effect_frame_ok(b, true),
        OP_PERIM_COLOR => effect_frame_ok(b, false),
        OP_BRIGHTNESS => b[4] <= 1,
        _ => false,
    }
}

fn effect_frame_ok(b: &[u8], keys: bool) -> bool {
    let mask_ok = if keys {
        b[6..24] == KEY_MASK
    } else {
        b[6..12] == PERIM_MASK && b[12..24].iter().all(|x| *x == 0)
    };
    if b[4] != 0 || !mask_ok {
        return false;
    }
    let speed_ok = (SPEED_MIN..=SPEED_MAX).contains(&b[24]);
    let end = match b[5] {
        MODE_STATIC => 27,
        MODE_FADE if speed_ok && b[25] == 0x04 && (2..=5).contains(&b[26]) => {
            27 + 4 * usize::from(b[26])
        }
        MODE_WAVE
            if b[24] <= 1
                && (SPEED_MIN..=SPEED_MAX).contains(&b[25])
                && b[26] == 0x04
                && (2..=5).contains(&b[27]) =>
        {
            28 + 4 * usize::from(b[27])
        }
        MODE_CYCLE if speed_ok && b[25] == 0x03 && b[26] == 0x0a => 57,
        MODE_DUO if b[24] == 0x00 && b[25] == 0x02 => 34,
        _ => return false,
    };
    b[1] == 0x80 | (end - 3) as u8 && b[end..].iter().all(|x| *x == 0)
}

/// Coalescing rate limiter, one slot per (opcode, area): at most one write per [`MIN_GAP`], only
/// the newest value is kept, and a value equal to the one on the keyboard is dropped.
#[derive(Debug, Default)]
pub struct Limiter {
    // A color and an effect on the same area share one slot: the newest wins, in order.
    keys: Slot<Write>,
    perim: Slot<Write>,
    bright: [Slot<u8>; 2],
}

/// What an area is asked to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write {
    Color(Color),
    Fx(OnboardEffect),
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
            Command::KeysColor(v) => self.keys.submit(Write::Color(v)),
            Command::PerimeterColor(v) => self.perim.submit(Write::Color(v)),
            Command::KeysEffect(v) => self.keys.submit(Write::Fx(v)),
            Command::PerimeterEffect(v) => self.perim.submit(Write::Fx(v)),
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
        if let Some(w) = self.keys.take(now) {
            out.push(match w {
                Write::Color(c) => Command::KeysColor(c),
                Write::Fx(f) => Command::KeysEffect(f),
            });
        }
        if let Some(w) = self.perim.take(now) {
            out.push(match w {
                Write::Color(c) => Command::PerimeterColor(c),
                Write::Fx(f) => Command::PerimeterEffect(f),
            });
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
            Command::KeysColor(v) => self.keys.failed(Write::Color(v)),
            Command::PerimeterColor(v) => self.perim.failed(Write::Color(v)),
            Command::KeysEffect(v) => self.keys.failed(Write::Fx(v)),
            Command::PerimeterEffect(v) => self.perim.failed(Write::Fx(v)),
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

    const MASK_HEX: &str = "ffffff5fffffff6ffd6f277608430840";

    fn st(r: u8, g: u8, b: u8, pos: u8) -> Stop {
        Stop {
            color: Color::new(r, g, b),
            pos,
        }
    }

    fn five_stops() -> Stops {
        Stops::new(&[
            st(0x78, 0x00, 0xfc, 0x00),
            st(0xff, 0x50, 0x00, 0x3f),
            st(0xff, 0x0d, 0xa7, 0x7f),
            st(0xff, 0xd2, 0x00, 0xbf),
            st(0x39, 0xfb, 0x00, 0xff),
        ])
        .unwrap()
    }

    fn cycle_colors() -> [Color; 10] {
        let h = [
            (0xff, 0x00, 0x00),
            (0xff, 0x7f, 0x00),
            (0xff, 0xff, 0x00),
            (0x7f, 0xff, 0x00),
            (0x00, 0xff, 0x00),
            (0x00, 0xff, 0x7f),
            (0x00, 0xff, 0xff),
            (0x00, 0x7f, 0xff),
            (0x00, 0x00, 0xff),
            (0x8b, 0x00, 0xff),
        ];
        h.map(|(r, g, b)| Color::new(r, g, b))
    }

    fn duo() -> [Stop; 2] {
        [st(0x90, 0x00, 0xff, 0x00), st(0xff, 0x9f, 0x00, 0xff)]
    }

    fn fade() -> OnboardEffect {
        OnboardEffect::Fade {
            speed: 0x64,
            stops: five_stops(),
        }
    }

    fn wave() -> OnboardEffect {
        OnboardEffect::Wave {
            dir: 0,
            speed: 0x46,
            stops: five_stops(),
        }
    }

    fn cycle() -> OnboardEffect {
        OnboardEffect::ColorCycle {
            speed: 0x46,
            colors: cycle_colors(),
        }
    }

    #[test]
    fn keys_fade_matches_verified_frame() {
        let want =
            format!("43ac00300003{MASK_HEX}00006404057800fc00ff50003fff0da77fffd200bf39fb00ff");
        let p = Command::KeysEffect(fade()).packet();
        let got = hex(p.bytes());
        assert!(got.starts_with(&want), "{got}");
        assert!(p.bytes()[47..].iter().all(|b| *b == 0));
        assert!(is_allowed(p.bytes()));
    }

    #[test]
    fn keys_wave_matches_verified_frame() {
        let want =
            format!("43ad0030000a{MASK_HEX}0000004604057800fc00ff50003fff0da77fffd200bf39fb00ff");
        let p = Command::KeysEffect(wave()).packet();
        let got = hex(p.bytes());
        assert!(got.starts_with(&want), "{got}");
        assert!(p.bytes()[48..].iter().all(|b| *b == 0));
        assert!(is_allowed(p.bytes()));
        // Other direction: only the dir byte differs.
        let p1 = Command::KeysEffect(OnboardEffect::Wave {
            dir: 1,
            speed: 0x46,
            stops: five_stops(),
        })
        .packet();
        assert_eq!(p1.bytes()[24], 1);
        assert_eq!(p1.bytes()[25..], p.bytes()[25..]);
        assert!(is_allowed(p1.bytes()));
    }

    #[test]
    fn keys_cycle_matches_verified_frame() {
        let want = format!(
            "43b600300004{MASK_HEX}000046030aff0000ff7f00ffff007fff0000ff0000ff7f00ffff007fff0000ff8b00ff"
        );
        let p = Command::KeysEffect(cycle()).packet();
        assert!(hex(p.bytes()).starts_with(&want), "{}", hex(p.bytes()));
        assert!(p.bytes()[57..].iter().all(|b| *b == 0));
        assert!(is_allowed(p.bytes()));
    }

    #[test]
    fn keys_duo_matches_verified_frame() {
        let want = format!("439f0030000b{MASK_HEX}000000029000ff00ff9f00ff");
        let p = Command::KeysEffect(OnboardEffect::Duo { stops: duo() }).packet();
        assert!(hex(p.bytes()).starts_with(&want), "{}", hex(p.bytes()));
        assert!(p.bytes()[34..].iter().all(|b| *b == 0));
        assert!(is_allowed(p.bytes()));
    }

    #[test]
    fn perimeter_effects_use_opcode_33_and_the_perimeter_mask() {
        let z12 = "00".repeat(12);
        let stops = "7800fc00ff50003fff0da77fffd200bf39fb00ff";
        let cyc = "ff0000ff7f00ffff007fff0000ff0000ff7f00ffff007fff0000ff8b00ff";
        let cases = [
            (
                fade(),
                format!("43ac00330003ffffffffff1f{z12}640405{stops}"),
            ),
            (
                wave(),
                format!("43ad0033000affffffffff1f{z12}00460405{stops}"),
            ),
            (
                OnboardEffect::Duo { stops: duo() },
                format!("439f0033000bffffffffff1f{z12}00029000ff00ff9f00ff"),
            ),
            (cycle(), format!("43b600330004ffffffffff1f{z12}46030a{cyc}")),
        ];
        for (fx, want) in cases {
            let p = Command::PerimeterEffect(fx).packet();
            assert!(hex(p.bytes()).starts_with(&want), "{}", hex(p.bytes()));
            assert!(is_allowed(p.bytes()));
        }
    }

    #[test]
    fn wave_stop_counts_and_speed_clamp() {
        for n in 2..=5usize {
            let v: Vec<Stop> = (0..n).map(|i| st(i as u8, 1, 2, (i * 50) as u8)).collect();
            let fx = OnboardEffect::Fade {
                speed: 0x30,
                stops: Stops::new(&v).unwrap(),
            };
            let p = Command::KeysEffect(fx).packet();
            let b = p.bytes();
            assert_eq!(b[26] as usize, n);
            assert_eq!(b[1], 0x80 | (21 + 3 + 4 * n) as u8);
            assert!(is_allowed(b));
            let fx = OnboardEffect::Wave {
                dir: 1,
                speed: 0x30,
                stops: Stops::new(&v).unwrap(),
            };
            let p = Command::KeysEffect(fx).packet();
            let b = p.bytes();
            assert_eq!(b[27] as usize, n);
            assert_eq!(b[1], 0x80 | (21 + 4 + 4 * n) as u8);
            assert!(is_allowed(b));
        }
        assert!(Stops::new(&[st(0, 0, 0, 0)]).is_none());
        assert!(Stops::new(&[st(0, 0, 0, 0); 6]).is_none());
        for (given, want) in [(0u8, 0x16u8), (0x10, 0x16), (0x40, 0x40), (0xff, 0x64)] {
            let fx = OnboardEffect::ColorCycle {
                speed: given,
                colors: cycle_colors(),
            };
            let p = Command::PerimeterEffect(fx).packet();
            assert_eq!(p.bytes()[24], want);
            assert!(is_allowed(p.bytes()));
        }
    }

    #[test]
    fn faster_app_speed_gives_a_larger_byte() {
        assert_eq!(speed_byte(0), 0x16);
        assert_eq!(speed_byte(100), 0x64);
        assert_eq!(speed_byte(250), 0x64);
        let mut last = 0;
        for s in 0..=100u8 {
            let b = speed_byte(s);
            assert!((SPEED_MIN..=SPEED_MAX).contains(&b));
            assert!(b >= last);
            last = b;
        }
    }

    #[test]
    fn effect_whitelist_rejects_wrong_structure() {
        for fx in [fade(), wave(), cycle(), OnboardEffect::Duo { stops: duo() }] {
            for p in [
                Command::KeysEffect(fx).packet(),
                Command::PerimeterEffect(fx).packet(),
            ] {
                let good = *p.bytes();
                assert!(is_allowed(&good));
                // Any single changed structural byte (header, profile, mode, mask) is refused.
                for i in [1usize, 2, 4, 5, 6, 11] {
                    let mut b = good;
                    b[i] ^= 0x40;
                    assert!(!is_allowed(&b), "byte {i}");
                }
                // Trailing garbage is refused.
                let mut b = good;
                b[63] = 1;
                assert!(!is_allowed(&b));
            }
        }
        // Unknown modes, even with a plausible body.
        let mut b = *Command::KeysEffect(fade()).packet().bytes();
        for mode in (0..=255u8).filter(|m| !matches!(*m, 1 | 3 | 4 | 0x0a | 0x0b)) {
            b[5] = mode;
            assert!(!is_allowed(&b), "mode {mode:#x}");
        }
        // Fixed structural bytes of each mode.
        let w = *Command::KeysEffect(fade()).packet().bytes();
        for (i, bad) in [
            (25usize, 0x05u8),
            (26, 0x01),
            (26, 0x06),
            (24, 0x15),
            (24, 0x65),
        ] {
            let mut b = w;
            b[i] = bad;
            assert!(!is_allowed(&b), "fade byte {i}={bad:#x}");
        }
        let m = *Command::KeysEffect(wave()).packet().bytes();
        for (i, bad) in [
            (24usize, 0x02u8),
            (24, 0xff),
            (25, 0x15),
            (25, 0x65),
            (26, 0x03),
            (27, 0x01),
            (27, 0x06),
        ] {
            let mut b = m;
            b[i] = bad;
            assert!(!is_allowed(&b), "wave byte {i}={bad:#x}");
        }
        let mut b = m;
        b[24] = 1;
        assert!(is_allowed(&b));
        let c = *Command::PerimeterEffect(cycle()).packet().bytes();
        for (i, bad) in [(25usize, 0x04u8), (26, 0x09), (24, 0x0a)] {
            let mut b = c;
            b[i] = bad;
            assert!(!is_allowed(&b), "cycle byte {i}={bad:#x}");
        }
        let d = *Command::KeysEffect(OnboardEffect::Duo { stops: duo() })
            .packet()
            .bytes();
        for (i, bad) in [(24usize, 0x02u8), (25, 0x03)] {
            let mut b = d;
            b[i] = bad;
            assert!(!is_allowed(&b), "duo byte {i}={bad:#x}");
        }
        // The key-reactive opcode 0x37 stays out.
        let mut b = w;
        b[3] = 0x37;
        assert!(!is_allowed(&b));
    }

    #[test]
    fn effect_and_color_share_one_slot_in_order() {
        let t0 = Instant::now();
        let mut l = Limiter::default();
        let red = Command::KeysColor(Color::new(255, 0, 0));
        l.submit(Command::KeysEffect(fade()));
        assert_eq!(l.take_ready(t0), vec![Command::KeysEffect(fade())]);
        // Effect then color within the gap: only the newest (the color) goes out.
        l.submit(Command::KeysEffect(cycle()));
        l.submit(red);
        assert_eq!(l.take_ready(t0 + MIN_GAP), vec![red]);
        // The same effect again is written once; the perimeter slot is independent.
        l.submit(Command::KeysEffect(fade()));
        l.submit(Command::PerimeterEffect(fade()));
        assert_eq!(
            l.take_ready(t0 + MIN_GAP * 2),
            vec![
                Command::KeysEffect(fade()),
                Command::PerimeterEffect(fade())
            ]
        );
        l.submit(Command::KeysEffect(fade()));
        assert!(l.next_due().is_none());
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
                Command::KeysEffect(OnboardEffect::Fade {
                    speed: v,
                    stops: five_stops(),
                })
                .packet(),
                Command::PerimeterEffect(OnboardEffect::Wave {
                    dir: v,
                    speed: v,
                    stops: five_stops(),
                })
                .packet(),
                Command::PerimeterEffect(OnboardEffect::ColorCycle {
                    speed: v,
                    colors: cycle_colors(),
                })
                .packet(),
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
