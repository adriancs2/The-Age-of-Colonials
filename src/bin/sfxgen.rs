//! Procedural battle sound generator: `cargo run --bin sfxgen` writes assets/sfx/*.wav
//! (16-bit mono PCM, 22.05 kHz). Everything is synthesized from noise, sines and filters with a
//! fixed seed per file, so the output is deterministic and free of licensing questions.
//! See docs/BATTLE.md ("Sounds").
use std::f32::consts::{PI, TAU};

const SR: f32 = 22050.0;

// ------------------------------------------------------------------ basics
struct Rng(u64);
impl Rng {
    fn new(s: u64) -> Self {
        Rng(s.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn u(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn r(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.u()
    }
    fn n(&mut self) -> f32 {
        self.u() * 2.0 - 1.0
    }
}

fn ns(t: f32) -> usize {
    (t.max(0.0) * SR) as usize
}

/// A mixing bus.
struct Track(Vec<f32>);
impl Track {
    fn new(sec: f32) -> Self {
        Track(vec![0.0; ns(sec)])
    }
    fn add(&mut self, t: f32, s: &[f32], g: f32) {
        let o = ns(t);
        for (i, v) in s.iter().enumerate() {
            if let Some(d) = self.0.get_mut(o + i) {
                *d += v * g;
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Ft {
    Lp,
    Hp,
    Bp,
}

#[derive(Clone, Copy, Default)]
struct Bq {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}
impl Bq {
    fn new(t: Ft, f: f32, q: f32) -> Self {
        let mut b = Bq::default();
        b.set(t, f, q);
        b
    }
    /// RBJ cookbook; Bp is the constant 0 dB peak form.
    fn set(&mut self, t: Ft, f: f32, q: f32) {
        let w = TAU * f.clamp(15.0, SR * 0.45) / SR;
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q.max(0.1));
        let a0 = 1.0 + al;
        let (b0, b1, b2) = match t {
            Ft::Lp => ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0),
            Ft::Hp => ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0),
            Ft::Bp => (al, 0.0, -al),
        };
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = -2.0 * c / a0;
        self.a2 = (1.0 - al) / a0;
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

fn filt(mut s: Vec<f32>, t: Ft, f: f32, q: f32) -> Vec<f32> {
    let mut b = Bq::new(t, f, q);
    for v in s.iter_mut() {
        *v = b.run(*v);
    }
    s
}

/// Filter whose cutoff glides exponentially from f0 to f1 over the buffer.
fn sweep(mut s: Vec<f32>, t: Ft, f0: f32, f1: f32, q: f32) -> Vec<f32> {
    let n = s.len().max(1) as f32;
    let mut b = Bq::new(t, f0, q);
    for (i, v) in s.iter_mut().enumerate() {
        if i % 16 == 0 {
            b.set(t, f0 * (f1 / f0).powf(i as f32 / n), q);
        }
        *v = b.run(*v);
    }
    s
}

fn noise(r: &mut Rng, dur: f32) -> Vec<f32> {
    (0..ns(dur)).map(|_| r.n()).collect()
}

/// Linear attack `a`, then exponential decay with time constant `d`.
fn env(mut s: Vec<f32>, a: f32, d: f32) -> Vec<f32> {
    for (i, v) in s.iter_mut().enumerate() {
        let t = i as f32 / SR;
        *v *= if t < a { t / a } else { (-(t - a) / d).exp() };
    }
    s
}

fn gain(mut s: Vec<f32>, g: f32) -> Vec<f32> {
    s.iter_mut().for_each(|v| *v *= g);
    s
}

fn mix(a: Vec<f32>, b: &[f32], g: f32) -> Vec<f32> {
    let mut t = Track(a);
    if t.0.len() < b.len() {
        t.0.resize(b.len(), 0.0);
    }
    t.add(0.0, b, g);
    t.0
}

/// Sine gliding from f0 to f1 (exponential), decaying with time constant d.
fn tone(f0: f32, f1: f32, dur: f32, d: f32) -> Vec<f32> {
    let n = ns(dur);
    let mut ph = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / SR;
            let f = f0 * (f1 / f0).powf(i as f32 / n as f32);
            ph += TAU * f / SR;
            ph.sin() * (-t / d).exp() * (t / 0.002).min(1.0)
        })
        .collect()
}

/// Inharmonic struck-metal partials: (freq, amp, decay).
fn modes(p: &[(f32, f32, f32)], dur: f32) -> Vec<f32> {
    (0..ns(dur))
        .map(|i| {
            let t = i as f32 / SR;
            p.iter().map(|&(f, a, d)| (TAU * f * t).sin() * a * (-t / d).exp()).sum::<f32>() * (t / 0.0008).min(1.0)
        })
        .collect()
}

/// Small outdoor space: 4 damped combs + 2 allpasses, returns dry + wet (tail extended).
fn space(s: Vec<f32>, wet: f32, size: f32, fb: f32) -> Vec<f32> {
    let tail = ns(1.2 * size + 0.3);
    let mut x = s.clone();
    x.resize(s.len() + tail, 0.0);
    let n = x.len();
    let mut out = vec![0.0f32; n];
    for d in [1557.0, 1617.0, 1491.0, 1422.0] {
        let dl = (d * 0.5 * size) as usize;
        let mut buf = vec![0.0f32; dl.max(1)];
        let (mut k, mut lp) = (0, 0.0f32);
        for i in 0..n {
            let y = buf[k];
            lp = lp * 0.4 + y * 0.6;
            buf[k] = x[i] + lp * fb;
            k = (k + 1) % buf.len();
            out[i] += y * 0.25;
        }
    }
    for d in [225usize, 556] {
        let mut buf = vec![0.0f32; d / 2];
        let mut k = 0;
        for v in out.iter_mut() {
            let b = buf[k];
            let y = -*v + b;
            buf[k] = *v + b * 0.5;
            k = (k + 1) % buf.len();
            *v = y;
        }
    }
    let out = filt(out, Ft::Lp, 3500.0, 0.7);
    x.iter().zip(out.iter()).map(|(d, w)| d + w * wet).collect()
}

// ------------------------------------------------------------------ voices
/// Formant synthesis: Rosenberg glottal pulses (differentiated for lip radiation) through three
/// parallel resonators, plus breath noise through the same formants.
/// `f0(t)` and `amp(t)` take normalised time 0..1; `vow(t)` gives formant freqs.
struct Voice<'a> {
    dur: f32,
    f0: &'a dyn Fn(f32) -> f32,
    amp: &'a dyn Fn(f32) -> f32,
    vow: &'a dyn Fn(f32) -> [f32; 3],
    bw: [f32; 3],
    open: f32,
    breath: f32,
    rough: f32,
}

fn voice(r: &mut Rng, v: &Voice) -> Vec<f32> {
    let n = ns(v.dur);
    let mut fl = [Bq::default(); 3];
    let mut fb = [Bq::default(); 3];
    let mut ph = 0.0f32;
    let (mut prev, mut jit, mut shim) = (0.0f32, 0.0f32, 1.0f32);
    let mut out = Vec::with_capacity(n);
    let fg = [1.0, 0.55, 0.28];
    for i in 0..n {
        let tn = i as f32 / n as f32;
        if i % 32 == 0 {
            let fm = (v.vow)(tn);
            for k in 0..3 {
                fl[k].set(Ft::Bp, fm[k], fm[k] / v.bw[k]);
                fb[k].set(Ft::Bp, fm[k], fm[k] / (v.bw[k] * 1.5));
            }
        }
        let f = (v.f0)(tn) * (1.0 + jit);
        ph += f / SR;
        if ph >= 1.0 {
            ph -= 1.0;
            jit = r.n() * 0.012 * (1.0 + v.rough * 3.0);
            shim = 1.0 - r.u() * v.rough * 0.7;
        }
        let tp = v.open * 0.65;
        let tc = v.open * 0.35;
        let g = if ph < tp {
            0.5 * (1.0 - (PI * ph / tp).cos())
        } else if ph < tp + tc {
            (PI * 0.5 * (ph - tp) / tc).cos()
        } else {
            0.0
        } * shim;
        let src = (g - prev) * 8.0;
        prev = g;
        let br = r.n() * v.breath * (0.4 + g);
        let mut y = 0.0;
        for k in 0..3 {
            y += fl[k].run(src) * fg[k] + fb[k].run(br) * fg[k];
        }
        out.push(y * (v.amp)(tn));
    }
    out
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

const V_A: [f32; 3] = [730.0, 1090.0, 2440.0];
const V_U: [f32; 3] = [320.0, 870.0, 2240.0];
const V_O: [f32; 3] = [570.0, 840.0, 2410.0];
const V_ER: [f32; 3] = [500.0, 1350.0, 1700.0];
const V_AE: [f32; 3] = [660.0, 1700.0, 2400.0];
const MAN_BW: [f32; 3] = [90.0, 120.0, 170.0];

fn env_ar(a: f32, r: f32) -> impl Fn(f32) -> f32 {
    move |t: f32| (t / a).min(1.0) * ((1.0 - t) / r).clamp(0.0, 1.0)
}

/// Pained human cry: pitch jumps up then falls, vowel moves toward a neutral groan.
fn cry(r: &mut Rng, dur: f32, f_start: f32, f_peak: f32, f_end: f32, v0: [f32; 3], v1: [f32; 3], breath: f32, rough: f32) -> Vec<f32> {
    let f0 = move |t: f32| if t < 0.15 { f_start + (f_peak - f_start) * t / 0.15 } else { f_peak * (f_end / f_peak).powf((t - 0.15) / 0.85) };
    let amp = env_ar(0.08, 0.45);
    let vow = move |t: f32| lerp3(v0, v1, t * 1.2);
    let s = voice(r, &Voice { dur, f0: &f0, amp: &amp, vow: &vow, bw: MAN_BW, open: 0.6, breath, rough });
    filt(s, Ft::Hp, 90.0, 0.7)
}

/// Horse whinny: high, rapidly warbling pitch that falls, optionally ending in a low nicker.
fn whinny(r: &mut Rng, dur: f32, f_hi: f32, f_lo: f32, warble: f32, depth: f32, nicker: f32) -> Vec<f32> {
    let f0 = move |t: f32| {
        let base = if t < 0.1 { f_lo + (f_hi - f_lo) * t / 0.1 } else { f_hi * (f_lo / f_hi).powf((t - 0.1) / 0.9) };
        base * (1.0 + depth * (TAU * warble * t * dur).sin() * (t * 4.0).min(1.0))
    };
    let amp = move |t: f32| {
        let e = (t / 0.06).min(1.0) * ((1.0 - t) / 0.3).clamp(0.0, 1.0);
        // nicker: pulsed amplitude toward the end
        let k = ((t - (1.0 - nicker)) / nicker.max(0.01)).clamp(0.0, 1.0);
        e * (1.0 - k * 0.8 * (0.5 + 0.5 * (TAU * 9.0 * t * dur).cos()))
    };
    let vow = |t: f32| lerp3([900.0, 1900.0, 3300.0], [650.0, 1500.0, 2900.0], t);
    let s = voice(r, &Voice { dur, f0: &f0, amp: &amp, vow: &vow, bw: [200.0, 260.0, 400.0], open: 0.35, breath: 0.25, rough: 0.35 });
    let s = filt(s, Ft::Hp, 300.0, 0.7);
    // nasal hiss on top
    let h = env(sweep(noise(r, dur), Ft::Bp, 3000.0, 2000.0, 2.0), 0.05, dur * 0.4);
    mix(s, &h, 0.08)
}

fn snort(r: &mut Rng) -> Vec<f32> {
    let dur = r.r(0.3, 0.45);
    let rate = r.r(24.0, 36.0);
    let s = sweep(noise(r, dur), Ft::Bp, r.r(700.0, 900.0), 350.0, 1.3);
    let s: Vec<f32> = s.iter().enumerate().map(|(i, v)| v * (0.55 + 0.45 * (TAU * rate * i as f32 / SR).sin())).collect();
    env(s, 0.02, dur * 0.35)
}

// ------------------------------------------------------------------ foley pieces
fn boot(r: &mut Rng, weight: f32, grass: f32) -> Vec<f32> {
    let mut s = gain(tone(r.r(75.0, 110.0), 45.0, 0.14, 0.025), 0.6 * weight);
    let scuff = env(filt(noise(r, 0.12), Ft::Bp, r.r(450.0, 900.0), 0.9), 0.004, r.r(0.015, 0.03));
    s = mix(s, &scuff, 0.8 * weight);
    let mut t = Track(s);
    for _ in 0..(4.0 + 8.0 * grass) as usize {
        let g = env(filt(noise(r, 0.006), Ft::Bp, r.r(2500.0, 6000.0), 2.0), 0.0005, 0.0015);
        t.add(r.r(0.0, 0.05), &g, 0.25 * grass);
    }
    t.0
}

fn tink(r: &mut Rng, lo: f32, hi: f32) -> Vec<f32> {
    let f = r.r(lo, hi);
    let d = r.r(0.01, 0.05);
    modes(&[(f, 1.0, d), (f * 2.76, 0.5, d * 0.6), (f * 5.4, 0.25, d * 0.4)], d * 4.0)
}

/// Gear rattle: canteen knocks, buckles, cartridge box.
fn rattle(r: &mut Rng, tr: &mut Track, t0: f32, dur: f32, density: f32, g: f32) {
    let n = (dur * density) as usize;
    for _ in 0..n {
        let t = t0 + r.r(0.0, dur);
        if r.u() < 0.3 {
            let k = env(filt(noise(r, 0.06), Ft::Bp, r.r(450.0, 800.0), 6.0), 0.001, 0.02);
            tr.add(t, &k, g * 1.6);
        } else {
            let k = tink(r, 1400.0, 3200.0);
            tr.add(t, &k, g * r.r(0.3, 1.0));
        }
    }
}

fn snare(r: &mut Rng, accent: f32, far: f32) -> Vec<f32> {
    let head = tone(r.r(180.0, 200.0), 160.0, 0.2, 0.035);
    let wires = env(filt(filt(noise(r, 0.25), Ft::Hp, 1200.0, 0.7), Ft::Lp, 7000.0 - far * 4500.0, 0.7), 0.001, 0.06);
    gain(mix(head, &wires, 0.8), accent)
}

fn thud(r: &mut Rng, size: f32) -> Vec<f32> {
    let low = tone(r.r(55.0, 75.0) / size.sqrt(), 35.0, 0.35, 0.06 * size);
    let body = env(filt(noise(r, 0.25), Ft::Lp, 400.0, 0.8), 0.002, 0.04 * size);
    let cloth = env(filt(noise(r, 0.15), Ft::Bp, 1500.0, 1.0), 0.003, 0.05);
    mix(mix(low, &body, 0.9), &cloth, 0.2)
}

/// Musket clattering to the ground: wood knock + lock/barrel tick, with a bounce.
fn musket_drop(r: &mut Rng, tr: &mut Track, t: f32, g: f32) {
    for (k, dt) in [0.0, r.r(0.09, 0.14)].iter().enumerate() {
        let w = env(filt(noise(r, 0.08), Ft::Bp, r.r(650.0, 1100.0), 7.0), 0.0005, 0.02);
        let m = modes(&[(r.r(2100.0, 2600.0), 1.0, 0.05), (r.r(3700.0, 4200.0), 0.6, 0.03)], 0.15);
        let gg = g * if k == 0 { 1.0 } else { 0.45 };
        tr.add(t + dt, &w, gg * 1.4);
        tr.add(t + dt + 0.004, &m, gg * 0.25);
    }
}

fn hoof(r: &mut Rng, hard: f32) -> Vec<f32> {
    let low = tone(r.r(120.0, 160.0), 75.0, 0.1, 0.02);
    let body = env(filt(noise(r, 0.08), Ft::Bp, r.r(250.0, 450.0), 1.5), 0.001, 0.015);
    let clop = env(filt(noise(r, 0.04), Ft::Bp, r.r(1000.0, 1500.0), 4.0), 0.0005, 0.008);
    mix(mix(gain(low, 0.7), &body, 1.0), &clop, hard)
}

/// Lay hooves into the track following a rhythm pattern (beat offsets within one cycle).
fn hooves(r: &mut Rng, tr: &mut Track, t0: f32, t1: f32, cycle: f32, pat: &[f32], g: f32, hard: f32, ramp: bool) {
    let mut t = t0;
    while t < t1 {
        for &o in pat {
            let tt = t + o + r.r(-0.008, 0.008);
            if tt < t1 {
                let h = hoof(r, hard);
                let rg = if ramp { 0.35 + 0.65 * ((tt - t0) / (t1 - t0)) } else { 1.0 };
                tr.add(tt, &h, g * r.r(0.75, 1.0) * rg);
            }
        }
        t += cycle * r.r(0.97, 1.03);
    }
}

fn jingle(r: &mut Rng, tr: &mut Track, t0: f32, dur: f32, every: f32, g: f32) {
    let mut t = t0;
    while t < t0 + dur {
        for _ in 0..3 {
            let k = tink(r, 2800.0, 5200.0);
            tr.add(t + r.r(0.0, 0.03), &k, g * r.r(0.4, 1.0));
        }
        t += every * r.r(0.85, 1.15);
    }
}

/// Stick-slip friction: an irregular pulse train through wood resonances.
fn creak(r: &mut Rng, dur: f32, rate0: f32, rate1: f32, res: [f32; 2]) -> Vec<f32> {
    let n = ns(dur);
    let mut ph = 0.0f32;
    let mut s = vec![0.0f32; n];
    for (i, v) in s.iter_mut().enumerate() {
        let t = i as f32 / n as f32;
        let rate = rate0 + (rate1 - rate0) * (PI * t).sin();
        ph += rate * (1.0 + r.n() * 0.25) / SR;
        if ph >= 1.0 {
            ph -= 1.0;
            *v = 1.0;
        }
    }
    let a = filt(s.clone(), Ft::Bp, res[0], 6.0);
    let b = filt(s, Ft::Bp, res[1], 8.0);
    let out = mix(a, &b, 0.6);
    out.iter().enumerate().map(|(i, v)| v * (PI * i as f32 / n as f32).sin().powf(0.7) * 4.0).collect()
}

fn clang(r: &mut Rng, base: (f32, f32), len: f32) -> Vec<f32> {
    let base = r.r(base.0, base.1);
    let ratios = [1.0, 2.32, 3.86, 5.31, 7.12];
    let mut p = vec![];
    for (k, q) in ratios.iter().enumerate() {
        let f = base * q * r.r(0.98, 1.02);
        let d = len / (1.0 + k as f32 * 0.7);
        let a = 1.0 / (1.0 + k as f32 * 0.5);
        p.push((f, a, d));
        p.push((f * 1.004, a * 0.5, d)); // beating
    }
    let m = modes(&p, len * 1.6);
    let hit = env(filt(noise(r, 0.02), Ft::Hp, 1500.0, 0.7), 0.0002, 0.003);
    mix(gain(m, 0.5), &hit, 0.8)
}

fn sabre_draw(r: &mut Rng) -> Vec<f32> {
    let d = r.r(0.35, 0.55);
    let s = sweep(noise(r, d), Ft::Bp, r.r(2200.0, 2800.0), r.r(5000.0, 6500.0), 7.0);
    let s: Vec<f32> = s.iter().enumerate().map(|(i, v)| v * (PI * i as f32 / s.len() as f32).sin()).collect();
    let ring = gain(clang(r, (1800.0, 2300.0), 0.25), 0.15);
    let mut t = Track(s);
    t.0.resize(ns(d + 0.5), 0.0);
    t.add(d * 0.9, &ring, 1.0);
    t.0
}

/// Black-powder musket / carbine / pistol shot.
/// `lock`: flintlock click + pan flash before the charge; `far` 0..1; `small` for pistols.
fn shot(r: &mut Rng, lock: bool, far: f32, small: f32) -> Vec<f32> {
    let mut tr = Track::new(2.6);
    let mut t = 0.0;
    if lock {
        let click = mix(env(filt(noise(r, 0.01), Ft::Hp, 2500.0, 0.7), 0.0002, 0.0015), &modes(&[(r.r(2900.0, 3400.0), 1.0, 0.012), (r.r(4500.0, 5000.0), 0.6, 0.008)], 0.05), 0.4);
        tr.add(0.0, &click, 0.35 * (1.0 - far * 0.6));
        let flash = env(sweep(noise(r, 0.07), Ft::Bp, 700.0, 2600.0, 1.2), 0.006, 0.018);
        tr.add(0.015, &flash, 0.45 * (1.0 - far * 0.5));
        t = r.r(0.06, 0.16); // ignition delay of the main charge
    }
    let bright = 8000.0 * (1.0 - far * 0.75);
    let crack = env(filt(noise(r, 0.012), Ft::Lp, bright, 0.7), 0.0002, 0.0025 * (1.0 + small));
    tr.add(t, &crack, 1.0 - far * 0.5);
    let body = env(sweep(noise(r, 0.35), Ft::Lp, bright * 0.4, 350.0, 0.8), 0.0005, 0.05 * (1.0 - small * 0.5));
    tr.add(t, &body, 0.9);
    let thump = tone(r.r(80.0, 100.0) * (1.0 + small), 45.0, 0.3, 0.06);
    tr.add(t, &thump, 0.7 * (1.0 - small * 0.5));
    let tail = env(filt(noise(r, 2.0), Ft::Lp, r.r(500.0, 800.0), 0.7), 0.03, 0.45 * (1.0 + far));
    tr.add(t + 0.02, &tail, 0.14);
    tr.0
}

fn cannon(r: &mut Rng, cal: f32, far: f32) -> Vec<f32> {
    let len = 2.5 + cal * 1.5;
    let mut tr = Track::new(len);
    let boom: Vec<f32> = tone(r.r(70.0, 85.0) / cal.sqrt(), 28.0, 1.5, 0.25 * cal).iter().map(|v| (v * 2.5).tanh()).collect();
    tr.add(0.0, &boom, 1.0);
    let blast = env(sweep(noise(r, 0.8), Ft::Lp, 4500.0 * (1.0 - far * 0.6), 250.0, 0.8), 0.001, 0.08 * cal);
    tr.add(0.0, &blast, 1.0);
    let crack = env(filt(noise(r, 0.015), Ft::Hp, 800.0, 0.7), 0.0002, 0.003);
    tr.add(0.0, &crack, 0.6 / cal * (1.0 - far));
    let rumble = env(filt(noise(r, len), Ft::Lp, 160.0, 0.9), 0.06, 0.8 * cal);
    tr.add(0.01, &rumble, 0.9);
    let sub = env(filt(noise(r, len), Ft::Lp, 60.0, 1.0), 0.1, 1.0 * cal);
    tr.add(0.02, &sub, 1.4);
    // echoes off woods / hills
    for (dt, g) in [(r.r(0.35, 0.6), 0.3), (r.r(0.9, 1.4), 0.16)] {
        let e = env(filt(noise(r, 1.5), Ft::Lp, 450.0, 0.8), 0.02, 0.25 * cal);
        tr.add(dt, &e, g);
    }
    tr.0
}

fn whistle(r: &mut Rng, dur: f32) -> Vec<f32> {
    let t = tone(r.r(1700.0, 2000.0), r.r(700.0, 900.0), dur, 100.0);
    let n = sweep(noise(r, dur), Ft::Bp, 2400.0, 900.0, 4.0);
    let s = mix(gain(t, 0.4), &n, 0.6);
    s.iter().enumerate().map(|(i, v)| v * (i as f32 / s.len() as f32).powf(1.5)).collect()
}

fn splinter(r: &mut Rng, tr: &mut Track, t0: f32, dur: f32, n: usize, g: f32) {
    for k in 0..n {
        let t = t0 + dur * (k as f32 / n as f32).powf(1.8);
        let c = env(filt(noise(r, 0.05), Ft::Bp, r.r(900.0, 3500.0), 1.5), 0.0003, r.r(0.004, 0.015));
        tr.add(t, &c, g * r.r(0.3, 1.0) * (1.0 - k as f32 / n as f32 * 0.6));
    }
    let big = env(filt(noise(r, 0.2), Ft::Bp, 600.0, 1.0), 0.0005, 0.04);
    tr.add(t0, &big, g * 1.2);
}

fn debris(r: &mut Rng, tr: &mut Track, t0: f32, t1: f32, n: usize, g: f32) {
    for _ in 0..n {
        let t = r.r(t0, t1);
        let s = r.r(0.4, 1.2);
        let th = thud(r, s);
        tr.add(t, &th, g * r.r(0.3, 0.9));
        if r.u() < 0.4 {
            let k = tink(r, 800.0, 2200.0);
            tr.add(t, &k, g * 0.3);
        }
    }
}

// ------------------------------------------------------------------ slots
fn infantry_walk(v: u32, r: &mut Rng) -> Vec<f32> {
    let (dur, period, men, grass, rat, drum) = match v {
        1 => (2.0, 0.5, 8, 1.0, 6.0, 0),
        2 => (1.6, 0.42, 10, 0.3, 12.0, 0),
        3 => (2.0, 0.52, 7, 0.8, 5.0, 1),
        _ => (2.2, 0.6, 5, 0.6, 4.0, 2),
    };
    let mut tr = Track::new(dur);
    let mut t = 0.05;
    let mut k = 0;
    while t < dur - 0.1 {
        let w = if k % 2 == 0 { 1.0 } else { 0.8 };
        for _ in 0..men {
            let wr = w * r.r(0.6, 1.0);
            let b = boot(r, wr, grass);
            tr.add(t + r.r(-0.03, 0.03) + if v == 2 { r.r(0.0, 0.03) } else { 0.0 }, &b, 0.5);
        }
        t += period * r.r(0.98, 1.02);
        k += 1;
    }
    rattle(r, &mut tr, 0.0, dur, rat, 0.12);
    match drum {
        1 => {
            // distant drum: flam on the beat, two taps between
            let mut t = 0.05;
            while t < dur - 0.2 {
                for (o, a) in [(-0.025, 0.4), (0.0, 1.0), (period * 0.5, 0.55), (period * 0.75, 0.5)] {
                    let s = snare(r, a, 0.8);
                    tr.add(t + o + 0.03, &s, 0.25);
                }
                t += period * 2.0;
            }
        }
        2 => {
            // closer drum: a short roll into the beat
            let mut t = 0.05;
            while t < dur - 0.3 {
                for j in 0..6 {
                    let s = snare(r, 0.25 + j as f32 * 0.05, 0.3);
                    tr.add(t + j as f32 * 0.045, &s, 0.3);
                }
                let s = snare(r, 1.0, 0.3);
                tr.add(t + 0.3, &s, 0.4);
                t += period * 2.0;
            }
        }
        _ => {}
    }
    space(tr.0, 0.15, 0.8, 0.5)
}

fn infantry_attack(v: u32, r: &mut Rng) -> Vec<f32> {
    let mut tr = Track::new(3.2);
    match v {
        1 => {
            // tight company volley
            for _ in 0..8 {
                let far = r.r(0.0, 0.4);
                let s = shot(r, true, far, 0.0);
                tr.add(r.r(0.0, 0.12), &s, 0.5);
            }
        }
        2 => {
            // ragged, rippling volley down the line
            for k in 0..14 {
                let far = 0.1 + k as f32 * 0.05;
                let lk = r.u() < 0.5;
                let s = shot(r, lk, far.min(0.9), 0.0);
                tr.add(k as f32 * r.r(0.04, 0.08), &s, 0.45);
            }
        }
        3 => {
            // single close musket: clear lock, flash, crack, echo off the treeline
            let s = shot(r, true, 0.0, 0.0);
            tr.add(0.0, &s, 1.0);
            let e = filt(s.clone(), Ft::Lp, 1500.0, 0.7);
            tr.add(0.38, &e, 0.25);
            tr.add(0.9, &filt(e, Ft::Lp, 900.0, 0.7), 0.12);
        }
        _ => {
            // two ranks: front rank fires, rear rank half a second later
            for k in 0..6 {
                let fr = r.r(0.0, 0.3);
                let s = shot(r, true, fr, 0.0);
                tr.add(k as f32 * 0.012 + r.r(0.0, 0.05), &s, 0.5);
            }
            for k in 0..6 {
                let fr = r.r(0.3, 0.6);
                let s = shot(r, false, fr, 0.0);
                tr.add(0.55 + k as f32 * 0.02 + r.r(0.0, 0.08), &s, 0.45);
            }
        }
    }
    space(tr.0, 0.35, 1.3, 0.72)
}

fn infantry_die(v: u32, r: &mut Rng) -> Vec<f32> {
    let mut tr = Track::new(2.0);
    match v {
        1 => {
            let c = cry(r, 0.55, 170.0, 265.0, 140.0, V_A, V_ER, 0.08, 0.2);
            tr.add(0.0, &c, 1.0);
            musket_drop(r, &mut tr, 0.55, 0.5);
            let th = thud(r, 1.0);
            tr.add(0.68, &th, 0.9);
        }
        2 => {
            let th = thud(r, 1.2);
            tr.add(0.0, &th, 0.9);
            musket_drop(r, &mut tr, 0.08, 0.45);
            let c = cry(r, 1.2, 110.0, 122.0, 82.0, V_U, V_O, 0.3, 0.6);
            tr.add(0.3, &c, 0.8);
        }
        3 => {
            // sharp gasp (inhaled breath), then "ohh"
            let g = env(sweep(noise(r, 0.25), Ft::Bp, 1200.0, 1800.0, 2.0), 0.08, 0.06);
            tr.add(0.0, &g, 0.35);
            let c = cry(r, 0.7, 190.0, 215.0, 150.0, V_O, V_U, 0.15, 0.25);
            tr.add(0.22, &c, 1.0);
            let th = thud(r, 0.9);
            tr.add(0.95, &th, 0.8);
            musket_drop(r, &mut tr, 1.0, 0.4);
        }
        _ => {
            let c = cry(r, 0.5, 230.0, 240.0, 120.0, V_AE, V_ER, 0.2, 0.8);
            tr.add(0.0, &c, 1.0);
            let k = thud(r, 0.7);
            tr.add(0.45, &k, 0.6); // knees
            let b = thud(r, 1.3);
            tr.add(0.75, &b, 1.0); // body
            musket_drop(r, &mut tr, 0.5, 0.55);
        }
    }
    space(tr.0, 0.12, 0.7, 0.5)
}

fn cavalry_walk(v: u32, r: &mut Rng) -> Vec<f32> {
    let dur = 2.0;
    let mut tr = Track::new(dur + 0.5);
    match v {
        1 => {
            // trot, two horses (two-beat, diagonal pairs nearly together)
            hooves(r, &mut tr, 0.05, dur, 0.34, &[0.0, 0.015, 0.17, 0.185], 0.6, 0.5, false);
            hooves(r, &mut tr, 0.12, dur, 0.35, &[0.0, 0.02, 0.175, 0.19], 0.45, 0.4, false);
            jingle(r, &mut tr, 0.05, dur, 0.17, 0.08);
        }
        2 => {
            // canter: three beats then a pause, one horse; snort at the end
            hooves(r, &mut tr, 0.05, dur - 0.3, 0.46, &[0.0, 0.11, 0.2], 0.8, 0.7, false);
            jingle(r, &mut tr, 0.05, dur - 0.3, 0.23, 0.06);
            let s = snort(r);
            tr.add(dur - 0.35, &s, 0.6);
        }
        3 => {
            // walk: four even beats, several horses out of step, a snort in the middle
            for h in 0..3 {
                hooves(r, &mut tr, 0.05 + h as f32 * 0.09, dur, 1.0, &[0.0, 0.25, 0.5, 0.75], 0.45, 0.3, false);
            }
            jingle(r, &mut tr, 0.1, dur, 0.5, 0.05);
            let s = snort(r);
            tr.add(0.7, &s, 0.45);
        }
        _ => {
            // brisk trot on a hard road with heavy tack and saddle leather creak
            hooves(r, &mut tr, 0.05, dur, 0.3, &[0.0, 0.012, 0.15, 0.162], 0.6, 1.2, false);
            jingle(r, &mut tr, 0.05, dur, 0.15, 0.12);
            for k in 0..3 {
                let c = creak(r, 0.2, 260.0, 360.0, [900.0, 1700.0]);
                tr.add(0.3 + k as f32 * 0.6, &c, 0.05);
            }
        }
    }
    space(tr.0, 0.15, 0.8, 0.5)
}

fn cavalry_attack(v: u32, r: &mut Rng) -> Vec<f32> {
    let mut tr = Track::new(2.6);
    let gallop = [0.0, 0.06, 0.15, 0.21];
    match v {
        1 => {
            hooves(r, &mut tr, 0.0, 2.2, 0.36, &gallop, 0.6, 0.6, true);
            hooves(r, &mut tr, 0.1, 2.2, 0.37, &gallop, 0.45, 0.5, true);
            let d = sabre_draw(r);
            tr.add(0.15, &d, 0.5);
            let f0 = |t: f32| 190.0 + 40.0 * (PI * t).sin();
            let amp = env_ar(0.1, 0.3);
            let vow = |t: f32| lerp3(V_U, V_A, t * 3.0);
            let s = voice(r, &Voice { dur: 0.8, f0: &f0, amp: &amp, vow: &vow, bw: MAN_BW, open: 0.55, breath: 0.15, rough: 0.4 });
            tr.add(0.7, &s, 0.4);
            let c = clang(r, (950.0, 1250.0), 0.6);
            tr.add(1.55, &c, 0.8);
        }
        2 => {
            hooves(r, &mut tr, 0.0, 2.4, 0.37, &gallop, 0.6, 0.6, false);
            let s = shot(r, true, 0.1, 0.4); // carbine
            tr.add(0.8, &s, 0.9);
        }
        3 => {
            hooves(r, &mut tr, 0.0, 2.4, 0.38, &gallop, 0.5, 0.5, false);
            for (k, t) in [0.4, 0.95, 1.25].iter().enumerate() {
                let c = clang(r, (800.0, 1500.0), 0.4 + k as f32 * 0.1);
                tr.add(*t, &c, 0.7);
            }
        }
        _ => {
            let s = shot(r, true, 0.0, 1.0); // pistol
            tr.add(0.0, &s, 0.9);
            let c = clang(r, (1000.0, 1300.0), 0.7);
            tr.add(0.75, &c, 0.8);
            let n = snort(r);
            tr.add(1.4, &n, 0.5);
            hooves(r, &mut tr, 0.5, 2.0, 0.36, &gallop, 0.35, 0.5, false);
        }
    }
    space(tr.0, 0.2, 1.0, 0.6)
}

fn cavalry_die(v: u32, r: &mut Rng) -> Vec<f32> {
    let mut tr = Track::new(2.4);
    match v {
        1 => {
            let w = whinny(r, 1.2, 1050.0, 600.0, 12.0, 0.08, 0.05);
            tr.add(0.0, &w, 1.0);
            let t = thud(r, 1.0);
            tr.add(1.1, &t, 0.7); // rider
            let h = thud(r, 2.5);
            tr.add(1.3, &h, 1.1); // horse
            jingle(r, &mut tr, 1.3, 0.3, 0.1, 0.1);
        }
        2 => {
            let w = whinny(r, 0.6, 1300.0, 900.0, 16.0, 0.05, 0.0);
            tr.add(0.0, &w, 1.0);
            let s = snort(r);
            tr.add(0.65, &s, 0.6);
            let h = thud(r, 2.8);
            tr.add(0.9, &h, 1.1);
            debris(r, &mut tr, 0.95, 1.3, 3, 0.4);
        }
        3 => {
            let w = whinny(r, 1.5, 900.0, 300.0, 10.0, 0.1, 0.4);
            tr.add(0.0, &w, 1.0);
            let c = cry(r, 0.45, 180.0, 230.0, 150.0, V_A, V_ER, 0.1, 0.3);
            tr.add(0.5, &c, 0.5);
            let h = thud(r, 2.2);
            tr.add(1.5, &h, 1.0);
        }
        _ => {
            let h = thud(r, 2.6);
            tr.add(0.0, &h, 1.1);
            jingle(r, &mut tr, 0.0, 0.25, 0.08, 0.12);
            let t = thud(r, 1.0);
            tr.add(0.18, &t, 0.7);
            let w = whinny(r, 1.1, 650.0, 280.0, 8.0, 0.06, 0.6);
            tr.add(0.45, &w, 0.9);
        }
    }
    space(tr.0, 0.15, 0.8, 0.55)
}

fn artillery_walk(v: u32, r: &mut Rng) -> Vec<f32> {
    let dur = 2.2;
    let mut tr = Track::new(dur);
    let rum = |r: &mut Rng, f: f32| -> Vec<f32> {
        let n = filt(noise(r, dur), Ft::Lp, f, 1.0);
        n.iter().enumerate().map(|(i, v)| v * (PI * i as f32 / ns(dur) as f32).sin().powf(0.4)).collect()
    };
    match v {
        1 => {
            let s = rum(r, 120.0);
            tr.add(0.0, &s, 1.6);
            for k in 0..2 {
                let c = creak(r, 0.7, 70.0, 180.0, [520.0, 1300.0]);
                tr.add(0.15 + k as f32 * 0.95, &c, 0.25);
            }
            rattle(r, &mut tr, 0.0, dur, 10.0, 0.08);
        }
        2 => {
            let s = rum(r, 100.0);
            tr.add(0.0, &s, 1.4);
            for h in 0..2 {
                hooves(r, &mut tr, 0.05 + h as f32 * 0.13, dur, 1.1, &[0.0, 0.27, 0.55, 0.82], 0.35, 0.3, false);
            }
            jingle(r, &mut tr, 0.0, dur, 0.3, 0.07);
            let f0 = |t: f32| 140.0 - 30.0 * t;
            let amp = env_ar(0.1, 0.5);
            let vow = |_t: f32| V_U;
            let s = voice(r, &Voice { dur: 0.3, f0: &f0, amp: &amp, vow: &vow, bw: MAN_BW, open: 0.6, breath: 0.2, rough: 0.3 });
            tr.add(0.6, &s, 0.35); // driver's "hup"
        }
        3 => {
            let s = rum(r, 80.0);
            tr.add(0.0, &s, 2.0);
            for t in [0.35, 1.2, 1.7] {
                let k = env(filt(noise(r, 0.2), Ft::Bp, r.r(250.0, 400.0), 3.0), 0.001, 0.05);
                tr.add(t, &k, 0.8); // wheel dropping into a rut
                let th = thud(r, 1.5);
                tr.add(t, &th, 0.5);
            }
            let c = creak(r, 1.0, 50.0, 120.0, [430.0, 1050.0]);
            tr.add(0.4, &c, 0.25);
            for t in [0.15, 1.1] {
                let f0 = |x: f32| 115.0 + 20.0 * (PI * x).sin();
                let amp = env_ar(0.2, 0.4);
                let vow = |x: f32| lerp3(V_ER, V_U, x);
                let s = voice(r, &Voice { dur: 0.45, f0: &f0, amp: &amp, vow: &vow, bw: MAN_BW, open: 0.6, breath: 0.4, rough: 0.6 });
                tr.add(t, &s, 0.3); // crew heaving
            }
        }
        _ => {
            let s = rum(r, 160.0);
            tr.add(0.0, &s, 1.2);
            let c = creak(r, 1.6, 150.0, 300.0, [800.0, 1900.0]);
            tr.add(0.2, &c, 0.15);
            hooves(r, &mut tr, 0.05, dur, 0.34, &[0.0, 0.015, 0.17, 0.185], 0.4, 0.5, false);
            rattle(r, &mut tr, 0.0, dur, 22.0, 0.08); // rattling limber
        }
    }
    space(tr.0, 0.12, 0.8, 0.5)
}

fn artillery_attack(v: u32, r: &mut Rng) -> Vec<f32> {
    let mut tr = Track::new(5.0);
    match v {
        1 => {
            let s = cannon(r, 0.85, 0.0);
            tr.add(0.0, &s, 1.0);
        }
        2 => {
            let s = cannon(r, 1.45, 0.0);
            tr.add(0.0, &s, 1.0);
        }
        3 => {
            let s = cannon(r, 0.55, 0.1);
            tr.add(0.0, &s, 1.0);
            let w = whistle(r, 0.9);
            tr.add(0.6, &w, 0.12);
            let imp = cannon(r, 0.9, 0.9);
            tr.add(1.5, &filt(imp, Ft::Lp, 300.0, 0.7), 0.35);
        }
        _ => {
            let a = cannon(r, 1.0, 0.0);
            tr.add(0.0, &a, 0.9);
            let b = cannon(r, 0.75, 0.5);
            tr.add(0.4, &b, 0.6);
        }
    }
    space(tr.0, 0.3, 1.5, 0.75)
}

fn artillery_die(v: u32, r: &mut Rng) -> Vec<f32> {
    let mut tr = Track::new(4.0);
    match v {
        1 => {
            let e = cannon(r, 1.2, 0.0);
            tr.add(0.0, &e, 0.9);
            splinter(r, &mut tr, 0.01, 0.3, 30, 0.5);
            debris(r, &mut tr, 0.4, 1.6, 8, 0.4);
            let c = cry(r, 0.6, 200.0, 250.0, 140.0, V_A, V_ER, 0.15, 0.3);
            tr.add(1.0, &c, 0.4);
        }
        2 => {
            // carriage collapses: cracking timber, the barrel drops and rings
            splinter(r, &mut tr, 0.0, 0.5, 40, 0.7);
            let c1 = clang(r, (240.0, 300.0), 1.2);
            tr.add(0.45, &c1, 0.7);
            let th = thud(r, 2.5);
            tr.add(0.45, &th, 1.0);
            let c2 = clang(r, (240.0, 300.0), 0.6);
            tr.add(0.7, &c2, 0.35);
            let g = cry(r, 1.0, 120.0, 135.0, 90.0, V_U, V_O, 0.3, 0.5);
            tr.add(1.2, &g, 0.5);
        }
        3 => {
            // the limber's powder goes up: big blast, crackle, long rumble
            let e = cannon(r, 1.6, 0.0);
            tr.add(0.0, &e, 1.0);
            let e2 = cannon(r, 1.1, 0.2);
            tr.add(0.12, &e2, 0.6);
            for _ in 0..40 {
                let t = r.r(0.2, 1.8);
                let c = env(filt(noise(r, 0.02), Ft::Hp, 1500.0, 0.7), 0.0002, 0.003);
                tr.add(t, &c, r.r(0.05, 0.2));
            }
            debris(r, &mut tr, 0.6, 2.2, 10, 0.35);
            let c = cry(r, 0.5, 220.0, 240.0, 160.0, V_A, V_ER, 0.1, 0.2);
            tr.add(1.9, &filt(c, Ft::Lp, 1500.0, 0.7), 0.25);
        }
        _ => {
            // struck by roundshot: impact, timber, ringing iron, two shouts
            let i = cannon(r, 0.7, 0.4);
            tr.add(0.0, &i, 0.6);
            splinter(r, &mut tr, 0.0, 0.25, 25, 0.6);
            let c = clang(r, (320.0, 380.0), 1.0);
            tr.add(0.02, &c, 0.6);
            let a = cry(r, 0.4, 210.0, 260.0, 170.0, V_AE, V_A, 0.1, 0.2);
            tr.add(0.6, &a, 0.4);
            let b = cry(r, 0.6, 160.0, 190.0, 110.0, V_A, V_ER, 0.2, 0.5);
            tr.add(0.95, &b, 0.4);
            debris(r, &mut tr, 0.3, 1.2, 5, 0.35);
        }
    }
    space(tr.0, 0.2, 1.0, 0.6)
}

/// One steel blade's ringing: inharmonic bar-like partials with slight detune beating.
fn blade(r: &mut Rng, base: f32, len: f32) -> Vec<f32> {
    // free-free bar ratios (1, 2.76, 5.40, 8.93) plus plate-ish extras, jittered
    let ratios = [1.0, 2.76, 4.13, 5.40, 7.02, 8.93];
    let mut p = vec![];
    for (k, q) in ratios.iter().enumerate() {
        let f = base * q * r.r(0.97, 1.03);
        if f > SR * 0.45 {
            continue;
        }
        let d = len * r.r(0.6, 1.1) / (1.0 + k as f32 * 0.45);
        let a = r.r(0.5, 1.0) / (1.0 + k as f32 * 0.35);
        p.push((f, a, d));
        p.push((f * r.r(1.002, 1.007), a * 0.4, d * 0.8));
    }
    modes(&p, len * 1.8)
}

/// Sabre / bayonet clash: swish, sharp steel transient, two blades ringing, short scrape.
fn melee_strike(v: u32, r: &mut Rng) -> Vec<f32> {
    let mut tr = Track::new(1.6);
    // swish of the swing before contact
    let sw_d = r.r(0.09, 0.16) + v as f32 * 0.01;
    let sw = sweep(noise(r, sw_d), Ft::Bp, r.r(700.0, 1100.0), r.r(2600.0, 3800.0), 2.5);
    let sw: Vec<f32> = sw.iter().enumerate().map(|(i, x)| x * (i as f32 / sw.len() as f32).powf(1.6)).collect();
    tr.add(0.0, &sw, 0.25);
    let t0 = sw_d;
    // contact transient: very short bright click + metallic noise burst
    let click = env(filt(noise(r, 0.012), Ft::Hp, 3000.0, 0.7), 0.0001, 0.0015);
    tr.add(t0, &click, 1.2);
    let burst = env(filt(noise(r, 0.06), Ft::Bp, r.r(4000.0, 6000.0), 1.5), 0.0003, 0.012);
    tr.add(t0, &burst, 0.6);
    // the two blades ring (different lengths/masses) ~0.4-0.8 s
    let len = [0.55, 0.42, 0.7, 0.5][(v as usize - 1) % 4] * r.r(0.9, 1.1);
    let (f1, f2) = (r.r(1150.0, 1600.0), r.r(1700.0, 2400.0));
    let b1 = blade(r, f1, len);
    let b2 = blade(r, f2, len * 0.7);
    tr.add(t0, &b1, 0.35);
    tr.add(t0 + r.r(0.0, 0.004), &b2, 0.25);
    // blade sliding along blade after the hit (variants 2 and 4 longer), or a second tick
    let sc_d = if v % 2 == 0 { r.r(0.12, 0.2) } else { r.r(0.05, 0.09) };
    let sc = sweep(noise(r, sc_d), Ft::Bp, r.r(3500.0, 4500.0), r.r(2000.0, 2800.0), 6.0);
    let sc: Vec<f32> = sc.iter().enumerate().map(|(i, x)| x * (PI * i as f32 / sc.len() as f32).sin() * (1.0 + 0.6 * (TAU * 55.0 * i as f32 / SR).sin())).collect();
    tr.add(t0 + 0.015, &sc, 0.22);
    if v == 3 {
        // quick parry-riposte: a softer second contact
        let t1 = t0 + r.r(0.16, 0.22);
        tr.add(t1, &click, 0.5);
        let f3 = r.r(1300.0, 1900.0);
        tr.add(t1, &blade(r, f3, len * 0.5), 0.15);
    }
    space(tr.0, 0.18, 0.6, 0.55)
}

// ------------------------------------------------------------------ output
/// DC removal, loudness match (loudest 300 ms window to ~-15 dBFS RMS), soft-knee limit,
/// peak normalise to -1 dBFS, trim the silent tail, fade in/out.
fn finish(s: Vec<f32>) -> Vec<f32> {
    let mut s = filt(s, Ft::Hp, 25.0, 0.7);
    let w = ns(0.3);
    let mut best = 0.0f32;
    let mut acc = 0.0f32;
    for i in 0..s.len() {
        acc += s[i] * s[i];
        if i >= w {
            acc -= s[i - w] * s[i - w];
        }
        best = best.max(acc);
    }
    let rms = (best / w as f32).sqrt().max(1e-6);
    let g = 0.18 / rms;
    for v in s.iter_mut() {
        let x = *v * g;
        let a = x.abs();
        *v = if a > 0.6 { x.signum() * (0.6 + 0.4 * ((a - 0.6) / 0.4).tanh()) } else { x };
    }
    let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
    let g = 0.891 / peak;
    s.iter_mut().for_each(|v| *v *= g);
    // trim below -60 dB at the end
    let end = s.iter().rposition(|v| v.abs() > 0.001).unwrap_or(0) + 1;
    s.truncate((end + ns(0.05)).min(s.len()));
    let n = s.len();
    let (fi, fo) = (ns(0.003), ns(0.04).min(n / 2));
    for i in 0..fi.min(n) {
        s[i] *= i as f32 / fi as f32;
    }
    for i in 0..fo {
        s[n - 1 - i] *= i as f32 / fo as f32;
    }
    s
}

fn write_wav(path: &str, s: &[f32]) -> std::io::Result<()> {
    let data = (s.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&(SR as u32).to_le_bytes());
    b.extend_from_slice(&(SR as u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for v in s {
        b.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    std::fs::write(path, b)
}

fn main() -> std::io::Result<()> {
    type Gen = fn(u32, &mut Rng) -> Vec<f32>;
    let slots: [(&str, Gen); 10] = [
        ("infantry_walk", infantry_walk),
        ("infantry_attack", infantry_attack),
        ("infantry_die", infantry_die),
        ("cavalry_walk", cavalry_walk),
        ("cavalry_attack", cavalry_attack),
        ("cavalry_die", cavalry_die),
        ("artillery_walk", artillery_walk),
        ("artillery_attack", artillery_attack),
        ("artillery_die", artillery_die),
        ("melee_strike", melee_strike),
    ];
    std::fs::create_dir_all("assets/sfx")?;
    for (si, (name, f)) in slots.iter().enumerate() {
        for v in 1..=4u32 {
            let mut r = Rng::new(1000 + si as u64 * 10 + v as u64);
            let s = finish(f(v, &mut r));
            let path = format!("assets/sfx/{name}_{v}.wav");
            write_wav(&path, &s)?;
            if *name == "melee_strike" {
                // also offered in the user's sounds folder (referenced from sounds/sounds.ini)
                std::fs::create_dir_all("sounds")?;
                write_wav(&format!("sounds/{name}_{v}.wav"), &s)?;
            }
            let rms = (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt();
            let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            println!("{path}: {:.2} s, peak {:.1} dBFS, rms {:.1} dBFS", s.len() as f32 / SR, 20.0 * peak.log10(), 20.0 * rms.log10());
        }
    }
    Ok(())
}
