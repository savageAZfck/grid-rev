// GRID-REV HQ demo: procedural soundtrack (pure Rust, std only).
// Writes a 48 kHz stereo 16-bit WAV: warm felt-piano arpeggios, string pad,
// sub bass, plate ticks, scene swells, rewind whoosh and a seal chime.
use std::f32::consts::TAU;
use std::fs::File;
use std::io::Write;

pub const SR: usize = 48000;
pub const DUR: f32 = 20.0;

fn midi(m: f32) -> f32 {
    440.0 * 2.0f32.powf((m - 69.0) / 12.0)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).max(0.0).min(1.0);
    t * t * (3.0 - 2.0 * t)
}

struct Buf {
    l: Vec<f32>,
    r: Vec<f32>,
    seed: u32,
}

impl Buf {
    fn new() -> Buf {
        Buf {
            l: vec![0.0; (SR as f32 * DUR) as usize + 4800],
            r: vec![0.0; (SR as f32 * DUR) as usize + 4800],
            seed: 0x9E37_79B9,
        }
    }
    fn noise(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        ((self.seed & 0xFFFFFF) as f32 / 0xFFFFFF as f32) * 2.0 - 1.0
    }
    #[inline]
    fn pan(&mut self, i: usize, v: f32, pan: f32) {
        if i >= self.l.len() {
            return;
        }
        let p = pan.max(-1.0).min(1.0);
        self.l[i] += v * (0.5 - 0.5 * p).sqrt();
        self.r[i] += v * (0.5 + 0.5 * p).sqrt();
    }
}

fn env_at(t: f32, t0: f32, dur: f32, atk: f32, rel: f32) -> f32 {
    if t < t0 || t > t0 + dur {
        return 0.0;
    }
    smoothstep(t0, t0 + atk, t) * (1.0 - smoothstep(t0 + dur - rel, t0 + dur, t))
}

fn add_pad(buf: &mut Buf, notes: &[f32], t0: f32, dur: f32, amp: f32) {
    let i0 = (t0.max(0.0) * SR as f32) as usize;
    let i1 = (((t0 + dur).min(DUR) * SR as f32) as usize).min(buf.l.len());
    for (ni, &m) in notes.iter().enumerate() {
        let f = midi(m);
        let pan = if ni % 2 == 0 { -0.40 } else { 0.40 };
        for det in 0..2 {
            let df = 1.0 + if det == 0 { -0.0015 } else { 0.0015 };
            let pn = if det == 0 { pan } else { -pan };
            for i in i0..i1 {
                let t = i as f32 / SR as f32;
                let e = env_at(t, t0, dur, 1.3, 1.8) * amp;
                if e <= 0.0 {
                    continue;
                }
                let vib = 1.0 + 0.0032 * (t * 0.21 + ni as f32 * 1.7).sin();
                let ph = TAU * f * df * vib * t;
                let v = (ph.sin() + 0.32 * (2.0 * ph).sin() + 0.10 * (3.0 * ph).sin()) * e;
                buf.pan(i, v, pn);
            }
        }
    }
}

fn add_bass(buf: &mut Buf, m: f32, t0: f32, dur: f32, amp: f32) {
    let f = midi(m);
    let i0 = (t0.max(0.0) * SR as f32) as usize;
    let i1 = (((t0 + dur).min(DUR) * SR as f32) as usize).min(buf.l.len());
    for i in i0..i1 {
        let t = i as f32 / SR as f32;
        let e = env_at(t, t0, dur, 0.10, 0.35) * amp;
        let ph = TAU * f * t;
        let v = (ph.sin() + 0.20 * (2.0 * ph).sin()) * e;
        buf.l[i] += v * 0.70;
        buf.r[i] += v * 0.70;
    }
}

fn add_pluck(buf: &mut Buf, m: f32, t0: f32, amp: f32, pan: f32, decay: f32) {
    let f = midi(m);
    let i0 = (t0 * SR as f32) as usize;
    if i0 >= buf.l.len() {
        return;
    }
    let dur = 1.6f32;
    let i1 = (((t0 + dur) * SR as f32) as usize).min(buf.l.len());
    for i in i0..i1 {
        let dt = i as f32 / SR as f32 - t0;
        let att = smoothstep(0.0, 0.004, dt);
        let e = (-dt / decay).exp() * att;
        let ph = TAU * f * dt;
        // Soft felt-piano tone: fundamental plus gently inharmonic partials.
        let v = (ph.sin()
            + 0.42 * (2.0 * ph).sin() * (-dt / (decay * 0.55)).exp()
            + 0.16 * (3.01 * ph).sin() * (-dt / (decay * 0.35)).exp()
            + 0.07 * (4.02 * ph).sin() * (-dt / (decay * 0.22)).exp())
            * e
            * amp;
        buf.pan(i, v, pan);
    }
}

