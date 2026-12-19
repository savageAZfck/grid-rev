// GRID-REV showcase film renderer (pure Rust, std only).
// Art direction: a daylight engineering dossier on warm paper with ink serif
// typography, high-voltage red and copper accents, and one dark chart plate.
// All five plates carry live solver receipts from the proof runs.
//
// Usage:
//   render_hq [out.mp4] [width height fps seconds]
//   render_hq stills <dir> [width height]
// Defaults: demo/grid_showcase_4k60.mp4, 3840x2160, 60 fps, 20 s.
#[path = "gfx.rs"]
mod gfx;
#[path = "audio.rs"]
mod audio;

use gfx::*;
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

const SECONDS: f32 = 20.0;
const SCENE_LEN: f32 = 4.0;
const SCENES: usize = 5;

// ------------------------------------------------------------------ palette

const PAPER0: Col = [0.958, 0.935, 0.880];
const PAPER1: Col = [0.922, 0.892, 0.818];
const CARD: Col = [0.984, 0.970, 0.936];
const INK: Col = [0.072, 0.122, 0.156];
const INK2: Col = [0.250, 0.318, 0.356];
const INK3: Col = [0.410, 0.462, 0.494];
const RED: Col = [0.792, 0.196, 0.146];
const RED_GLOW: Col = [1.000, 0.400, 0.310];
const AMBER: Col = [0.752, 0.420, 0.082];
const AMBER_GLOW: Col = [1.000, 0.720, 0.340];
const TEAL: Col = [0.030, 0.425, 0.400];
const TEAL_GLOW: Col = [0.320, 0.880, 0.810];
const CREAM: Col = [0.960, 0.935, 0.875];
const DARK: Col = [0.050, 0.078, 0.092];
const DARKBG: Col = [0.066, 0.098, 0.114];
const DGRID: Col = [0.190, 0.255, 0.285];
const DMUTED: Col = [0.500, 0.590, 0.630];

// ------------------------------------------------------------------ swing data
// State saved from tools/hifi_grid.rs: internal EMF magnitudes, mechanical
// powers, pre-fault rotor angles and the Kron-reduced 3x3 admittance matrices
// for the faulted and post-trip networks. Integrating these with the same
// RK4 step (dt = 0.0025 s) reproduces the proof-run rotor trajectories.

const E_MAG: [f64; 3] = [1.0566418430278643, 1.0502010147841423, 1.0169664112079577];
const P_M: [f64; 3] = [0.7164102147448135, 1.6299999999999963, 0.8499999999999972];
const D0: [f64; 3] = [0.03964769935471665, 0.3443811383140541, 0.22979722322509374];
const H_INERTIA: [f64; 3] = [23.64, 6.4, 3.01];
const CCT_S: f32 = 0.30249649;

type C3 = (f64, f64);
type Mat = [[C3; 3]; 3];

const Y_FAULT: Mat = [
    [(0.6856477761400603, -3.6849394354528595), (0.07780590706614501, 0.5228927274220012), (0.051129122422502594, 0.4984774099042569)],
    [(0.077805907066145, 0.5228927274220011), (0.14779544462358235, -4.130428971414745), (0.006648196775759436, 0.054767449342729466)],
    [(0.05112912242250259, 0.49847740990425676), (0.006648196775759433, 0.054767449342729466), (0.12030838016089344, -3.1269898001127996)],
];
const Y_POST: Mat = [
    [(0.824408665849817, -2.999859162167464), (0.3248214094672284, 1.4003597091078563), (0.1380585701175243, 1.2933088478292767)],
    [(0.3248214094672284, 1.4003597091078557), (0.6690551397246284, -2.07856950411571), (0.062118902040209374, 0.3337193577536586)],
    [(0.1380585701175243, 1.2933088478292762), (0.06211890204020935, 0.3337193577536586), (0.279129166477017, -1.6186407456248233)],
];

fn swing_rhs(y: &Mat, d: &[f64; 3], w: &[f64; 3]) -> ([f64; 3], [f64; 3]) {
    let mut pe = [0.0f64; 3];
    for i in 0..3 {
        let mut s = 0.0;
        for j in 0..3 {
            let dd = d[i] - d[j];
            let (gr, bi) = y[i][j];
            s += E_MAG[i] * E_MAG[j] * (gr * dd.cos() + bi * dd.sin());
        }
        pe[i] = s;
    }
    let wb = 2.0 * std::f64::consts::PI * 60.0;
    let mut dd = [0.0f64; 3];
    let mut dw = [0.0f64; 3];
    for i in 0..3 {
        dd[i] = wb * w[i];
        dw[i] = (P_M[i] - pe[i]) / (2.0 * H_INERTIA[i]);
    }
    (dd, dw)
}

fn swing_curve(t_clear: f64) -> Vec<[f32; 3]> {
    let dt = 1.0 / 400.0;
    let steps = 800usize;
    let mut d = D0;
    let mut w = [0.0f64; 3];
    let mut out = Vec::with_capacity(steps);
    for step in 0..steps {
        let t = step as f64 * dt;
        let yr: &Mat = if t < t_clear { &Y_FAULT } else { &Y_POST };
        let (kd1, kw1) = swing_rhs(yr, &d, &w);
        let mut d2 = [0.0f64; 3];
        let mut w2 = [0.0f64; 3];
        for i in 0..3 {
            d2[i] = d[i] + 0.5 * dt * kd1[i];
            w2[i] = w[i] + 0.5 * dt * kw1[i];
        }
        let (kd2, kw2) = swing_rhs(yr, &d2, &w2);
        let mut d3 = [0.0f64; 3];
        let mut w3 = [0.0f64; 3];
        for i in 0..3 {
            d3[i] = d[i] + 0.5 * dt * kd2[i];
            w3[i] = w[i] + 0.5 * dt * kw2[i];
        }
        let (kd3, kw3) = swing_rhs(yr, &d3, &w3);
        let mut d4 = [0.0f64; 3];
        let mut w4 = [0.0f64; 3];
        for i in 0..3 {
            d4[i] = d[i] + dt * kd3[i];
            w4[i] = w[i] + dt * kw3[i];
        }
        let (kd4, kw4) = swing_rhs(yr, &d4, &w4);
        for i in 0..3 {
            d[i] += dt / 6.0 * (kd1[i] + 2.0 * kd2[i] + 2.0 * kd3[i] + kd4[i]);
            w[i] += dt / 6.0 * (kw1[i] + 2.0 * kw2[i] + 2.0 * kw3[i] + kw4[i]);
        }
        let coi = (d[0] + d[1] + d[2]) / 3.0;
        out.push([
            ((d[0] - coi).to_degrees()) as f32,
            ((d[1] - coi).to_degrees()) as f32,
            ((d[2] - coi).to_degrees()) as f32,
        ]);
        let mut sep = 0.0f64;
        for i in 0..3 {
            for j in i + 1..3 {
                sep = sep.max((d[i] - d[j]).abs().to_degrees());
            }
        }
        if sep >= 180.0 {
            break;
        }
    }
    out
}

// ------------------------------------------------------------------ precompute

struct Pre {
    backdrop: Vec<f32>,
    f_display: Font,
    f_medium: Font,
    f_mono: Font,
    traj_stable: Vec<[f32; 3]>,
    traj_unstable: Vec<[f32; 3]>,
}

fn blend_px_raw(buf: &mut [f32], w: usize, x: usize, y: usize, col: Col, alpha: f32) {
    let o = (y * w + x) * 3;
    let ia = 1.0 - alpha;
    buf[o] = buf[o] * ia + col[0] * alpha;
    buf[o + 1] = buf[o + 1] * ia + col[1] * alpha;
    buf[o + 2] = buf[o + 2] * ia + col[2] * alpha;
}

