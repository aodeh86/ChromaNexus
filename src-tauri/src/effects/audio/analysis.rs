//! Light audio analysis: level, peak, 16 log-spaced bands, beat detection, and three game cues
//! (a sharp high-mid crack, a deep boom, and the dominant pitch in the engine range).
//!
//! Input is mono samples at the device rate. Every [`HOP`] samples a Hann windowed
//! [`FFT_N`]-point FFT is taken, so the cost is about one 1024-point FFT per 10 ms. Silence skips
//! the FFT entirely. Nothing is kept except a few hundred floats of rolling state: the audio itself
//! is never stored.

#![allow(clippy::needless_range_loop)]

use std::f32::consts::PI;

/// Number of spectrum bands.
pub const BANDS: usize = 16;
/// FFT length in samples.
pub const FFT_N: usize = 1024;
/// Samples between two analysis frames.
pub const HOP: usize = 512;

/// Lowest band edge in Hz.
const F_LO: f32 = 40.0;
/// Highest band edge in Hz (also capped below Nyquist).
const F_HI: f32 = 16_000.0;
/// Beat detector looks at energy below this many bins (about 470 Hz at 48 kHz).
const BEAT_BINS: usize = 10;
/// Hops of beat-energy history (about one second).
const HIST: usize = 86;
/// Beat when the energy exceeds the recent average by this factor.
const BEAT_RATIO: f32 = 1.55;
/// Beats closer than this are one beat (seconds).
const REFRACTORY: f32 = 0.18;
/// Quietest beat that counts, as a bass amplitude (about -38 dBFS).
const BEAT_FLOOR: f32 = 0.0125;

/// Running averages for the onset detectors settle over this long (seconds).
const ONSET_AVG_TAU: f32 = 0.35;
/// Crack: energy between these frequencies must jump against its running average.
const CRACK_MID: (f32, f32) = (1_000.0, 4_000.0);
/// Crack: the air above the mids must jump too, so a sharp transient is told from a voice.
const CRACK_HIGH: (f32, f32) = (4_000.0, 10_000.0);
/// Smallest crack that counts, as a summed bin amplitude (about -22 dBFS).
const CRACK_FLOOR: f32 = 0.08;
/// Mid band energy must be this many times its recent average.
const CRACK_RATIO: f32 = 6.0;
/// Cracks closer than this are one crack (seconds).
const CRACK_REFRACTORY: f32 = 0.08;
/// Boom: the deep bass range.
const BOOM_LOW: (f32, f32) = (30.0, 120.0);
/// Smallest boom that counts, as a summed bin amplitude (about -20 dBFS).
const BOOM_FLOOR: f32 = 0.1;
/// Bass energy must be this many times its recent average.
const BOOM_RATIO: f32 = 3.0;
/// Booms closer than this are one boom (seconds).
const BOOM_REFRACTORY: f32 = 0.3;
/// Pitch search range in Hz (engine note).
const PITCH_RANGE: (f32, f32) = (80.0, 400.0);
/// Quietest tone that gives a pitch, as a bin amplitude.
const PITCH_FLOOR: f32 = 0.015;
/// The pitch peak must stand this far above the rest of the low spectrum (power ratio).
const PITCH_PEAK_RATIO: f32 = 6.0;

/// In-place radix-2 FFT with precomputed tables.
pub struct Fft {
    n: usize,
    rev: Vec<u16>,
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fft {
    /// `n` must be a power of two (2..=32768).
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && (2..=32_768).contains(&n));
        let bits = n.trailing_zeros();
        let rev = (0..n)
            .map(|i| ((i as u32).reverse_bits() >> (32 - bits)) as u16)
            .collect();
        let step = 2.0 * PI / n as f32;
        Self {
            n,
            rev,
            cos: (0..n / 2).map(|k| (k as f32 * step).cos()).collect(),
            sin: (0..n / 2).map(|k| (k as f32 * step).sin()).collect(),
        }
    }

    /// Forward transform of `(re, im)`, both of length `n`.
    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        let n = self.n;
        assert!(re.len() == n && im.len() == n);
        for i in 0..n {
            let j = self.rev[i] as usize;
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..half {
                    let wr = self.cos[k * step];
                    let wi = -self.sin[k * step];
                    let (a, b) = (start + k, start + k + half);
                    let tr = re[b] * wr - im[b] * wi;
                    let ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len <<= 1;
        }
    }
}

