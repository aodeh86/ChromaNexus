//! Light audio analysis: level, peak, 16 log-spaced bands and beat detection.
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

        Features {
            rms,
            level: self.level,
            peak: self.peak,
            bands: self.bands,
            bass: self.bands[..4].iter().sum::<f32>() / 4.0,
            beat,
            beat_strength: strength,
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