fn build_backdrop(w: usize, h: usize) -> Vec<f32> {
    let s = w as f32 / 1920.0;
    let lw = 480usize;
    let lh = 270usize;
    let mut low = vec![0.0f32; lw * lh * 3];
    for y in 0..lh {
        let fy = y as f32 / (lh - 1) as f32;
        for x in 0..lw {
            let fx = x as f32 / (lw - 1) as f32;
            let dx = fx - 0.5;
            let dy = fy - 0.44;
            let rr = (dx * dx * 0.85 + dy * dy).sqrt();
            let vig = 1.0 - 0.085 * smoothstep(0.35, 0.95, rr);
            let wash = 0.012 * ((fx * 3.1 + 0.4).sin() * (fy * 2.4 - 0.6).sin()) + 0.010 * (fx * 1.3 - fy * 1.8).cos();
            let base = lerp3(PAPER0, PAPER1, smoothstep(0.0, 1.0, fy));
            let o = (y * lw + x) * 3;
            low[o] = base[0] * vig + wash;
            low[o + 1] = base[1] * vig + wash * 0.9;
            low[o + 2] = base[2] * vig + wash * 0.7;
        }
    }
    let mut b = vec![0.0f32; w * h * 3];
    let sx = (lw - 1) as f32 / (w - 1) as f32;
    let sy = (lh - 1) as f32 / (h - 1) as f32;
    for y in 0..h {
        let ly = y as f32 * sy;
        let y0 = ly.floor() as usize;
        let y1 = (y0 + 1).min(lh - 1);
        let fy = ly - y0 as f32;
        for x in 0..w {
            let lx = x as f32 * sx;
            let x0 = lx.floor() as usize;
            let x1 = (x0 + 1).min(lw - 1);
            let fx = lx - x0 as f32;
            let o = (y * w + x) * 3;
            for ch in 0..3 {
                let p00 = low[(y0 * lw + x0) * 3 + ch];
                let p10 = low[(y0 * lw + x1) * 3 + ch];
                let p01 = low[(y1 * lw + x0) * 3 + ch];
                let p11 = low[(y1 * lw + x1) * 3 + ch];
                let a = p00 + (p10 - p00) * fx;
                let c = p01 + (p11 - p01) * fx;
                b[o + ch] = a + (c - a) * fy;
            }
        }
    }
    // Fine industrial paper grain.
    let mut seed: u32 = 0x51A7_3C2B;
    for px in b.iter_mut() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let g = ((seed & 0xFFFFFF) as f32 / 0xFFFFFF as f32 - 0.5) * 0.013;
        *px += g;
    }
    // Drafting grid and registration crosses, baked at device resolution.
    let mut x = 0.0f32;
    while x <= 1920.0 {
        let alpha = if (x as i32) % 480 == 0 { 0.050 } else { 0.028 };
        let xi = ((x * s).round() as usize).min(w - 1);
        for y in 0..h {
            blend_px_raw(&mut b, w, xi, y, INK, alpha);
        }
        x += 96.0;
    }
    let mut y = 0.0f32;
    while y <= 1080.0 {
        let alpha = if (y as i32) % 288 == 0 { 0.050 } else { 0.028 };
        let yi = ((y * s).round() as usize).min(h - 1);
        for x in 0..w {
            blend_px_raw(&mut b, w, x, yi, INK, alpha);
        }
        y += 72.0;
    }
    // Small registration crosses at major intersections.
    for &gx in &[480.0f32, 960.0, 1440.0] {
        for &gy in &[288.0f32, 576.0, 864.0] {
            for d in -6..=6 {
                let px = ((gx * s).round() as i32 + d).max(0).min(w as i32 - 1) as usize;
                let py = ((gy * s).round() as i32).max(0).min(h as i32 - 1) as usize;
                blend_px_raw(&mut b, w, px, py, INK, 0.16);
                let py2 = ((gy * s).round() as i32 + d).max(0).min(h as i32 - 1) as usize;
                let px2 = ((gx * s).round() as i32).max(0).min(w as i32 - 1) as usize;
                blend_px_raw(&mut b, w, px2, py2, INK, 0.16);
            }
        }
    }
    b
}

impl Pre {
    fn build(w: usize, h: usize) -> Pre {
        let backdrop = build_backdrop(w, h);
        let font_dir = std::env::var("GRID_FONTS").unwrap_or_else(|_| "demo/fonts".to_string());
        let f_display = Font::load(&format!("{}/display.bin", font_dir));
        let f_medium = Font::load(&format!("{}/medium.bin", font_dir));
        let f_mono = Font::load(&format!("{}/mono.bin", font_dir));
        let traj_stable = swing_curve(0.85 * CCT_S as f64);
        let traj_unstable = swing_curve(1.15 * CCT_S as f64);
        Pre {
            backdrop,
            f_display,
            f_medium,
            f_mono,
            traj_stable,
            traj_unstable,
        }
    }
}

// ------------------------------------------------------------------ chrome

const SECTIONS: [(&str, &str); 5] = [
    ("00", "COVER"),
    ("01", "POWER FLOW"),
    ("02", "STABILITY"),
    ("03", "KERNELS"),
    ("04", "ASSURANCE"),
];

fn chrome(c: &mut Canvas, pre: &Pre, scene: usize, t: f32) {
    let ca = smoothstep(0.0, 0.55, t);
    if ca <= 0.0 {
        return;
    }
    c.fill_rect(84.0, 62.0, 9.0, 9.0, RED, 0.95 * ca);
    c.text(106.0, 74.0, 13.0, &pre.f_mono, "GRID-REV  /  OPERATIONAL ASSURANCE RECORD", 2.0, INK2, 0.96 * ca, Align::Left);
    c.text(1836.0, 74.0, 13.0, &pre.f_mono, "PURE RUST  +  REVERSIBLE .CY", 1.6, INK3, 0.92 * ca, Align::Right);
    c.hline(84.0, 88.0, 1752.0, 1.0, INK, 0.28 * ca);

    c.hline(84.0, 988.0, 1752.0, 1.0, INK, 0.28 * ca);
    let xs = [84.0f32, 278.0, 536.0, 782.0, 1018.0];
    for (i, &(num, name)) in SECTIONS.iter().enumerate() {
        let label = format!("{}  {}", num, name);
        let x = xs[i];
        let active = i == scene;
        let w = c.text_w(12.0, &pre.f_mono, &label, 1.8);
        let col = if active { INK } else { INK3 };
        let a = if active { 1.0 } else { 0.82 } * ca;
        c.text(x, 1018.0, 12.0, &pre.f_mono, &label, 1.8, col, a, Align::Left);
        if active {
            c.fill_rect(x, 1025.0, w, 2.4, RED, 0.95 * ca);
        }
    }
    let sheet = format!("SHEET {:02} / {:02}", scene + 1, SCENES);
    c.text(1836.0, 1018.0, 12.0, &pre.f_mono, &sheet, 1.8, INK3, 0.92 * ca, Align::Right);
}

// ------------------------------------------------------------------ shared parts

fn scene_env(u: f32) -> f32 {
    smoothstep(0.0, 0.30, u) * (1.0 - smoothstep(3.70, 4.0, u))
}

fn header(c: &mut Canvas, pre: &Pre, env: f32, u: f32, num: &str, title: &str, cap: &str) {
    let rv = ease_out_cubic((u / 0.55).clamp(0.0, 1.0));
    let a = env * rv;
    c.text(112.0, 166.0, 66.0, &pre.f_display, num, 0.0, RED, a, Align::Left);
    let nw = pre.f_display.width(66.0, num, 0.0);
    c.text(112.0 + nw + 26.0, 164.0, 62.0, &pre.f_display, title, 0.0, INK, a, Align::Left);
    c.text(1836.0, 156.0, 12.5, &pre.f_mono, cap, 1.5, INK2, 0.95 * env * smoothstep(0.08, 0.55, u), Align::Right);
    c.hline(112.0, 188.0, 1724.0, 1.2, INK, 0.26 * env);
    c.fill_rect(112.0, 186.4, 74.0 * rv, 3.0, RED, a);
}

fn draw_seal(c: &mut Canvas, pre: &Pre, cx: f32, cy: f32, r: f32, sc: f32, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let r = r * sc;
    let a = alpha.min(1.0);
    c.ring_a(cx, cy, r - 2.0, 3.4, RED, 0.92 * a);
    c.ring_a(cx, cy, r - 11.0, 1.3, RED, 0.80 * a);
    for k in 0..32 {
        let ang = k as f32 / 32.0 * std::f32::consts::TAU + 0.1;
        let x = cx + (r - 18.0) * ang.cos();
        let y = cy + (r - 18.0) * ang.sin();
        c.disc(x, y, 1.25, RED, 0.60 * a);
    }
    c.text(cx, cy - r * 0.25, r * 0.145, &pre.f_mono, "IEC 61508", 1.3, RED, 0.95 * a, Align::Center);
    c.text(cx, cy + r * 0.16, r * 0.62, &pre.f_display, "SIL-4", 0.0, RED, 0.95 * a, Align::Center);
    c.text(cx, cy + r * 0.48, r * 0.145, &pre.f_mono, "NERC CIP", 1.5, RED, 0.95 * a, Align::Center);
}