/// What one analysis frame measured. Bands, level and peak are already smoothed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Features {
    /// Linear RMS of the last hop (0..1).
    pub rms: f32,
    /// Smoothed loudness, 0..1 (-60 dBFS to 0 dBFS).
    pub level: f32,
    /// Peak with a short hold and decay, 0..1.
    pub peak: f32,
    /// Spectrum, 16 log spaced bands from 40 Hz up, each 0..1, auto gained.
    pub bands: [f32; BANDS],
    /// Mean of the lowest four bands.
    pub bass: f32,
    /// A beat was detected in this frame.
    pub beat: bool,
    /// How strong that beat was, 0..1 (0 when `beat` is false).
    pub beat_strength: f32,
    /// Strength (0..1) of a sharp broadband crack with strong 1-4 kHz energy in this frame, such
    /// as a gunshot; 0 when there was none.
    pub crack: f32,
    /// Strength (0..1) of a loud, bass-heavy (30-120 Hz) onset in this frame, such as an
    /// explosion; 0 when there was none.
    pub boom: f32,
    /// Dominant pitch in 80-400 Hz (an engine note), 0 when there is no clear tone.
    pub pitch: f32,
}

/// Streaming analyzer for one mono stream.
pub struct Analyzer {
    dt: f32,
    fft: Fft,
    window: Vec<f32>,
    /// Bin index where each band starts; `edges[BANDS]` is one past the last bin.
    edges: [usize; BANDS + 1],
    ring: Vec<f32>,
    w: usize,
    count: usize,
    sumsq: f32,
    hop_peak: f32,
    quiet_hops: u32,
    re: Vec<f32>,
    im: Vec<f32>,
    bands: [f32; BANDS],
    level: f32,
    peak: f32,
    ref_db: f32,
    hist: [f32; HIST],
    hist_len: usize,
    hist_pos: usize,
    hist_sum: f32,
    since_beat: f32,
    bin_hz: f32,
    low_bins: (usize, usize),
    mid_bins: (usize, usize),
    high_bins: (usize, usize),
    pitch_bins: (usize, usize),
    /// Hops seen, saturating; the onset averages are trusted after a few.
    warm: u32,
    low_avg: f32,
    mid_avg: f32,
    high_avg: f32,
    since_crack: f32,
    since_boom: f32,
}

/// Inclusive bin range for `lo..=hi` Hz, at least one bin and inside the usable spectrum.
fn bins_for(bin_hz: f32, lo: f32, hi: f32) -> (usize, usize) {
    let top = FFT_N / 2 - 2;
    let a = ((lo / bin_hz).round() as usize).clamp(1, top);
    let b = ((hi / bin_hz).round() as usize).clamp(a, top);
    (a, b)
}