fn add_tick(buf: &mut Buf, t0: f32, amp: f32, pan: f32) {
    let i0 = (t0 * SR as f32) as usize;
    if i0 >= buf.l.len() {
        return;
    }
    for k in 0..(SR / 25) {
        let dt = k as f32 / SR as f32;
        let e = (-dt / 0.012).exp();
        let n = buf.noise();
        let v = (n * 0.7 + (TAU * 2100.0 * dt).sin() * 0.3) * e * amp;
        buf.pan(i0 + k, v, pan);
    }
}

fn add_boom(buf: &mut Buf, t0: f32, amp: f32) {
    let i0 = (t0 * SR as f32) as usize;
    if i0 >= buf.l.len() {
        return;
    }
    for k in 0..(SR as usize * 2) {
        let dt = k as f32 / SR as f32;
        let e = (-dt / 0.55).exp() * smoothstep(0.0, 0.02, dt);
        let sweep = 76.0 * (-dt * 1.4).exp() + 34.0;
        let v = ((TAU * sweep * dt).sin() * 0.85 + buf.noise() * 0.12 * (-dt / 0.12).exp()) * e * amp;
        buf.l[i0 + k] += v * 0.65;
        buf.r[i0 + k] += v * 0.65;
    }
}

fn add_swell(buf: &mut Buf, t0: f32, t1: f32, amp: f32, pan_swing: f32) {
    let i0 = (t0 * SR as f32) as usize;
    let i1 = ((t1 * SR as f32) as usize).min(buf.l.len());
    let dur = (t1 - t0).max(0.01);
    for i in i0..i1 {
        let x = (i - i0) as f32 / SR as f32 / dur;
        let e = smoothstep(0.0, 0.75, x) * (1.0 - smoothstep(0.93, 1.0, x));
        let f = 320.0 + 1900.0 * x * x;
        let t = i as f32 / SR as f32;
        let v = ((TAU * f * t).sin() * 0.30 + buf.noise() * 0.16) * e * amp;
        buf.pan(i, v, pan_swing * (x * 2.0 - 1.0));
    }
}

fn add_whoosh(buf: &mut Buf, t0: f32, dur: f32, amp: f32, reverse: bool) {
    let i0 = (t0 * SR as f32) as usize;
    let n = (dur * SR as f32) as usize;
    let mut lp = 0.0f32;
    for k in 0..n {
        if i0 + k >= buf.l.len() {
            break;
        }
        let x = k as f32 / n as f32;
        let xx = if reverse { 1.0 - x } else { x };
        let e = smoothstep(0.0, 0.35, x) * (1.0 - smoothstep(0.82, 1.0, x));
        let cut = 0.02 + 0.26 * xx * xx;
        let nz = buf.noise();
        lp += (nz - lp) * cut;
        let v = lp * e * amp;
        let p = if reverse { 0.6 - 1.2 * x } else { -0.6 + 1.2 * x };
        buf.pan(i0 + k, v, p);
    }
}

fn add_chime(buf: &mut Buf, t0: f32, notes: &[f32], amp: f32) {
    for (ni, &m) in notes.iter().enumerate() {
        let f = midi(m);
        let i0 = ((t0 + ni as f32 * 0.06) * SR as f32) as usize;
        if i0 >= buf.l.len() {
            continue;
        }
        let dur = 3.0f32;
        for k in 0..(dur * SR as f32) as usize {
            if i0 + k >= buf.l.len() {
                break;
            }
            let dt = k as f32 / SR as f32;
            let e = (-dt / 1.35).exp() * smoothstep(0.0, 0.006, dt);
            let ph = TAU * f * dt;
            let v = (ph.sin() + 0.34 * (2.76 * ph).sin() * (-dt / 0.55).exp() + 0.14 * (5.40 * ph).sin() * (-dt / 0.25).exp())
                * e
                * amp;
            buf.pan(i0 + k, v, if ni % 2 == 0 { -0.35 } else { 0.35 });
        }
    }
}