fn receipt_rows(c: &mut Canvas, pre: &Pre, rows: &[(&str, &str)], x0: f32, x1: f32, y0: f32, step: f32, size: f32, env: f32, u: f32, t0: f32) {
    for (i, &(label, value)) in rows.iter().enumerate() {
        let ts = t0 + i as f32 * 0.085;
        let a = env * smoothstep(ts, ts + 0.28, u);
        if a <= 0.0 {
            continue;
        }
        let y = y0 + i as f32 * step;
        c.text(x0, y, size, &pre.f_mono, label, 0.35, INK2, a, Align::Left);
        c.text(x1, y, size, &pre.f_mono, value, 0.25, INK, a, Align::Right);
    }
}

// ------------------------------------------------------------------ network

const BUS: [(f32, f32); 9] = [
    (220.0, 430.0),  // B1 slack generator
    (980.0, 255.0),  // B2 PV generator
    (720.0, 800.0),  // B3 PV generator
    (470.0, 315.0),  // B4 junction
    (610.0, 520.0),  // B5 load
    (830.0, 500.0),  // B6 junction
    (1000.0, 665.0), // B7 load
    (1085.0, 420.0), // B8 junction
    (775.0, 320.0),  // B9 load
];
const BRANCH: [(usize, usize); 9] = [
    (0, 3),
    (3, 4),
    (4, 5),
    (2, 5),
    (5, 6),
    (6, 7),
    (7, 1),
    (7, 8),
    (8, 3),
];
const BRANCH_COL: [Col; 9] = [AMBER, AMBER, TEAL, TEAL, AMBER, RED, AMBER, TEAL, AMBER];

fn xf(px: f32, py: f32, ox: f32, oy: f32, sc: f32) -> (f32, f32) {
    (ox + (px - 650.0) * sc, oy + (py - 527.0) * sc)
}

fn draw_mini_net(c: &mut Canvas, ox: f32, oy: f32, sc: f32, alpha: f32, u: f32) {
    if alpha <= 0.0 {
        return;
    }
    let rev = ease_out_cubic(((u - 0.12) / 1.05).clamp(0.0, 1.0));
    for (i, &(a, b)) in BRANCH.iter().enumerate() {
        let (ax, ay) = xf(BUS[a].0, BUS[a].1, ox, oy, sc);
        let (bx, by) = xf(BUS[b].0, BUS[b].1, ox, oy, sc);
        let p = (rev * 1.35 - i as f32 * 0.035).clamp(0.0, 1.0);
        if p <= 0.0 {
            continue;
        }
        c.aline(ax, ay, ax + (bx - ax) * p, ay + (by - ay) * p, INK, 0.28 * alpha, 1.5);
        if rev > 0.98 {
            let ph = (u * 0.28 + i as f32 * 0.27).fract();
            let dx = ax + (bx - ax) * ph;
            let dy = ay + (by - ay) * ph;
            c.disc(dx, dy, 8.0, BRANCH_COL[i], 0.07 * alpha);
            c.disc(dx, dy, 3.4, BRANCH_COL[i], 0.68 * alpha);
        }
    }
    for i in 0..9 {
        let (x, y) = xf(BUS[i].0, BUS[i].1, ox, oy, sc);
        let r = if i < 3 {
            4.6
        } else if i == 4 || i == 6 || i == 8 {
            3.8
        } else {
            2.6
        };
        let col = if i == 4 || i == 6 || i == 8 { RED } else { INK };
        c.disc(x, y, r, col, 0.55 * alpha);
    }
}

fn draw_bus_node(c: &mut Canvas, x: f32, y: f32, kind: usize, a: f32) {
    match kind {
        0 => {
            c.disc(x, y, 19.0, PAPER0, 0.95 * a);
            c.ring_a(x, y, 18.0, 2.6, INK, 0.95 * a);
            c.disc(x, y, 12.0, INK, 0.95 * a);
            c.disc(x, y, 5.0, PAPER0, 0.95 * a);
        }
        1 => {
            c.disc(x, y, 15.0, PAPER0, 0.95 * a);
            c.ring_a(x, y, 14.5, 2.5, RED, 0.95 * a);
            c.disc(x, y, 8.5, RED, 0.95 * a);
            c.disc(x, y, 3.2, PAPER0, 0.95 * a);
        }
        _ => {
            c.disc(x, y, 8.5, PAPER0, 0.95 * a);
            c.ring_a(x, y, 8.0, 2.2, INK, 0.90 * a);
            c.disc(x, y, 4.2, INK, 0.90 * a);
        }
    }
}

// ------------------------------------------------------------------ scene 0: cover

fn scene_cover(c: &mut Canvas, pre: &Pre, u: f32, t: f32) {
    let env = smoothstep(0.0, 0.40, u) * (1.0 - smoothstep(3.70, 4.0, u));
    draw_mini_net(c, 1512.0, 478.0, 0.66, env * 0.95, u);

    let a0 = env * smoothstep(0.15, 0.60, u);
    c.fill_rect(116.0, 171.0, 9.0, 9.0, RED, 0.95 * a0);
    c.text(140.0, 182.0, 14.0, &pre.f_mono, "OPERATIONAL ASSURANCE RECORD  /  GRID-REV  /  2026", 2.4, RED, a0, Align::Left);

    let tt = ease_out_cubic(((u - 0.10) / 0.80).clamp(0.0, 1.0));
    let ta = env * smoothstep(0.10, 0.55, u);
    let ty = 520.0 + (1.0 - tt) * 26.0;
    c.text(106.0, ty, 238.0, &pre.f_display, "Grid-Rev", 0.0, INK, ta, Align::Left);

    let sw = ease_out_cubic(((u - 0.45) / 0.90).clamp(0.0, 1.0));
    let sw_end = 112.0 + 1040.0 * sw;
    c.fill_rect(112.0, 559.0, (sw_end - 112.0).max(0.0), 4.0, RED, 0.95 * env);
    if sw > 0.02 {
        c.disc(sw_end, 561.0, 7.0, RED, 0.95 * env);
    }

    let a1 = env * smoothstep(0.45, 0.95, u);
    c.text(116.0, 650.0, 42.0, &pre.f_medium, "Operational power-grid assurance engine", 0.4, INK, a1, Align::Left);

    let a2 = env * smoothstep(0.75, 1.25, u);
    c.text(116.0, 714.0, 15.5, &pre.f_mono, "9-BUS AC/DC POWER FLOW  /  SWING-EQUATION STABILITY  /  REVERSIBLE .CY KERNELS", 1.35, INK2, a2, Align::Left);
    c.text(116.0, 744.0, 15.5, &pre.f_mono, "TMR INDUSTRIAL PLC  /  ZERO-HEAP DNP3 + GOOSE  /  NERC CIP + IEC 61508 SIL-4", 1.35, INK2, a2, Align::Left);
    c.text(116.0, 912.0, 13.0, &pre.f_mono, "FIVE PLATES  /  LIVE SOLVER RECEIPTS  /  3840 x 2160  /  60 FPS", 1.7, INK3, a2, Align::Left);

    if u > 1.05 {
        let st = ease_out_back(((u - 1.05) / 0.75).clamp(0.0, 1.0)).min(1.08);
        draw_seal(c, pre, 1668.0, 856.0, 76.0, st, env * smoothstep(1.05, 1.25, u));
    }
    c.text(1668.0, 964.0, 12.0, &pre.f_mono, "SHA-256  /  BUNDLE VERIFIED", 1.4, INK2, env * smoothstep(1.55, 1.95, u), Align::Center);
    let _ = t;
}

// ------------------------------------------------------------------ scene 1: power flow