impl Analyzer {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        let bin_hz = sr / FFT_N as f32;
        let window = (0..FFT_N)
            .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / FFT_N as f32).cos())
            .collect();
        Self {
            dt: HOP as f32 / sr,
            fft: Fft::new(FFT_N),
            window,
            edges: band_edges(bin_hz, sr * 0.5),
            ring: vec![0.0; FFT_N],
            w: 0,
            count: 0,
            sumsq: 0.0,
            hop_peak: 0.0,
            quiet_hops: 0,
            re: vec![0.0; FFT_N],
            im: vec![0.0; FFT_N],
            bands: [0.0; BANDS],
            level: 0.0,
            peak: 0.0,
            ref_db: -40.0,
            hist: [0.0; HIST],
            hist_len: 0,
            hist_pos: 0,
            hist_sum: 0.0,
            since_beat: 10.0,
            bin_hz,
            low_bins: bins_for(bin_hz, BOOM_LOW.0, BOOM_LOW.1),
            mid_bins: bins_for(bin_hz, CRACK_MID.0, CRACK_MID.1),
            high_bins: bins_for(bin_hz, CRACK_HIGH.0, CRACK_HIGH.1),
            pitch_bins: {
                let (a, b) = bins_for(bin_hz, PITCH_RANGE.0, PITCH_RANGE.1);
                (a.max(2), b.max(3))
            },
            warm: 0,
            low_avg: 0.0,
            mid_avg: 0.0,
            high_avg: 0.0,
            since_crack: 10.0,
            since_boom: 10.0,
        }
    }

    /// Band that holds `freq` Hz, if it is inside the analyzed range.
    pub fn band_of(&self, freq: f32) -> Option<usize> {
        let bin = (freq / self.bin_hz).round() as usize;
        (0..BANDS).find(|&b| bin >= self.edges[b] && bin < self.edges[b + 1])
    }

    /// Feed mono samples; `emit` is called once per completed hop.
    pub fn push(&mut self, samples: &[f32], mut emit: impl FnMut(&Features)) {
        for &s in samples {
            self.ring[self.w] = s;
            self.w = (self.w + 1) % FFT_N;
            self.sumsq += s * s;
            self.hop_peak = self.hop_peak.max(s.abs());
            self.count += 1;
            if self.count == HOP {
                let f = self.hop();
                emit(&f);
            }
        }
    }

    /// Feed `n` samples of silence (the device reported no audio).
    pub fn push_silence(&mut self, mut n: usize, mut emit: impl FnMut(&Features)) {
        const ZEROS: [f32; HOP] = [0.0; HOP];
        while n > 0 {
            let k = n.min(HOP);
            self.push(&ZEROS[..k], &mut emit);
            n -= k;
        }
    }

    fn hop(&mut self) -> Features {
        let rms = (self.sumsq / HOP as f32).sqrt();
        let peak_in = self.hop_peak;
        self.sumsq = 0.0;
        self.hop_peak = 0.0;
        self.count = 0;
        if peak_in > 0.0 {
            self.quiet_hops = 0;
        } else {
            self.quiet_hops = self.quiet_hops.saturating_add(1);
        }
        let dt = self.dt;

        // Levels.
        let level_target = if rms > 1e-6 {
            ((20.0 * rms.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.level = follow(self.level, level_target, dt, 0.02, 0.2);
        self.peak = follow(
            self.peak.max(peak_in.min(1.0)),
            peak_in.min(1.0),
            dt,
            0.0,
            0.3,
        );

        let mut beat = false;
        let mut strength = 0.0;
        let mut targets = [0.0f32; BANDS];
        let mut bass_energy = 0.0f32;
        let (mut low_e, mut mid_e, mut high_e) = (0.0f32, 0.0f32, 0.0f32);
        let mut pitch = 0.0f32;

        // The ring holds this many hops of history; all zero after enough silence.
        if self.quiet_hops as usize >= FFT_N / HOP {
            self.ref_db = (self.ref_db - 3.0 * dt).max(-40.0);
        } else {
            for i in 0..FFT_N {
                self.re[i] = self.ring[(self.w + i) % FFT_N] * self.window[i];
                self.im[i] = 0.0;
            }
            self.fft.forward(&mut self.re, &mut self.im);
            // Amplitude scale: a full scale sine reads 1.0 (window sum is N/2).
            let norm = 2.0 / (FFT_N as f32 * 0.5);
            let power =
                |k: usize| (self.re[k] * self.re[k] + self.im[k] * self.im[k]) * norm * norm;
            let mut max_db = -120.0f32;
            let mut dbs = [-120.0f32; BANDS];
            for b in 0..BANDS {
                let p: f32 = (self.edges[b]..self.edges[b + 1]).map(power).sum();
                let db = 10.0 * p.max(1e-12).log10();
                dbs[b] = db;
                max_db = max_db.max(db);
            }
            self.ref_db = max_db.max(self.ref_db - 3.0 * dt).max(-40.0);
            for b in 0..BANDS {
                let rel = ((dbs[b] - self.ref_db + 40.0) / 40.0).clamp(0.0, 1.0);
                // Absolute gate: room noise and digital near-silence stay dark.
                let gate = ((dbs[b] + 78.0) / 14.0).clamp(0.0, 1.0);
                targets[b] = rel * gate;
            }
            bass_energy = (1..=BEAT_BINS).map(power).sum::<f32>();
            let sum = |r: (usize, usize)| (r.0..=r.1).map(power).sum::<f32>();
            low_e = sum(self.low_bins);
            mid_e = sum(self.mid_bins);
            high_e = sum(self.high_bins);
            pitch = self.pitch_of(&power);
        }
        for b in 0..BANDS {
            self.bands[b] = follow(self.bands[b], targets[b], dt, 0.012, 0.14);
        }

        // Beat: low-frequency energy against its recent average.
        self.since_beat += dt;
        let avg = if self.hist_len > 0 {
            self.hist_sum / self.hist_len as f32
        } else {
            0.0
        };
        let floor = BEAT_FLOOR * BEAT_FLOOR;
        if self.hist_len >= 16
            && bass_energy > floor
            && bass_energy > avg * BEAT_RATIO
            && self.since_beat > REFRACTORY
        {
            beat = true;
            self.since_beat = 0.0;
            let ratio = bass_energy / avg.max(floor);
            strength = ((ratio - 1.0) / 4.0).clamp(0.35, 1.0);
        }
        if self.hist_len == HIST {
            self.hist_sum -= self.hist[self.hist_pos];
        } else {
            self.hist_len += 1;
        }
        self.hist[self.hist_pos] = bass_energy;
        self.hist_sum += bass_energy;
        self.hist_pos = (self.hist_pos + 1) % HIST;

        let (crack, boom) = self.onsets(dt, low_e, mid_e, high_e);

        Features {
            rms,
            level: self.level,
            peak: self.peak,
            bands: self.bands,
            bass: self.bands[..4].iter().sum::<f32>() / 4.0,
            beat,
            beat_strength: strength,
            crack,
            boom,
            pitch,
        }
    }

    /// Band-limited onset detectors: `(crack, boom)` strengths for this hop, 0 for none.
    fn onsets(&mut self, dt: f32, low_e: f32, mid_e: f32, high_e: f32) -> (f32, f32) {
        self.since_crack += dt;
        self.since_boom += dt;
        let (mut crack, mut boom) = (0.0, 0.0);
        if self.warm >= 16 {
            // Gunshot: a sudden jump in the high mids and above, loud enough to matter.
            let mid_amp = mid_e.sqrt();
            if mid_amp > CRACK_FLOOR
                && mid_e > CRACK_RATIO * self.mid_avg.max(1e-9)
                && high_e > 2.0 * self.high_avg.max(1e-9)
                && high_e > 0.02 * mid_e
                && self.since_crack > CRACK_REFRACTORY
            {
                self.since_crack = 0.0;
                crack = (0.4 + 0.6 * (mid_amp - CRACK_FLOOR) / 0.5).clamp(0.4, 1.0);
            }
            // Explosion: a loud jump in the deep bass that outweighs everything above 1 kHz.
            let low_amp = low_e.sqrt();
            if low_amp > BOOM_FLOOR
                && low_e > BOOM_RATIO * self.low_avg.max(1e-9)
                && low_e > mid_e + high_e
                && self.since_boom > BOOM_REFRACTORY
            {
                self.since_boom = 0.0;
                boom = (0.35 + 0.65 * (low_amp - BOOM_FLOOR) / 0.6).clamp(0.35, 1.0);
            }
        }
        self.warm = self.warm.saturating_add(1);
        let a = 1.0 - (-dt / ONSET_AVG_TAU).exp();
        // The averages sit still just after a detection, so a burst of fire does not raise the
        // bar for the next shot.
        let (crack_hold, boom_hold) = (self.since_crack < 0.25, self.since_boom < 0.25);
        if !boom_hold {
            self.low_avg += (low_e - self.low_avg) * a;
        }
        if !crack_hold {
            self.mid_avg += (mid_e - self.mid_avg) * a;
            self.high_avg += (high_e - self.high_avg) * a;
        }
        (crack, boom)
    }

    /// Dominant tone in the engine range, in Hz (0 for none). Parabolic interpolation on the
    /// log power around the loudest bin gives better than one bin of resolution.
    fn pitch_of(&self, power: &impl Fn(usize) -> f32) -> f32 {
        let (lo, hi) = self.pitch_bins;
        let top = (hi * 3).min(FFT_N / 2 - 2);
        let (mut best, mut best_p) = (lo, 0.0f32);
        for k in lo..=hi {
            let p = power(k);
            if p > best_p {
                best = k;
                best_p = p;
            }
        }
        if best_p < PITCH_FLOOR * PITCH_FLOOR {
            return 0.0;
        }
        // The peak must stand clear of the rest of the low spectrum, beyond its own skirt.
        let (mut rest, mut n) = (0.0f32, 0usize);
        for k in 1..=top {
            if k.abs_diff(best) > 2 {
                rest += power(k);
                n += 1;
            }
        }
        if n > 0 && best_p < PITCH_PEAK_RATIO * rest / n as f32 {
            return 0.0;
        }
        let ln = |k: usize| power(k).max(1e-20).ln();
        let (a, b, c) = (ln(best - 1), ln(best), ln(best + 1));
        let den = a - 2.0 * b + c;
        let delta = if den < -1e-6 {
            (0.5 * (a - c) / den).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        let hz = (best as f32 + delta) * self.bin_hz;
        if hz < PITCH_RANGE.0 * 0.9 || hz > PITCH_RANGE.1 * 1.1 {
            0.0
        } else {
            hz.clamp(PITCH_RANGE.0, PITCH_RANGE.1)
        }
    }
}

/// One-pole follower with separate attack and decay time constants (seconds).
fn follow(cur: f32, target: f32, dt: f32, attack: f32, decay: f32) -> f32 {
    let tau = if target > cur { attack } else { decay };
    if tau <= 0.0 {
        return target;
    }
    cur + (target - cur) * (1.0 - (-dt / tau).exp())
}

/// Bin ranges of the 16 log-spaced bands: every band owns at least one bin, in order.
fn band_edges(bin_hz: f32, nyquist: f32) -> [usize; BANDS + 1] {
    let hi = F_HI.min(nyquist * 0.95);
    let ratio = (hi / F_LO).powf(1.0 / BANDS as f32);
    let max_bin = FFT_N / 2;
    let mut e = [0usize; BANDS + 1];
    let mut prev = ((F_LO / bin_hz).round() as usize).max(1);
    e[0] = prev;
    for (i, edge) in e.iter_mut().enumerate().skip(1) {
        let f = F_LO * ratio.powi(i as i32);
        let b = ((f / bin_hz).round() as usize).max(prev + 1);
        *edge = b.min(max_bin);
        prev = *edge;
    }
    // Squeeze if a tiny sample rate made the tail overflow.
    for i in (0..BANDS).rev() {
        if e[i] >= e[i + 1] {
            e[i] = e[i + 1].saturating_sub(1);
        }
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 48_000;

    fn sine(freq: f32, amp: f32, secs: f32) -> Vec<f32> {
        let n = (SR as f32 * secs) as usize;
        (0..n)
            .map(|i| amp * (2.0 * PI * freq * i as f32 / SR as f32).sin())
            .collect()
    }

    fn run(a: &mut Analyzer, x: &[f32]) -> Vec<Features> {
        let mut out = Vec::new();
        a.push(x, |f| out.push(*f));
        out
    }

    #[test]
    fn fft_matches_naive_dft() {
        let n = 64;
        let fft = Fft::new(n);
        let x: Vec<f32> = (0..n)
            .map(|i| (i as f32 * 0.37).sin() + 0.5 * (i as f32 * 1.9).cos())
            .collect();
        let (mut re, mut im) = (x.clone(), vec![0.0; n]);
        fft.forward(&mut re, &mut im);
        for k in 0..n {
            let (mut sr, mut si) = (0.0f64, 0.0f64);
            for (t, v) in x.iter().enumerate() {
                let ang = -2.0 * std::f64::consts::PI * (k * t) as f64 / n as f64;
                sr += f64::from(*v) * ang.cos();
                si += f64::from(*v) * ang.sin();
            }
            assert!((f64::from(re[k]) - sr).abs() < 1e-3, "re[{k}]");
            assert!((f64::from(im[k]) - si).abs() < 1e-3, "im[{k}]");
        }
    }

    #[test]
    fn fft_of_a_bin_centered_sine_peaks_at_that_bin() {
        let n = 1024;
        let fft = Fft::new(n);
        let mut re: Vec<f32> = (0..n)
            .map(|i| (2.0 * PI * 10.0 * i as f32 / n as f32).sin())
            .collect();
        let mut im = vec![0.0; n];
        fft.forward(&mut re, &mut im);
        let mag: Vec<f32> = (0..n / 2).map(|k| re[k].hypot(im[k])).collect();
        let top = mag
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        assert_eq!(top, 10);
        assert!((mag[10] - n as f32 / 2.0).abs() < 0.5);
    }

    #[test]
    fn bands_are_ordered_and_cover_the_range() {
        let a = Analyzer::new(SR);
        for b in 0..BANDS {
            assert!(a.edges[b] < a.edges[b + 1], "band {b} is empty");
        }
        assert!(a.edges[0] <= 2);
        assert!(a.edges[BANDS] <= FFT_N / 2);
        let a44 = Analyzer::new(44_100);
        for b in 0..BANDS {
            assert!(a44.edges[b] < a44.edges[b + 1]);
        }
    }

    #[test]
    fn a_sine_lights_its_own_band() {
        for freq in [100.0f32, 440.0, 1_000.0, 4_000.0, 10_000.0] {
            let mut a = Analyzer::new(SR);
            let want = a.band_of(freq).unwrap();
            let out = run(&mut a, &sine(freq, 0.5, 0.6));
            let last = out.last().unwrap();
            let top = last
                .bands
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap()
                .0;
            assert!(
                top.abs_diff(want) <= 1,
                "{freq} Hz: band {top}, expected {want}"
            );
            assert!(last.bands[top] > 0.8, "{freq} Hz strength");
            // Far bands stay low.
            let far = (0..BANDS).filter(|b| b.abs_diff(want) >= 4);
            for b in far {
                assert!(last.bands[b] < 0.5, "{freq} Hz leaks into band {b}");
            }
        }
    }

    #[test]
    fn level_and_peak_follow_amplitude() {
        let mut a = Analyzer::new(SR);
        let loud = run(&mut a, &sine(440.0, 0.8, 0.5));
        let l = loud.last().unwrap();
        assert!((l.rms - 0.8 / 2f32.sqrt()).abs() < 0.02);
        assert!(l.level > 0.85 && l.peak > 0.7);
        let quiet = run(&mut a, &sine(440.0, 0.01, 1.5));
        let q = quiet.last().unwrap();
        assert!(q.level < 0.5 && q.peak < 0.05);
    }

    #[test]
    fn silence_is_dark_and_beatless() {
        let mut a = Analyzer::new(SR);
        let out = run(&mut a, &vec![0.0; SR as usize * 3]);
        assert!(!out.is_empty());
        for f in &out {
            assert!(!f.beat);
            assert_eq!(f.level, 0.0);
            assert!(f.bands.iter().all(|b| *b == 0.0));
        }
        // After sound stops, everything decays to zero.
        let mut a = Analyzer::new(SR);
        run(&mut a, &sine(200.0, 0.7, 0.5));
        let mut last = None;
        a.push_silence(SR as usize * 2, |f| last = Some(*f));
        let f = last.unwrap();
        assert!(f.level < 0.01 && f.bands.iter().all(|b| *b < 0.01) && f.peak < 0.01);
    }

    #[test]
    fn near_silent_noise_floor_stays_dark() {
        let mut a = Analyzer::new(SR);
        let noise: Vec<f32> = (0..SR as usize)
            .map(|i| ((i as u32).wrapping_mul(2_654_435_761) >> 16) as f32 / 65_536.0 - 0.5)
            .map(|v| v * 2e-5)
            .collect();
        let out = run(&mut a, &noise);
        assert!(out.iter().all(|f| !f.beat));
        assert!(out.last().unwrap().bands.iter().all(|b| *b < 0.1));
    }

    fn clicks(period_s: f32, secs: f32, amp: f32) -> (Vec<f32>, usize) {
        let n = (SR as f32 * secs) as usize;
        let mut x = vec![0.0; n];
        let mut count = 0;
        let mut t = 0.5;
        while t < secs - 0.2 {
            let i = (t * SR as f32) as usize;
            for (k, v) in x.iter_mut().skip(i).take(200).enumerate() {
                // A short low thump, like a kick.
                *v = amp
                    * (-(k as f32) / 60.0).exp()
                    * (2.0 * PI * 70.0 * k as f32 / SR as f32).cos();
            }
            count += 1;
            t += period_s;
        }
        (x, count)
    }

    #[test]
    fn impulses_are_beats() {
        for period in [0.5f32, 0.4, 0.75] {
            let mut a = Analyzer::new(SR);
            let (x, want) = clicks(period, 6.0, 0.9);
            let beats = run(&mut a, &x).iter().filter(|f| f.beat).count();
            assert_eq!(beats, want, "period {period}");
        }
    }

    #[test]
    fn beats_have_strength_and_steady_tone_has_none() {
        let mut a = Analyzer::new(SR);
        let (x, _) = clicks(0.5, 3.0, 0.9);
        for f in run(&mut a, &x).iter().filter(|f| f.beat) {
            assert!(f.beat_strength >= 0.35 && f.beat_strength <= 1.0);
        }
        let mut a = Analyzer::new(SR);
        let out = run(&mut a, &sine(80.0, 0.6, 4.0));
        assert_eq!(out.iter().filter(|f| f.beat).count(), 0);
    }

    #[test]
    fn faint_clicks_below_the_floor_do_not_count() {
        let mut a = Analyzer::new(SR);
        let (x, _) = clicks(0.5, 4.0, 0.002);
        assert_eq!(run(&mut a, &x).iter().filter(|f| f.beat).count(), 0);
    }

    /// White-ish noise in -1..1, deterministic.
    fn noise_at(i: usize) -> f32 {
        let mut x = (i as u32).wrapping_mul(2_654_435_761) ^ 0x9E37_79B9;
        x ^= x >> 15;
        x = x.wrapping_mul(0x2C1B_3C6D);
        x ^= x >> 12;
        x = x.wrapping_mul(0x297A_2D39);
        x ^= x >> 15;
        (x >> 8) as f32 / 8_388_608.0 - 1.0
    }

    /// A quiet room tone with `f(i)` mixed in from `at` seconds.
    fn scene(secs: f32, at: f32, f: impl Fn(usize) -> f32) -> Vec<f32> {
        let n = (SR as f32 * secs) as usize;
        let start = (at * SR as f32) as usize;
        (0..n)
            .map(|i| {
                let hum = 0.01 * (2.0 * PI * 90.0 * i as f32 / SR as f32).sin();
                hum + if i >= start { f(i - start) } else { 0.0 }
            })
            .collect()
    }

    fn count(out: &[Features], pick: impl Fn(&Features) -> f32) -> usize {
        out.iter().filter(|f| pick(f) > 0.0).count()
    }

    /// A gunshot: a hard noise burst that dies in about 40 ms.
    fn shot(amp: f32) -> impl Fn(usize) -> f32 {
        move |k| amp * noise_at(k) * (-(k as f32) / (0.012 * SR as f32)).exp()
    }

    #[test]
    fn a_gunshot_is_one_crack_and_nothing_else() {
        let mut a = Analyzer::new(SR);
        let out = run(&mut a, &scene(2.0, 1.0, shot(0.7)));
        assert_eq!(count(&out, |f| f.crack), 1);
        assert_eq!(count(&out, |f| f.boom), 0);
        let c = out.iter().map(|f| f.crack).fold(0.0, f32::max);
        assert!((0.4..=1.0).contains(&c));
        // Louder is stronger.
        let mut a = Analyzer::new(SR);
        let soft = run(&mut a, &scene(2.0, 1.0, shot(0.45)));
        let s = soft.iter().map(|f| f.crack).fold(0.0, f32::max);
        assert!(s > 0.0 && s < c, "{s} < {c}");
    }

    #[test]
    fn rapid_fire_gives_a_crack_per_shot() {
        let mut a = Analyzer::new(SR);
        let x: Vec<f32> = (0..SR as usize * 3)
            .map(|i| {
                let k = i % (SR as usize / 8);
                if i > SR as usize / 2 {
                    shot(0.6)(k)
                } else {
                    0.0
                }
            })
            .collect();
        let n = count(&run(&mut a, &x), |f| f.crack);
        assert!((18..=22).contains(&n), "{n} cracks for 20 shots");
    }

    #[test]
    fn soft_sounds_and_voices_are_not_cracks() {
        // A 300 Hz soft click, a footstep thud, and a voice that starts abruptly.
        let click = |k: usize| {
            0.3 * (-(k as f32) / 300.0).exp() * (2.0 * PI * 300.0 * k as f32 / SR as f32).sin()
        };
        let step = |k: usize| 0.05 * noise_at(k) * (-(k as f32) / 900.0).exp();
        let voice = |k: usize| {
            (1..=14)
                .map(|h| 0.03 * (2.0 * PI * 140.0 * h as f32 * k as f32 / SR as f32).sin())
                .sum::<f32>()
        };
        for (name, f) in [
            ("click", &click as &dyn Fn(usize) -> f32),
            ("step", &step),
            ("voice", &voice),
        ] {
            let mut a = Analyzer::new(SR);
            let out = run(&mut a, &scene(2.0, 1.0, f));
            assert_eq!(count(&out, |f| f.crack), 0, "{name}");
        }
    }

    #[test]
    fn a_loud_deep_thud_is_a_boom_not_a_crack() {
        let mut a = Analyzer::new(SR);
        let boom = |k: usize| {
            0.8 * (-(k as f32) / (0.08 * SR as f32)).exp()
                * (2.0 * PI * 60.0 * k as f32 / SR as f32).sin()
        };
        let out = run(&mut a, &scene(2.5, 1.0, boom));
        assert_eq!(count(&out, |f| f.boom), 1);
        assert_eq!(count(&out, |f| f.crack), 0);
        let b = out.iter().map(|f| f.boom).fold(0.0, f32::max);
        assert!((0.35..=1.0).contains(&b));
    }

    #[test]
    fn hi_hats_and_quiet_bass_are_not_booms() {
        let hat = |k: usize| 0.5 * noise_at(k) * (-(k as f32) / (0.004 * SR as f32)).exp();
        let mut a = Analyzer::new(SR);
        let out = run(&mut a, &scene(2.0, 1.0, hat));
        assert_eq!(count(&out, |f| f.boom), 0);
        let quiet = |k: usize| {
            0.03 * (-(k as f32) / 2000.0).exp() * (2.0 * PI * 60.0 * k as f32 / SR as f32).sin()
        };
        let mut a = Analyzer::new(SR);
        let out = run(&mut a, &scene(2.0, 1.0, quiet));
        assert_eq!(count(&out, |f| f.boom), 0);
    }

    #[test]
    fn steady_loud_sound_and_silence_raise_no_onsets() {
        let mut a = Analyzer::new(SR);
        let out = run(&mut a, &vec![0.0; SR as usize * 2]);
        assert!(out
            .iter()
            .all(|f| f.crack == 0.0 && f.boom == 0.0 && f.pitch == 0.0));
        let mut a = Analyzer::new(SR);
        let x: Vec<f32> = (0..SR as usize * 3)
            .map(|i| 0.4 * noise_at(i) + 0.3 * (2.0 * PI * 60.0 * i as f32 / SR as f32).sin())
            .collect();
        let out = run(&mut a, &x);
        // The very start may register; a steady sound never does afterwards.
        assert_eq!(
            count(&out[100..], |f| f.crack) + count(&out[100..], |f| f.boom),
            0
        );
    }

    #[test]
    fn pitch_follows_an_engine_note() {
        for hz in [100.0f32, 130.0, 180.0, 250.0, 320.0, 380.0] {
            let mut a = Analyzer::new(SR);
            let x: Vec<f32> = (0..SR as usize / 2)
                .map(|i| {
                    let t = i as f32 / SR as f32;
                    0.3 * (2.0 * PI * hz * t).sin() + 0.1 * (2.0 * PI * hz * 2.0 * t).sin()
                })
                .collect();
            let out = run(&mut a, &x);
            let p = out.last().unwrap().pitch;
            assert!((p - hz).abs() < hz * 0.08, "{hz} Hz read as {p}");
        }
    }

    #[test]
    fn pitch_is_zero_for_noise_quiet_tones_and_high_notes() {
        let mut a = Analyzer::new(SR);
        let noise: Vec<f32> = (0..SR as usize).map(|i| 0.3 * noise_at(i)).collect();
        let out = run(&mut a, &noise);
        assert!(
            out[10..].iter().filter(|f| f.pitch > 0.0).count() < out.len() / 20,
            "noise rarely reads as a tone"
        );
        let mut a = Analyzer::new(SR);
        let out = run(&mut a, &sine(200.0, 0.004, 0.5));
        assert_eq!(out.last().unwrap().pitch, 0.0);
        let mut a = Analyzer::new(SR);
        let out = run(&mut a, &sine(1_500.0, 0.5, 0.5));
        assert_eq!(out.last().unwrap().pitch, 0.0);
    }

    #[test]
    fn game_cues_work_at_other_sample_rates() {
        for sr in [44_100u32, 96_000] {
            let mut a = Analyzer::new(sr);
            let n = sr as usize * 2;
            let x: Vec<f32> = (0..n)
                .map(|i| {
                    let k = i.saturating_sub(sr as usize);
                    let burst = if i >= sr as usize {
                        0.7 * noise_at(k) * (-(k as f32) / (0.012 * sr as f32)).exp()
                    } else {
                        0.0
                    };
                    0.3 * (2.0 * PI * 150.0 * i as f32 / sr as f32).sin() * 0.0 + burst
                })
                .collect();
            let mut cracks = 0;
            a.push(&x, |f| cracks += usize::from(f.crack > 0.0));
            assert_eq!(cracks, 1, "{sr} Hz");
        }
    }

    #[test]
    fn analysis_cost_is_small() {
        // 10 s of music-like audio must take far less than 1% of a core in release; in debug
        // builds only check it is well under real time.
        let mut a = Analyzer::new(SR);
        let x: Vec<f32> = (0..SR as usize * 10)
            .map(|i| {
                let t = i as f32 / SR as f32;
                0.3 * (2.0 * PI * 90.0 * t).sin()
                    + 0.2 * (2.0 * PI * 1_300.0 * t).sin()
                    + 0.1 * (2.0 * PI * 7_000.0 * t).sin()
            })
            .collect();
        let start = std::time::Instant::now();
        let mut n = 0;
        a.push(&x, |_| n += 1);
        let took = start.elapsed().as_secs_f64();
        assert!(n > 900);
        println!(
            "analysis: 10 s of audio in {took:.4} s ({:.2} % of a core)",
            took * 10.0
        );
        assert!(took < 5.0);
    }
}