pub fn write_wav(path: &str) {
    let mut buf = Buf::new();
    // Scene pads: Dm(add9) -> Bbmaj7 -> Gm9 -> Fmaj7 -> Dm/Bb/F.
    add_pad(&mut buf, &[50.0, 57.0, 62.0, 65.0, 69.0, 76.0], 0.0, 4.6, 0.070);
    add_pad(&mut buf, &[46.0, 53.0, 58.0, 62.0, 69.0, 72.0], 3.8, 4.8, 0.070);
    add_pad(&mut buf, &[43.0, 50.0, 53.0, 58.0, 65.0, 69.0], 7.8, 4.8, 0.078);
    add_pad(&mut buf, &[41.0, 48.0, 53.0, 57.0, 64.0, 67.0], 11.8, 4.8, 0.070);
    add_pad(&mut buf, &[50.0, 57.0, 62.0, 65.0, 69.0], 15.8, 2.6, 0.070);
    add_pad(&mut buf, &[46.0, 53.0, 58.0, 62.0, 65.0], 17.6, 2.4, 0.074);
    add_pad(&mut buf, &[41.0, 48.0, 53.0, 57.0, 60.0, 65.0, 72.0], 18.7, 2.8, 0.080);

    add_bass(&mut buf, 38.0, 0.0, 4.0, 0.11);
    add_bass(&mut buf, 34.0, 4.0, 4.0, 0.11);
    add_bass(&mut buf, 31.0, 8.0, 4.0, 0.12);
    add_bass(&mut buf, 29.0, 12.0, 4.0, 0.11);
    add_bass(&mut buf, 38.0, 16.0, 2.0, 0.12);
    add_bass(&mut buf, 34.0, 18.0, 1.2, 0.12);
    add_bass(&mut buf, 29.0, 19.0, 2.0, 0.13);

    // Felt-piano arpeggios per scene (0.5 s spacing, gentle syncopation).
    let phrases: [(f32, &[f32]); 5] = [
        (0.0, &[62.0, 69.0, 65.0, 76.0, 72.0, 69.0, 76.0, 74.0]),
        (4.0, &[58.0, 65.0, 62.0, 69.0, 72.0, 69.0, 65.0, 74.0]),
        (8.0, &[55.0, 62.0, 58.0, 65.0, 69.0, 67.0, 62.0, 70.0]),
        (12.0, &[57.0, 64.0, 60.0, 67.0, 72.0, 69.0, 64.0, 72.0]),
        (16.0, &[62.0, 69.0, 65.0, 74.0, 72.0, 70.0, 65.0, 69.0]),
    ];
    for (si, &(t0, notes)) in phrases.iter().enumerate() {
        for (k, &m) in notes.iter().enumerate() {
            let tt = t0 + 0.25 + k as f32 * 0.46;
            let amp = if si == 2 { 0.060 } else { 0.080 };
            let pan = if k % 2 == 0 { -0.32 } else { 0.32 };
            add_pluck(&mut buf, m, tt, amp, pan, 0.55 + 0.10 * ((k * 7 + si) % 3) as f32);
        }
    }

    // Page ticks at the start of every plate and small secondary ticks.
    for s in 0..5 {
        add_tick(&mut buf, s as f32 * 4.0, 0.16, 0.0);
        add_tick(&mut buf, s as f32 * 4.0 + 2.0, 0.055, if s % 2 == 0 { 0.35 } else { -0.35 });
    }

    // Plate 2: swell, dark-plate impact and a low tension tone.
    add_swell(&mut buf, 7.1, 8.0, 0.12, 0.5);
    add_boom(&mut buf, 8.0, 0.42);
    // Plate 3: forward riser then rewind whoosh and reversed chime.
    add_swell(&mut buf, 12.3, 13.6, 0.085, -0.4);
    add_whoosh(&mut buf, 13.45, 1.05, 0.20, true);
    add_chime(&mut buf, 13.55, &[76.0, 72.0, 69.0], 0.030);
    // Plate 4: seal chime and closing resolution.
    add_swell(&mut buf, 15.35, 16.0, 0.10, 0.4);
    add_chime(&mut buf, 16.9, &[81.0, 74.0, 69.0], 0.075);
    add_chime(&mut buf, 18.85, &[72.0, 77.0, 81.0, 84.0], 0.060);

    // Simple stereo feedback delay for space.
    let n = buf.l.len();
    let mut dl = vec![0.0f32; n];
    let mut dr = vec![0.0f32; n];
    let taps: [(usize, f32); 4] = [(5281, 0.26), (7907, 0.17), (11113, 0.10), (14923, 0.06)];
    for i in 0..n {
        let mut sl = 0.0;
        let mut sr = 0.0;
        for &(d, g) in taps.iter() {
            if i >= d {
                sl += buf.r[i - d] * g;
                sr += buf.l[i - d] * g;
            }
        }
        dl[i] = sl;
        dr[i] = sr;
    }
    let total = (SR as f32 * DUR) as usize;
    let mut out = Vec::with_capacity(total * 4 + 44);
    let t_start = 0.0f32;
    let mut fade_in = 0.0f32;
    for i in 0..total {
        let t = i as f32 / SR as f32;
        let l = buf.l[i] + dl[i];
        let r = buf.r[i] + dr[i];
        let g_in = ((t - t_start) / 0.08).max(0.0).min(1.0);
        if g_in > fade_in {
            fade_in = g_in;
        }
        let g_out = 1.0 - smoothstep(DUR - 1.0, DUR - 0.05, t);
        let mut vl = (l * fade_in * g_out * 1.15).tanh() * 0.92;
        let mut vr = (r * fade_in * g_out * 1.15).tanh() * 0.92;
        if !vl.is_finite() {
            vl = 0.0;
        }
        if !vr.is_finite() {
            vr = 0.0;
        }
        let il = (vl.max(-1.0).min(1.0) * 32767.0) as i16;
        let ir = (vr.max(-1.0).min(1.0) * 32767.0) as i16;
        out.extend_from_slice(&il.to_le_bytes());
        out.extend_from_slice(&ir.to_le_bytes());
    }
    let data_len = out.len() as u32;
    let mut wav = Vec::with_capacity(44 + out.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&(SR as u32).to_le_bytes());
    wav.extend_from_slice(&((SR as u32) * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&out);
    let mut f = File::create(path).unwrap_or_else(|e| panic!("create {}: {}", path, e));
    f.write_all(&wav).expect("write wav");
}