fn bus_label(c: &mut Canvas, pre: &Pre, x: f32, y: f32, title: &str, sub: Option<&str>, a: f32) {
    c.text(x, y, 16.5, &pre.f_medium, title, 0.8, INK, a, Align::Center);
    if let Some(s) = sub {
        c.text(x, y + 19.0, 11.5, &pre.f_mono, s, 1.0, INK2, a, Align::Center);
    }
}

fn scene_power(c: &mut Canvas, pre: &Pre, u: f32, t: f32) {
    let env = scene_env(u);
    header(c, pre, env, u, "01", "Power flow", "NEWTON-RAPHSON  /  9-BUS MESHED NETWORK");

    // Lines draw on, then nodes pop in, then power-flow dots travel.
    let rev = ease_out_cubic(((u - 0.18) / 1.05).clamp(0.0, 1.0));
    for (i, &(a, b)) in BRANCH.iter().enumerate() {
        let (ax, ay) = BUS[a];
        let (bx, by) = BUS[b];
        let p = (rev * 1.34 - i as f32 * 0.032).clamp(0.0, 1.0);
        if p > 0.0 {
            c.aline(ax, ay, ax + (bx - ax) * p, ay + (by - ay) * p, INK, 0.86 * env, 2.5);
        }
    }
    let fa = smoothstep(1.15, 1.55, u) * env;
    if fa > 0.0 {
        for (i, &(a, b)) in BRANCH.iter().enumerate() {
            let (ax, ay) = BUS[a];
            let (bx, by) = BUS[b];
            for k in 0..2 {
                let ph = (t * 0.15 + k as f32 * 0.5 + i as f32 * 0.313).fract();
                let x = ax + (bx - ax) * ph;
                let y = ay + (by - ay) * ph;
                c.disc(x, y, 11.0, BRANCH_COL[i], 0.11 * fa);
                c.disc(x, y, 4.2, BRANCH_COL[i], 0.92 * fa);
            }
        }
    }
    for i in 0..9 {
        let ts = 0.34 + i as f32 * 0.055;
        let a = env * smoothstep(ts, ts + 0.24, u);
        if a <= 0.0 {
            continue;
        }
        let kind = if i < 3 {
            0
        } else if i == 4 || i == 6 || i == 8 {
            1
        } else {
            2
        };
        let (x, y) = BUS[i];
        draw_bus_node(c, x, y, kind, a);
    }
    // Labels.
    let labels: [(&str, Option<&str>, f32, f32, f32); 9] = [
        ("B1  SLACK GEN", Some("1.04 pu  /  Pg 71.6410 MW"), 190.0, 478.0, 0.55),
        ("B2  PV GEN", Some("1.63 pu  /  P 163.0 MW"), 1102.0, 232.0, 0.62),
        ("B3  PV GEN", Some("0.85 pu  /  P 85.0 MW"), 720.0, 860.0, 0.69),
        ("B4", None, 470.0, 290.0, 0.76),
        ("B5  LOAD", Some("0.90 + j0.30 pu"), 566.0, 586.0, 0.83),
        ("B6", None, 862.0, 474.0, 0.90),
        ("B7  LOAD", Some("1.00 + j0.35 pu"), 1000.0, 730.0, 0.97),
        ("B8", None, 1128.0, 428.0, 1.04),
        ("B9  LOAD", Some("1.25 + j0.50 pu"), 750.0, 372.0, 1.11),
    ];
    for &(title, sub, x, y, ts) in labels.iter() {
        let a = env * smoothstep(ts, ts + 0.28, u);
        bus_label(c, pre, x, y, title, sub, a);
    }
    c.text(292.0, 356.0, 12.5, &pre.f_mono, "67.0 MW", 0.8, AMBER, env * smoothstep(1.2, 1.6, u), Align::Left);

    // Right ledger column.
    let x0 = 1240.0f32;
    let x1 = 1836.0f32;
    let ra = env * smoothstep(0.45, 0.85, u);
    c.text(x0, 258.0, 13.5, &pre.f_mono, "ACTIVE POWER LOSS  /  AC NEWTON-RAPHSON", 1.5, RED, ra, Align::Left);
    let big = ease_out_cubic(((u - 0.40) / 0.70).clamp(0.0, 1.0));
    let by = 388.0 + (1.0 - big) * 14.0;
    c.text(1236.0, by, 122.0, &pre.f_display, "4.6410", 0.0, INK, env * smoothstep(0.40, 0.75, u), Align::Left);
    c.text(1662.0, by - 6.0, 30.0, &pre.f_medium, "MW", 0.8, INK2, env * smoothstep(0.55, 0.90, u), Align::Left);
    c.hline(x0, 418.0, x1 - x0, 1.0, INK, 0.25 * env);

    let rows: [(&str, &str); 9] = [
        ("NEWTON ITERATIONS", "4"),
        ("MAX MISMATCH", "1.776e-14"),
        ("VOLTAGE ERROR", "0.000369 pu"),
        ("ANGLE ERROR", "0.004751 deg"),
        ("GENERATION", "319.6410 MW"),
        ("LOAD", "315.0000 MW"),
        ("SLACK PG", "71.6410 MW"),
        ("DC INJECTION RESIDUAL", "4.441e-16"),
        ("DC FLOW 1-4", "67.0000 MW"),
    ];
    receipt_rows(c, pre, &rows, x0, x1, 456.0, 31.0, 15.0, env, u, 0.70);

    let ka = env * smoothstep(1.40, 1.85, u);
    if ka > 0.0 {
        c.rrect_stroke_a(x0, 726.0, x1 - x0, 128.0, 6.0, 1.4, INK, 0.42 * ka);
        c.fill_rect(x0 + 0.7, 726.7, 3.0, 126.6, TEAL, 0.9 * ka);
        c.text(x0 + 22.0, 758.0, 13.0, &pre.f_mono, "REVERSIBLE KERNEL  /  grid_flow  /  flow_step", 0.8, INK2, ka, Align::Left);
        c.text(x0 + 22.0, 786.0, 13.5, &pre.f_mono, "12 LOSSLESS ROTATIONS   /   ENERGY DELTA 0", 0.5, INK, ka, Align::Left);
        c.text(x0 + 22.0, 812.0, 12.5, &pre.f_mono, "REVCHECK MAX DELTA 0.000000  /  UNCALL RECOVERED 1", 0.5, TEAL, ka, Align::Left);
        c.text(x0 + 22.0, 838.0, 12.0, &pre.f_mono, "PEAK FLOW 19  /  24 TICKS  /  9 FIELDS", 0.5, INK3, ka, Align::Left);
    }

    c.text(112.0, 942.0, 12.5, &pre.f_mono, "9 BUSES  /  9 BRANCHES  /  3 GENERATORS  /  3 LOADS  /  CONSTANT-IMPEDANCE SHUNTS", 1.2, INK3, env * smoothstep(1.2, 1.7, u), Align::Left);
}

// ------------------------------------------------------------------ scene 2: transient stability

fn scene_stability(c: &mut Canvas, pre: &Pre, u: f32, _t: f32) {
    let env = scene_env(u);
    header(c, pre, env, u, "02", "Transient stability", "3-MACHINE CLASSICAL MODEL  /  RK4 dt 0.0025 S");

    let pa = env * smoothstep(0.12, 0.50, u);
    let (px, py, pw, ph) = (112.0f32, 228.0f32, 1190.0f32, 672.0f32);
    c.rrect(px, py, pw, ph, 8.0, DARK, 0.97 * pa);
    c.rrect(px + 6.0, py + 6.0, pw - 12.0, ph - 12.0, 5.0, DARKBG, 0.40 * pa);
    c.rrect_stroke(px, py, pw, ph, 8.0, 1.6, CREAM, 0.30 * pa);
    c.brackets(px - 9.0, py - 9.0, pw + 18.0, ph + 18.0, 20.0, 2.2, RED, 0.88 * pa);

    let (px0, px1, py0, py1) = (218.0f32, 1268.0f32, 306.0f32, 812.0f32);
    let mx = |t: f32| px0 + (px1 - px0) * t / 2.0;
    let my = |deg: f32| (py0 + py1) * 0.5 - deg / 180.0 * (py1 - py0) * 0.5;

    c.text(134.0, 262.0, 12.0, &pre.f_mono, "3-MACHINE SWING  /  FAULT BUS 7  /  TRIP LINE 6-7", 1.4, CREAM, 0.76 * pa, Align::Left);
    c.text(1280.0, 262.0, 12.0, &pre.f_mono, "WINDOW 0.0 - 2.0 S", 1.4, DMUTED, 0.85 * pa, Align::Right);

    // Plot grid.
    for deg in [-180.0f32, -90.0, 0.0, 90.0, 180.0] {
        let y = my(deg);
        c.line(px0, y, px1, y, DGRID, 0.30 * pa, 1.0);
        let lab = format!("{:.0}", deg);
        c.text(px0 - 14.0, y + 4.0, 11.5, &pre.f_mono, &lab, 0.4, CREAM, 0.62 * pa, Align::Right);
    }
    for tv in [0.0f32, 0.5, 1.0, 1.5, 2.0] {
        let x = mx(tv);
        c.line(x, py0, x, py1, DGRID, 0.22 * pa, 1.0);
        let lab = if tv == 2.0 { "2.0 s".to_string() } else { format!("{:.1}", tv) };
        c.text(x, py1 + 28.0, 11.5, &pre.f_mono, &lab, 0.5, CREAM, 0.62 * pa, Align::Center);
    }
    c.line(px0, py0, px0, py1, DGRID, 0.55 * pa, 1.2);

    // Fault window and 180-degree limits.
    let fx1 = mx(CCT_S);
    c.add_rect(px0, py0, fx1 - px0, py1 - py0, RED, 0.11 * pa);
    c.dashed(fx1, py0, fx1, py1, RED_GLOW, 0.75 * pa, 1.4, 7.0, 5.0);
    c.dashed(px0, py0, px1, py0, AMBER, 0.60 * pa, 1.4, 8.0, 6.0);
    c.dashed(px0, py1, px1, py1, AMBER, 0.42 * pa, 1.4, 8.0, 6.0);
    c.text(1268.0, 296.0, 11.5, &pre.f_mono, "180 DEG SEPARATION LIMIT", 1.1, AMBER, 0.85 * pa, Align::Right);
    c.text(228.0, 334.0, 12.0, &pre.f_mono, "CLEAR 0.3025 s", 0.6, RED_GLOW, 0.95 * pa, Align::Left);
    c.text(228.0, 800.0, 11.0, &pre.f_mono, "FAULT", 1.4, RED_GLOW, 0.80 * pa, Align::Left);

    let series = [RED_GLOW, AMBER_GLOW, TEAL_GLOW];
    let t_show = 2.0 * ((u - 0.32) / 2.35).clamp(0.0, 1.0);
    c.set_clip(px0 - 4.0, py0 - 2.0, px1 - px0 + 8.0, py1 - py0 + 4.0);
    if t_show > 0.0 {
        let last = ((t_show * 400.0) as usize).min(pre.traj_stable.len() - 1);
        for m in 0..3 {
            let mut prev: Option<(f32, f32)> = None;
            for i in 0..=last {
                let tt = i as f32 / 400.0;
                let p = (mx(tt), my(pre.traj_stable[i][m]));
                if let Some(pp) = prev {
                    c.line(pp.0, pp.1, p.0, p.1, series[m], 0.92 * pa, 3.0);
                }
                prev = Some(p);
            }
            let tt = last as f32 / 400.0;
            c.dot(mx(tt), my(pre.traj_stable[last][m]), 4.6, series[m], 0.96 * pa);
        }
    }
    // Dashed unstable reference trajectory (1.15 x CCT).
    let tu = 2.0 * ((u - 2.55) / 0.90).clamp(0.0, 1.0);
    if tu > 0.0 {
        let last_u = ((tu * 400.0) as usize).min(pre.traj_unstable.len() - 1);
        // Draw each machine ghost as its own dashed trace (no cross-links).
        for m in 0..3 {
            let mut pv: Option<(f32, f32)> = None;
            for i in 0..=last_u {
                let tt = i as f32 / 400.0;
                let q = (mx(tt), my(pre.traj_unstable[i][m]));
                if let Some(pp) = pv {
                    if (i / 7) % 2 == 0 {
                        c.line(pp.0, pp.1, q.0, q.1, RED_GLOW, 0.36 * pa, 1.5);
                    }
                }
                pv = Some(q);
            }
            let tt = last_u as f32 / 400.0;
            c.dot(mx(tt), my(pre.traj_unstable[last_u][m]), 2.6, RED_GLOW, 0.72 * pa);
        }
        let ga = pa * smoothstep(2.85, 3.15, u);
        c.text(548.0, 334.0, 11.5, &pre.f_mono, "UNSTABLE 1.15 x CCT  /  SEPARATES", 0.8, RED_GLOW, 0.85 * ga, Align::Left);
    }
    c.reset_clip();

    // In-plate legend.
    let la = pa * smoothstep(0.45, 0.85, u);
    let leg = [("MACHINE 1", RED_GLOW, 140.0f32), ("MACHINE 2", AMBER_GLOW, 268.0), ("MACHINE 3", TEAL_GLOW, 396.0)];
    for &(name, col, x) in leg.iter() {
        c.dot(x, 878.0, 3.0, col, 0.90 * la);
        c.text(x + 14.0, 882.0, 11.5, &pre.f_mono, name, 1.1, CREAM, 0.78 * la, Align::Left);
    }
    c.text(1276.0, 882.0, 11.5, &pre.f_mono, "RELATIVE ROTOR ANGLE  /  DEG", 1.1, DMUTED, 0.85 * la, Align::Right);

    // Right column.
    let x0 = 1340.0f32;
    let x1 = 1836.0f32;
    let ra = env * smoothstep(0.45, 0.85, u);
    c.text(x0, 258.0, 13.5, &pre.f_mono, "CRITICAL CLEARING TIME", 1.6, RED, ra, Align::Left);
    let big = ease_out_cubic(((u - 0.40) / 0.70).clamp(0.0, 1.0));
    let by = 398.0 + (1.0 - big) * 14.0;
    let a_big = env * smoothstep(0.40, 0.75, u);
    c.text(1336.0, by, 126.0, &pre.f_display, "0.3025", 0.0, INK, a_big, Align::Left);
    c.text(1738.0, by - 4.0, 36.0, &pre.f_medium, "s", 0.0, INK2, env * smoothstep(0.55, 0.9, u), Align::Left);
    c.hline(x0, 426.0, x1 - x0, 1.0, INK, 0.25 * env);

    let rows: [(&str, &str); 7] = [
        ("STABLE MARGIN  /  0.85 x CCT", "1"),
        ("UNSTABLE MARGIN  /  1.15 x CCT", "1"),
        ("FREQUENCY NADIR", "59.5453 Hz"),
        ("FREQUENCY PEAK", "62.4876 Hz"),
        ("MAX ROTOR SEPARATION", "122.42 deg"),
        ("EQUILIBRIUM RESIDUAL", "9.548e-15"),
        ("RK4 TIME STEP", "0.0025 s"),
    ];
    receipt_rows(c, pre, &rows, x0, x1, 466.0, 32.0, 15.0, env, u, 0.68);

    let ka = env * smoothstep(1.55, 2.0, u);
    if ka > 0.0 {
        c.rrect_stroke_a(x0, 690.0, x1 - x0, 110.0, 6.0, 1.4, INK, 0.42 * ka);
        c.fill_rect(x0 + 0.7, 690.7, 3.0, 108.6, AMBER, 0.9 * ka);
        c.text(x0 + 20.0, 722.0, 12.5, &pre.f_mono, "FAULT BUS 7  /  CLEARED TRIP LINE 6-7", 0.6, INK2, ka, Align::Left);
        c.text(x0 + 20.0, 748.0, 12.5, &pre.f_mono, "CONSTANT-IMPEDANCE SHUNTS  /  KRON REDUCED", 0.6, INK2, ka, Align::Left);
        c.text(x0 + 20.0, 776.0, 13.0, &pre.f_mono, "EQUILIBRIUM MATCH 1  /  MARGINS 1 + 1", 0.6, TEAL, ka, Align::Left);
    }

    c.text(112.0, 942.0, 12.5, &pre.f_mono, "STABLE AT 0.85 x CCT  /  UNSTABLE AT 1.15 x CCT  /  BISECTION OVER 16 STEPS", 1.2, INK3, env * smoothstep(1.3, 1.8, u), Align::Left);
}

// ------------------------------------------------------------------ scene 3: kernels

struct KernelRow {
    num: &'static str,
    name: &'static str,
    fnline: &'static str,
    lines: [&'static str; 3],
    bars: [f32; 14],
}

const KERNELS: [KernelRow; 3] = [
    KernelRow {
        num: "01",
        name: "Grid Flow",
        fnline: "/ flow_step  /  9 fields  /  12 orthogonal rotations",
        lines: [
            "ENERGY 485 -> 485  /  DELTA 0",
            "PEAK FLOW 19  /  TICKS 24",
            "GARBAGE BITS 0  /  LANDAUER 0.0 J",
        ],
        bars: [0.42, 0.78, 0.35, 0.90, 0.55, 0.72, 0.30, 0.86, 0.48, 0.64, 1.00, 0.38, 0.70, 0.52],
    },
    KernelRow {
        num: "02",
        name: "Swing Equation",
        fnline: "/ swing_step  /  6 fields  /  48 ticks",
        lines: [
            "ENERGY 363 -> 363  /  DELTA 0",
            "COI SPEED 0 -> 0  /  DRIFT 0",
            "SPREAD 20 -> 20  /  TICKS 48",
        ],
        bars: [0.60, 0.32, 0.88, 0.45, 0.74, 0.52, 0.96, 0.40, 0.68, 0.30, 0.82, 0.58, 0.44, 0.76],
    },
    KernelRow {
        num: "03",
        name: "Relay PLC",
        fnline: "/ relay_scan  /  10 fields  /  8 scans",
        lines: [
            "VOTES 3 -> 2  /  TRIP 1 -> 1",
            "SINGLE-CHANNEL LOSS MASKED 1",
            "ENERGY 437671 -> 437671  /  DELTA 0",
        ],
        bars: [0.34, 0.66, 0.92, 0.50, 0.80, 0.38, 0.60, 0.74, 0.46, 1.00, 0.56, 0.84, 0.42, 0.70],
    },
];

fn bar_height(base: &[f32; 14], j: usize, phi: f32) -> f32 {
    let a = phi.floor() as i32;
    let f = phi - a as f32;
    let i0 = (j as i32 - a).rem_euclid(14) as usize;
    let i1 = (j as i32 - a - 1).rem_euclid(14) as usize;
    base[i0] + (base[i1] - base[i0]) * f
}

fn scene_kernels(c: &mut Canvas, pre: &Pre, u: f32, _t: f32) {
    let env = scene_env(u);
    header(c, pre, env, u, "03", "Reversible kernels", "CHECK  /  REVCHECK  /  REV_EMIT  /  ADIABATIC  /  VERILOG PARITY");

    for (i, k) in KERNELS.iter().enumerate() {
        let y_top = 224.0 + i as f32 * 204.0;
        let ts = 0.12 + i as f32 * 0.15;
        let ra = env * smoothstep(ts, ts + 0.42, u);
        let slide = (1.0 - ease_out_cubic(((u - ts) / 0.42).clamp(0.0, 1.0))) * 16.0;
        c.hline(112.0, y_top, 1724.0, 1.0, INK, 0.24 * ra);
        c.text(112.0 + slide, y_top + 66.0, 36.0, &pre.f_display, k.num, 1.0, RED, ra, Align::Left);
        c.text(196.0 + slide, y_top + 68.0, 52.0, &pre.f_display, k.name, 0.2, INK, ra, Align::Left);
        c.text(198.0 + slide, y_top + 102.0, 13.0, &pre.f_mono, k.fnline, 0.9, INK2, ra, Align::Left);
        for (li, line) in k.lines.iter().enumerate() {
            let col = if li == 2 { INK2 } else { INK };
            c.text(716.0 + slide, y_top + 56.0 + li as f32 * 28.0, 14.0, &pre.f_mono, line, 0.45, col, ra, Align::Left);
        }
        // Rewind strip: permutation sweeps forward to a half-step, then uncall
        // sweeps it back to the exact starting pattern.
        let t_fwd = 0.45 + i as f32 * 0.10;
        let fwd = ease_in_out(((u - t_fwd) / 1.35).clamp(0.0, 1.0));
        let t_rw = 2.15 + i as f32 * 0.08;
        let rw = ease_in_out(((u - t_rw) / 1.0).clamp(0.0, 1.0));
        let phi = 3.5 * fwd * (1.0 - rw);
        let rewinding = u >= t_rw && rw < 1.0;
        let bx0 = 1210.0f32;
        let by = y_top + 128.0;
        for j in 0..14 {
            let h = bar_height(&k.bars, j, phi);
            let x = bx0 + j as f32 * 25.0;
            let bh = (h * 82.0).max(4.0);
            let col = if rewinding { TEAL } else { INK };
            c.fill_rect(x, by - bh, 18.0, bh, col, 0.88 * ra);
            let cap = if rewinding { TEAL } else { RED };
            c.fill_rect(x, by - bh, 18.0, 3.6, cap, 0.95 * ra);
        }
        c.hline(bx0, by + 12.0, 343.0, 2.0, INK, 0.16 * ra);
        let prog = phi / 3.5;
        c.fill_rect(bx0, by + 11.0, 343.0 * prog, 4.0, if rewinding { TEAL } else { RED }, 0.92 * ra);
        c.disc(bx0 + 343.0 * prog, by + 13.0, 4.2, if rewinding { TEAL } else { RED }, 0.95 * ra);
        let (cap_txt, cap_col) = if rw >= 1.0 {
            ("UNCALL  /  RECOVERED 1  /  MAX DELTA 0.000000", TEAL)
        } else if rewinding {
            ("UNCALL  /  REWINDING TO SNAPSHOT", TEAL)
        } else if fwd >= 1.0 {
            ("FORWARD STATE  /  NO STORED SNAPSHOTS", INK2)
        } else {
            ("FORWARD  /  LOSSLESS ROTATIONS", INK2)
        };
        c.text(bx0, by + 40.0, 11.5, &pre.f_mono, cap_txt, 0.7, cap_col, ra, Align::Left);
    }
    c.hline(112.0, 836.0, 1724.0, 1.0, INK, 0.24 * env);

    let ta = env * smoothstep(0.9, 1.5, u);
    c.text(112.0, 936.0, 44.0, &pre.f_display, "Rewind is exact.", 0.2, INK, ta, Align::Left);
    c.text(1836.0, 932.0, 13.0, &pre.f_mono, "REVCHECK MAX |DELTA| 0.000000  /  VERILOG == VM PARITY", 1.2, INK2, ta, Align::Right);
}

// ------------------------------------------------------------------ scene 4: assurance

fn scene_assurance(c: &mut Canvas, pre: &Pre, u: f32, _t: f32) {
    let env = scene_env(u);
    header(c, pre, env, u, "04", "Assurance", "TMR PLC  /  DNP3 + IEC 61850 GOOSE  /  NERC CIP + IEC 61508 SIL-4");

    let a_tmr = env * smoothstep(0.15, 0.55, u);
    c.text(112.0, 260.0, 13.0, &pre.f_mono, "TRIPLE MODULAR REDUNDANCY  /  relay_plc / relay_scan", 1.4, RED, a_tmr, Align::Left);

    let hot = smoothstep(1.10, 1.22, u) * (1.0 - smoothstep(1.95, 2.10, u));
    let flick = 0.72 + 0.28 * (u * 24.0).sin().abs();
    let post = smoothstep(2.00, 2.25, u);
    let card_x = [112.0f32, 328.0, 544.0];
    let cy = 288.0f32;
    let cw = 190.0f32;
    let chh = 140.0f32;
    let numerals = ["I", "II", "III"];
    for i in 0..3 {
        let x = card_x[i];
        let hot_i = if i == 1 { hot * flick } else { 0.0 };
        c.rrect(x, cy, cw, chh, 6.0, CARD, 0.94 * a_tmr);
        if hot_i > 0.01 {
            c.rrect(x, cy, cw, chh, 6.0, RED, 0.13 * hot_i);
        }
        let sc = if hot_i > 0.12 { RED } else { INK };
        c.rrect_stroke_a(x, cy, cw, chh, 6.0, if hot_i > 0.12 { 2.4 } else { 1.8 }, sc, 0.86 * a_tmr);
        c.text(x + 16.0, cy + 48.0, 40.0, &pre.f_display, numerals[i], 0.0, if hot_i > 0.12 { RED } else { INK }, a_tmr, Align::Left);
        c.text(x + 68.0, cy + 26.0, 11.5, &pre.f_mono, "REPLICA", 1.4, INK3, a_tmr, Align::Left);
        c.text(x + 68.0, cy + 45.0, 13.0, &pre.f_mono, "relay_scan", 0.6, INK2, a_tmr, Align::Left);
        c.hline(x + 16.0, cy + 62.0, cw - 32.0, 1.0, INK, 0.24 * a_tmr);
        c.text(x + 16.0, cy + 87.0, 12.5, &pre.f_mono, "37,800 GATES", 0.7, INK2, a_tmr, Align::Left);
        let (status, scol) = if i == 1 && hot_i > 0.30 {
            ("SEU INJECTED", RED)
        } else if i == 1 && post > 0.4 {
            ("MASKED  /  VOTER HELD", TEAL)
        } else {
            ("CLEAN", TEAL)
        };
        c.disc(x + 22.0, cy + 111.0, 4.0, scol, 0.95 * a_tmr);
        c.text(x + 34.0, cy + 115.0, 12.0, &pre.f_mono, status, 0.7, scol, a_tmr, Align::Left);

        // Wire to the voter with travelling pulses.
        let wx0 = x + cw;
        let wy = cy + 70.0;
        c.aline(wx0, wy, 800.0, wy, INK, 0.80 * a_tmr, 2.2);
        c.disc(800.0, wy, 4.2, INK, 0.9 * a_tmr);
        let pulse_col = if i == 1 && hot > 0.2 { RED } else { INK };
        for k in 0..2 {
            let ph = (u * 0.55 + k as f32 * 0.5 + i as f32 * 0.21).fract();
            let px = wx0 + (800.0 - wx0) * ph;
            let edge = smoothstep(0.0, 0.12, ph) * (1.0 - smoothstep(0.88, 1.0, ph));
            c.disc(px, wy, 3.6, pulse_col, 0.85 * a_tmr * edge);
        }
    }

    // Majority voter block.
    let (vx, vy, vw, vh) = (800.0f32, 288.0f32, 390.0f32, 156.0f32);
    c.rrect(vx, vy, vw, vh, 6.0, CARD, 0.94 * a_tmr);
    c.rrect_stroke_a(vx, vy, vw, vh, 6.0, 1.8, INK, 0.86 * a_tmr);
    c.text(vx + 22.0, vy + 36.0, 23.0, &pre.f_medium, "Majority voter", 0.4, INK, a_tmr, Align::Left);
    c.hline(vx + 22.0, vy + 48.0, vw - 44.0, 1.0, INK, 0.24 * a_tmr);
    c.text(vx + 22.0, vy + 80.0, 13.5, &pre.f_mono, "TRIP OUT", 0.8, INK2, a_tmr, Align::Left);
    c.text(vx + vw - 22.0, vy + 80.0, 13.5, &pre.f_mono, "1", 0.0, RED, a_tmr, Align::Right);
    c.text(vx + 22.0, vy + 110.0, 13.5, &pre.f_mono, "SCRUB FLAG", 0.8, INK2, a_tmr, Align::Left);
    if post > 0.45 {
        c.text(vx + vw - 22.0, vy + 110.0, 13.5, &pre.f_mono, "1", 0.0, RED, a_tmr, Align::Right);
        c.disc(vx + vw - 58.0, vy + 105.0, 4.2, RED, 0.9 * a_tmr);
    } else {
        c.text(vx + vw - 22.0, vy + 110.0, 13.5, &pre.f_mono, "0", 0.0, INK3, a_tmr, Align::Right);
    }
    c.text(vx + 22.0, vy + 138.0, 11.0, &pre.f_mono, "3 x 37,800 = 113,400 GATES  /  ONE VOTER PER OUTPUT", 0.6, INK3, a_tmr, Align::Left);
    c.aline(vx + vw, cy + 70.0, 1238.0, cy + 70.0, INK, 0.80 * a_tmr, 2.2);
    c.disc(1242.0, cy + 70.0, 5.0, RED, 0.92 * a_tmr);

    let sa = env * smoothstep(0.75, 1.20, u);
    c.disc(118.0, 494.0, 5.0, TEAL, 0.95 * sa);
    c.text(134.0, 499.0, 14.0, &pre.f_mono, "192 single-lane SEU trials  /  192 masked  /  0 silent data corruptions", 0.7, INK, sa, Align::Left);

    // Seal block (right).
    if u > 0.45 {
        let st = ease_out_back(((u - 0.45) / 0.75).clamp(0.0, 1.0)).min(1.08);
        draw_seal(c, pre, 1553.0, 352.0, 80.0, st, env * smoothstep(0.45, 0.62, u));
    }
    let za = env * smoothstep(1.0, 1.45, u);
    c.text(1553.0, 470.0, 13.0, &pre.f_mono, "SHA-256 BUNDLE  /  EVERY FILE OK", 1.2, INK, za, Align::Center);
    c.text(1553.0, 496.0, 12.5, &pre.f_mono, "NERC CIP MAP  /  IEC 61508 SIL-4  /  OFFLINE VERIFY", 1.0, INK2, za, Align::Center);

    // SCADA panel.
    let sp = env * smoothstep(0.30, 0.70, u);
    let (sx, sy, sw, sh) = (112.0f32, 556.0f32, 1724.0f32, 340.0f32);
    c.rrect(sx, sy, sw, sh, 8.0, CARD, 0.88 * sp);
    c.rrect_stroke_a(sx, sy, sw, sh, 8.0, 1.5, INK, 0.55 * sp);
    c.text(138.0, 596.0, 24.0, &pre.f_medium, "Zero-heap SCADA framing", 0.4, INK, sp, Align::Left);
    c.text(1810.0, 594.0, 12.5, &pre.f_mono, "DNP3  /  IEC 61850 GOOSE  /  NO_STD CORE", 1.3, INK2, sp, Align::Right);
    c.hline(138.0, 612.0, 1672.0, 1.0, INK, 0.22 * sp);

    // Moving packet lane.
    c.hline(138.0, 686.0, 1672.0, 1.0, INK, 0.16 * sp);
    c.set_clip(138.0, 634.0, 1672.0, 74.0);
    for k in 0..7 {
        let rel = (k as f32 * 250.0 + u * 105.0) % 1672.0;
        let x = 138.0 + rel - 96.0;
        let fade = smoothstep(0.0, 110.0, rel) * (1.0 - smoothstep(1672.0 - 110.0, 1672.0, rel));
        let a = sp * fade;
        let is_dnp3 = k % 2 == 0;
        let col = if is_dnp3 { TEAL } else { RED };
        c.rrect(x, 646.0, 96.0, 34.0, 17.0, col, 0.90 * a);
        c.text(x + 48.0, 668.0, 12.5, &pre.f_mono, if is_dnp3 { "DNP3" } else { "GOOSE" }, 1.5, CREAM, 0.96 * a, Align::Center);
    }
    c.reset_clip();

    let cols = [
        (138.0f32, "FRAME INTEGRITY", ["CRC-16/DNP  0xEA82  OK", "CRC-32/IEEE  0xCBF43926  OK", "12 OF 12 PAYLOADS ROUNDTRIP"]),
        (712.0f32, "REJECT GATES", ["CRC  /  BLOCK CRC  /  HEADER", "SHORT  /  LENGTH  /  BOUNDS", "APPID  /  REPLAY  REJECTED 1"]),
        (1296.0f32, "MEMORY  /  BUNDLE", ["NO_STD CORE HEAP SYMBOLS  0", "FIXED-BUFFER PARSE  /  NO ALLOC", "SHA-256 BUNDLE  /  OFFLINE VERIFY OK"]),
    ];
    for (ci, &(x, head, lines)) in cols.iter().enumerate() {
        let ts = 0.55 + ci as f32 * 0.12;
        let ha = sp * smoothstep(ts, ts + 0.3, u);
        c.text(x, 726.0, 12.0, &pre.f_mono, head, 1.4, RED, ha, Align::Left);
        for (li, line) in lines.iter().enumerate() {
            let la = sp * smoothstep(ts + 0.08 + li as f32 * 0.07, ts + 0.34 + li as f32 * 0.07, u);
            let col = if ci == 2 && li == 0 { TEAL } else if li == 2 { INK2 } else { INK };
            c.text(x, 758.0 + li as f32 * 28.0, 13.5, &pre.f_mono, line, 0.45, col, la, Align::Left);
        }
    }

    let ta = env * smoothstep(1.15, 1.65, u);
    c.text(112.0, 944.0, 44.0, &pre.f_display, "Every byte accounted for.", 0.2, INK, ta, Align::Left);
    c.text(1836.0, 938.0, 13.0, &pre.f_mono, "GRID-REV  /  END OF RECORD", 1.5, INK2, ta, Align::Right);
}

// ------------------------------------------------------------------ frame assembly

fn render_frame(c: &mut Canvas, pre: &Pre, t: f32) -> f32 {
    let scene = ((t / SCENE_LEN) as usize).min(SCENES - 1);
    let u = t - scene as f32 * SCENE_LEN;
    c.reset(&pre.backdrop);
    chrome(c, pre, scene, t);
    match scene {
        0 => scene_cover(c, pre, u, t),
        1 => scene_power(c, pre, u, t),
        2 => scene_stability(c, pre, u, t),
        3 => scene_kernels(c, pre, u, t),
        _ => scene_assurance(c, pre, u, t),
    }
    1.0
}

// ------------------------------------------------------------------ render driver

fn find_ffmpeg() -> String {
    if let Ok(p) = std::env::var("FFMPEG") {
        if !p.is_empty() {
            return p;
        }
    }
    for p in ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/usr/bin/ffmpeg"] {
        if std::path::Path::new(p).exists() {
            return p.to_string();
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if let Ok(rd) = std::fs::read_dir(format!("{}/Library", home)) {
            for a in rd.flatten() {
                if let Ok(rd2) = std::fs::read_dir(a.path().join("Python")) {
                    for v in rd2.flatten() {
                        let base = v.path().join("lib/python/site-packages/imageio_ffmpeg/binaries");
                        if let Ok(rd3) = std::fs::read_dir(base) {
                            for f in rd3.flatten() {
                                let p = f.path();
                                if p.is_file() {
                                    return p.to_string_lossy().to_string();
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    "ffmpeg".to_string()
}

fn write_ppm(path: &str, w: usize, h: usize, rgb: &[u8]) {
    let mut f = std::fs::File::create(path).expect("create ppm");
    f.write_all(format!("P6\n{} {}\n255\n", w, h).as_bytes()).expect("ppm header");
    f.write_all(rgb).expect("ppm body");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let t_start = Instant::now();

    if args.len() >= 2 && args[1] == "stills" {
        let dir = if args.len() >= 3 { args[2].clone() } else { "build/stills".to_string() };
        let w: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(3840);
        let h: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(2160);
        std::fs::create_dir_all(&dir).expect("create stills dir");
        let pre = Pre::build(w, h);
        eprintln!("precompute done in {:.2}s (stable {} pts, unstable {} pts)", t_start.elapsed().as_secs_f32(), pre.traj_stable.len(), pre.traj_unstable.len());
        let mut c = Canvas::new(w, h);
        let mut out = vec![0u8; w * h * 3];
        let dither = build_dither();
        let times = [1.8f32, 5.8, 9.8, 14.6, 17.6, 19.2];
        for &t in &times {
            let t0 = Instant::now();
            let fade = render_frame(&mut c, &pre, t);
            frame_to_rgb(&c, fade, &dither, &mut out);
            let path = format!("{}/still_{:05.1}.ppm", dir, t);
            write_ppm(&path, w, h, &out);
            eprintln!("still t={:.1}s -> {} ({:.2}s)", t, path, t0.elapsed().as_secs_f32());
        }
        return;
    }

    let out = args.get(1).cloned().unwrap_or_else(|| "demo/grid_showcase_4k60.mp4".to_string());
    let w: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3840);
    let h: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(2160);
    let fps: u32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(60);
    let seconds: f32 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(SECONDS);
    let total = (seconds * fps as f32).round() as usize;

    let pre = Arc::new(Pre::build(w, h));
    eprintln!("precompute done in {:.2}s ({} x {} @ {} fps, {} frames)", t_start.elapsed().as_secs_f32(), w, h, fps, total);

    std::fs::create_dir_all("build").expect("build dir");
    let wav_path = format!("build/grid_audio_{}x{}.wav", w, h);
    let _ = seconds;
    audio::write_wav(&wav_path);
    let ffmpeg = find_ffmpeg();
    let mut child = Command::new(&ffmpeg)
        .args([
            "-y", "-loglevel", "error",
            "-f", "rawvideo", "-pix_fmt", "rgb24",
            "-s", &format!("{}x{}", w, h), "-r", &fps.to_string(), "-i", "-",
            "-i", &wav_path,
            "-vf", "scale=out_color_matrix=bt709:out_range=tv",
            "-c:v", "libx264", "-preset", "medium", "-crf", "16", "-profile:v", "high",
            "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
            "-c:a", "aac", "-b:a", "256k", "-ar", "48000", "-ac", "2",
            "-shortest", "-movflags", "+faststart", &out,
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("spawn ffmpeg ({}): {}", ffmpeg, e));
    let mut stdin = child.stdin.take().unwrap();

    let dither = Arc::new(build_dither());
    let next = Arc::new(AtomicUsize::new(0));
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let workers = cpus.saturating_sub(2).max(1).min(7);
    let frame_bytes = w * h * 3;
    let (tx, rx) = mpsc::sync_channel::<(usize, Vec<u8>)>(workers * 2);
    let (free_tx, free_rx) = mpsc::sync_channel::<Vec<u8>>(workers * 3);
    for _ in 0..workers * 2 {
        let _ = free_tx.send(vec![0u8; frame_bytes]);
    }
    let free_rx = Arc::new(Mutex::new(free_rx));
    let t_render = Instant::now();
    let mut handles = Vec::new();
    for _ in 0..workers {
        let pre = pre.clone();
        let dither = dither.clone();
        let next = next.clone();
        let tx = tx.clone();
        let free_rx = free_rx.clone();
        handles.push(std::thread::spawn(move || {
            let mut canvas = Canvas::new(w, h);
            loop {
                let f = next.fetch_add(1, Ordering::Relaxed);
                if f >= total {
                    break;
                }
                let t = f as f32 / fps as f32;
                let fade = render_frame(&mut canvas, &pre, t);
                let mut buf = loop {
                    match free_rx.lock().unwrap().recv() {
                        Ok(b) => break b,
                        Err(_) => break vec![0u8; frame_bytes],
                    }
                };
                frame_to_rgb(&canvas, fade, &dither, &mut buf);
                if tx.send((f, buf)).is_err() {
                    break;
                }
            }
        }));
    }
    drop(tx);
    let mut pending: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    let mut next_write = 0usize;
    for (f, data) in rx {
        pending.insert(f, data);
        while let Some(frame) = pending.remove(&next_write) {
            stdin.write_all(&frame).expect("write frame to ffmpeg");
            let _ = free_tx.send(frame);
            next_write += 1;
            if next_write % 60 == 0 || next_write == total {
                let el = t_render.elapsed().as_secs_f32();
                let rate = next_write as f32 / el.max(0.001);
                eprintln!(
                    "frame {}/{} ({:.1}%)  {:.1} fps  eta {:.0}s",
                    next_write,
                    total,
                    100.0 * next_write as f32 / total as f32,
                    rate,
                    (total - next_write) as f32 / rate.max(0.01)
                );
            }
        }
    }
    for hnd in handles {
        let _ = hnd.join();
    }
    drop(stdin);
    let status = child.wait().expect("wait ffmpeg");
    if !status.success() {
        eprintln!("ffmpeg failed: {}", status);
        std::process::exit(1);
    }
    println!(
        "wrote {} ({} frames, {} fps, {}x{}, {} workers) in {:.1}s",
        out,
        total,
        fps,
        w,
        h,
        workers,
        t_start.elapsed().as_secs_f32()
    );
}
