// grid-rev operational power-grid physics solver (pure Rust, std only).
//
// Layer 1 of the two-layer architecture: floating-point AC/DC power flow and
// transient swing-equation physics for a 9-bus, 3-machine meshed grid, with
// self-checking residuals against published reference values.
//
//   hifi_grid                 print key=value receipts
//   hifi_grid --json out.json also write the receipt JSON
use std::f64::consts::PI;
use std::ops::{Add, Div, Mul, Sub};

#[derive(Clone, Copy)]
struct C {
    re: f64,
    im: f64,
}

impl C {
    fn new(re: f64, im: f64) -> C {
        C { re, im }
    }
    fn zero() -> C {
        C { re: 0.0, im: 0.0 }
    }
    fn one() -> C {
        C { re: 1.0, im: 0.0 }
    }
    fn conj(self) -> C {
        C { re: self.re, im: -self.im }
    }
    fn abs(self) -> f64 {
        (self.re * self.re + self.im * self.im).sqrt()
    }
}

impl Add for C {
    type Output = C;
    fn add(self, o: C) -> C {
        C::new(self.re + o.re, self.im + o.im)
    }
}
impl Sub for C {
    type Output = C;
    fn sub(self, o: C) -> C {
        C::new(self.re - o.re, self.im - o.im)
    }
}
impl Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        C::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
}
impl Div for C {
    type Output = C;
    fn div(self, o: C) -> C {
        let d = o.re * o.re + o.im * o.im;
        C::new((self.re * o.re + self.im * o.im) / d, (self.im * o.re - self.re * o.im) / d)
    }
}

const NB: usize = 9;
const NL: usize = 9;
const BASE_MVA: f64 = 100.0;
const SLACK: usize = 0;
const PQ: [usize; 6] = [3, 4, 5, 6, 7, 8];

struct Line {
    from: usize,
    to: usize,
    r: f64,
    x: f64,
    b: f64, // total line charging susceptance (pu)
}

const LINES: [Line; NL] = [
    Line { from: 0, to: 3, r: 0.0, x: 0.0576, b: 0.0 },
    Line { from: 3, to: 4, r: 0.017, x: 0.092, b: 0.158 },
    Line { from: 4, to: 5, r: 0.039, x: 0.17, b: 0.358 },
    Line { from: 2, to: 5, r: 0.0, x: 0.0586, b: 0.0 },
    Line { from: 5, to: 6, r: 0.0119, x: 0.1008, b: 0.209 },
    Line { from: 6, to: 7, r: 0.0085, x: 0.072, b: 0.149 },
    Line { from: 7, to: 1, r: 0.0, x: 0.0625, b: 0.0 },
    Line { from: 7, to: 8, r: 0.032, x: 0.161, b: 0.306 },
    Line { from: 8, to: 3, r: 0.01, x: 0.085, b: 0.176 },
];

fn build_ybus(omit_line: Option<usize>, fault_bus: Option<(usize, f64)>) -> Vec<Vec<C>> {
    let mut y = vec![vec![C::zero(); NB]; NB];
    for (k, l) in LINES.iter().enumerate() {
        if omit_line == Some(k) {
            continue;
        }
        let z = C::new(l.r, l.x);
        let yl = C::one().div(z);
        let ysh = C::new(0.0, l.b * 0.5);
        y[l.from][l.from] = y[l.from][l.from] + yl + ysh;
        y[l.to][l.to] = y[l.to][l.to] + yl + ysh;
        y[l.from][l.to] = y[l.from][l.to] - yl;
        y[l.to][l.from] = y[l.to][l.from] - yl;
    }
    if let Some((b, g)) = fault_bus {
        y[b][b] = y[b][b] + C::new(g, 0.0);
    }
    y
}

fn pcalc_qcalc(y: &[Vec<C>], v: &[f64], th: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let mut p = vec![0.0; NB];
    let mut q = vec![0.0; NB];
    for i in 0..NB {
        for j in 0..NB {
            let g = y[i][j].re;
            let b = y[i][j].im;
            let d = th[i] - th[j];
            p[i] += v[i] * v[j] * (g * d.cos() + b * d.sin());
            q[i] += v[i] * v[j] * (g * d.sin() - b * d.cos());
        }
    }
    (p, q)
}

fn solve_real(a: &mut [Vec<f64>], b: &mut [f64]) -> bool {
    let n = b.len();
    for col in 0..n {
        let mut piv = col;
        for r in col + 1..n {
            if a[r][col].abs() > a[piv][col].abs() {
                piv = r;
            }
        }
        if a[piv][col].abs() < 1e-14 {
            return false;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in col + 1..n {
            let f = a[r][col] / a[col][col];
            if f == 0.0 {
                continue;
            }
            for c in col..n {
                a[r][c] -= f * a[col][c];
            }
            b[r] -= f * b[col];
        }
    }
    for i in (0..n).rev() {
        let mut s = b[i];
        for c in i + 1..n {
            s -= a[i][c] * b[c];
        }
        b[i] = s / a[i][i];
    }
    true
}

fn inv_complex(m: &[Vec<C>]) -> Vec<Vec<C>> {
    let n = m.len();
    let mut a: Vec<Vec<C>> = m.to_vec();
    let mut inv = vec![vec![C::zero(); n]; n];
    for i in 0..n {
        inv[i][i] = C::one();
    }
    for col in 0..n {
        let mut piv = col;
        for r in col + 1..n {
            if a[r][col].abs() > a[piv][col].abs() {
                piv = r;
            }
        }
        a.swap(col, piv);
        inv.swap(col, piv);
        let d = a[col][col];
        for c in 0..n {
            a[col][c] = a[col][c].div(d);
            inv[col][c] = inv[col][c].div(d);
        }
        for r in 0..n {
            if r == col {
                continue;
            }
            let f = a[r][col];
            if f.abs() < 1e-300 {
                continue;
            }
            for c in 0..n {
                a[r][c] = a[r][c] - f * a[col][c];
                inv[r][c] = inv[r][c] - f * inv[col][c];
            }
        }
    }
    inv
}

fn add_load_shunts(y: &mut [Vec<C>], v: &[f64]) {
    // Constant-impedance load model at the solved pre-fault voltages.
    let loads = [(4usize, 0.90, 0.30), (6, 1.00, 0.35), (8, 1.25, 0.50)];
    for (b, p, q) in loads {
        let v2 = v[b] * v[b];
        y[b][b] = y[b][b] + C::new(p / v2, -q / v2);
    }
}

fn build_yfull_with_gens(y_net: &[Vec<C>], xd: &[f64; 3]) -> Vec<Vec<C>> {
    let n = NB + 3;
    let mut y = vec![vec![C::zero(); n]; n];
    for i in 0..NB {
        for j in 0..NB {
            y[i][j] = y_net[i][j];
        }
    }
    for g in 0..3 {
        let ig = NB + g;
        let yg = C::new(0.0, -1.0 / xd[g]); // 1 / (j xd)
        y[ig][ig] = y[ig][ig] + yg;
        y[g][g] = y[g][g] + yg;
        y[ig][g] = y[ig][g] - yg;
        y[g][ig] = y[g][ig] - yg;
    }
    y
}

fn kron_reduce(yfull: &[Vec<C>], n_net: usize, n_int: usize) -> Vec<Vec<C>> {
    let y_nn: Vec<Vec<C>> = (0..n_net).map(|i| yfull[i][..n_net].to_vec()).collect();
    let inv = inv_complex(&y_nn);
    // t[a][m] = sum_k Y[int_a][k] * inv[k][m]
    let mut t = vec![vec![C::zero(); n_net]; n_int];
    for a in 0..n_int {
        for m in 0..n_net {
            let mut s = C::zero();
            for k in 0..n_net {
                s = s + yfull[n_net + a][k] * inv[k][m];
            }
            t[a][m] = s;
        }
    }
    let mut yred = vec![vec![C::zero(); n_int]; n_int];
    for a in 0..n_int {
        for b in 0..n_int {
            let mut s = yfull[n_net + a][n_net + b];
            for m in 0..n_net {
                s = s - t[a][m] * yfull[m][n_net + b];
            }
            yred[a][b] = s;
        }
    }
    yred
}

fn ac_power_flow() -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, usize, f64, bool) {
    let y = build_ybus(None, None);
    let mut pload = [0.0f64; NB];
    let mut qload = [0.0f64; NB];
    pload[4] = 0.90;
    qload[4] = 0.30;
    pload[6] = 1.00;
    qload[6] = 0.35;
    pload[8] = 1.25;
    qload[8] = 0.50;
    let mut pgen = [0.0f64; NB];
    pgen[1] = 1.63;
    pgen[2] = 0.85;
    let vset = [1.04f64, 1.025, 1.025];
    let mut pspec = vec![0.0; NB];
    let mut qspec = vec![0.0; NB];
    for i in 0..NB {
        pspec[i] = pgen[i] - pload[i];
        qspec[i] = -qload[i];
    }
    let mut v = vec![1.0f64; NB];
    for g in 0..3 {
        v[g] = vset[g];
    }
    let mut th = vec![0.0f64; NB];
    let mut converged = false;
    let mut iters = 0usize;
    let mut maxmis = f64::INFINITY;
    for it in 0..30 {
        let (pc, qc) = pcalc_qcalc(&y, &v, &th);
        let mut mis = vec![0.0; 14];
        for (k, bus) in (1..NB).enumerate() {
            mis[k] = pspec[bus] - pc[bus];
        }
        for (k, &bus) in PQ.iter().enumerate() {
            mis[8 + k] = qspec[bus] - qc[bus];
        }
        maxmis = mis.iter().fold(0.0f64, |a, &b| a.max(b.abs()));
        if maxmis < 1e-10 {
            converged = true;
            iters = it;
            break;
        }
        let mut jac = vec![vec![0.0f64; 14]; 14];
        for (row, bus_i) in (1..NB).enumerate() {
            for (col, bus_j) in (1..NB).enumerate() {
                let g = y[bus_i][bus_j].re;
                let b = y[bus_i][bus_j].im;
                let d = th[bus_i] - th[bus_j];
                jac[row][col] = if bus_i == bus_j {
                    -qc[bus_i] - b * v[bus_i] * v[bus_i]
                } else {
                    v[bus_i] * v[bus_j] * (g * d.sin() - b * d.cos())
                };
            }
            for (k, &bus_j) in PQ.iter().enumerate() {
                let col = 8 + k;
                let g = y[bus_i][bus_j].re;
                let b = y[bus_i][bus_j].im;
                let d = th[bus_i] - th[bus_j];
                jac[row][col] = if bus_i == bus_j {
                    pc[bus_i] / v[bus_i] + g * v[bus_i]
                } else {
                    v[bus_i] * (g * d.cos() + b * d.sin())
                };
            }
        }
        for (rowq, &bus_i) in PQ.iter().enumerate() {
            let row = 8 + rowq;
            for (col, bus_j) in (1..NB).enumerate() {
                let g = y[bus_i][bus_j].re;
                let b = y[bus_i][bus_j].im;
                let d = th[bus_i] - th[bus_j];
                jac[row][col] = if bus_i == bus_j {
                    pc[bus_i] - g * v[bus_i] * v[bus_i]
                } else {
                    -v[bus_i] * v[bus_j] * (g * d.cos() + b * d.sin())
                };
            }
            for (k, &bus_j) in PQ.iter().enumerate() {
                let col = 8 + k;
                let g = y[bus_i][bus_j].re;
                let b = y[bus_i][bus_j].im;
                let d = th[bus_i] - th[bus_j];
                jac[row][col] = if bus_i == bus_j {
                    qc[bus_i] / v[bus_i] - b * v[bus_i]
                } else {
                    v[bus_i] * (g * d.sin() - b * d.cos())
                };
            }
        }
        if !solve_real(&mut jac, &mut mis) {
            break;
        }
        for (k, bus) in (1..NB).enumerate() {
            th[bus] += mis[k];
        }
        for (k, &bus) in PQ.iter().enumerate() {
            v[bus] += mis[8 + k];
        }
        iters = it + 1;
    }
    let (pc, qc) = pcalc_qcalc(&y, &v, &th);
    (v, th, pc, qc, iters, maxmis, converged)
}

fn dc_power_flow() -> (Vec<f64>, f64, Vec<f64>) {
    let mut pload = [0.0f64; NB];
    pload[4] = 0.90;
    pload[6] = 1.00;
    pload[8] = 1.25;
    let mut pgen = [0.0f64; NB];
    pgen[1] = 1.63;
    pgen[2] = 0.85;
    let mut pspec = [0.0f64; NB];
    for i in 0..NB {
        pspec[i] = pgen[i] - pload[i];
    }
    let mut bmat = vec![vec![0.0f64; 8]; 8];
    for l in LINES.iter() {
        let b = 1.0 / l.x;
        let f = l.from;
        let t = l.to;
        if f != SLACK {
            bmat[f - 1][f - 1] += b;
        }
        if t != SLACK {
            bmat[t - 1][t - 1] += b;
        }
        if f != SLACK && t != SLACK {
            bmat[f - 1][t - 1] -= b;
            bmat[t - 1][f - 1] -= b;
        }
    }
    let mut rhs: Vec<f64> = (1..NB).map(|i| pspec[i]).collect();
    solve_real(&mut bmat, &mut rhs);
    let mut th = vec![0.0f64; NB];
    for i in 1..NB {
        th[i] = rhs[i - 1];
    }
    let mut flows = vec![0.0f64; NL];
    let mut inj = vec![0.0f64; NB];
    for (k, l) in LINES.iter().enumerate() {
        let f = (th[l.from] - th[l.to]) / l.x;
        flows[k] = f;
        inj[l.from] += f;
        inj[l.to] -= f;
    }
    let mut residual = 0.0f64;
    for i in 0..NB {
        let want = if i == SLACK { inj[i] } else { pspec[i] };
        residual = residual.max((inj[i] - want).abs());
    }
    (th, residual, flows)
}

fn pe_all(yred: &[Vec<C>], emag: &[f64; 3], d: &[f64; 3]) -> [f64; 3] {
    let mut p = [0.0f64; 3];
    for i in 0..3 {
        let mut s = 0.0;
        for j in 0..3 {
            let dd = d[i] - d[j];
            s += emag[i] * emag[j] * (yred[i][j].re * dd.cos() + yred[i][j].im * dd.sin());
        }
        p[i] = s;
    }
    p
}

const H: [f64; 3] = [23.64, 6.4, 3.01];
const WB: f64 = 2.0 * PI * 60.0;

fn rhs(
    yred: &[Vec<C>],
    emag: &[f64; 3],
    pm: &[f64; 3],
    d: &[f64; 3],
    w: &[f64; 3],
) -> ([f64; 3], [f64; 3]) {
    let pe = pe_all(yred, emag, d);
    let mut dd = [0.0f64; 3];
    let mut dw = [0.0f64; 3];
    for i in 0..3 {
        dd[i] = WB * w[i];
        dw[i] = (pm[i] - pe[i]) / (2.0 * H[i]);
    }
    (dd, dw)
}

fn simulate(
    yred_fault: &[Vec<C>],
    yred_post: &[Vec<C>],
    emag: &[f64; 3],
    pm: &[f64; 3],
    delta0: &[f64; 3],
    t_clear: f64,
    t_end: f64,
) -> (bool, f64, f64, f64) {
    let dt = 1.0 / 400.0;
    let steps = (t_end / dt).round() as usize;
    let mut d = *delta0;
    let mut w = [0.0f64; 3];
    let mut max_sep = 0.0f64;
    let mut fmin = 60.0f64;
    let mut fmax = 60.0f64;
    let mut stable = true;
    for step in 0..steps {
        let t = step as f64 * dt;
        let yred: &[Vec<C>] = if t < t_clear { yred_fault } else { yred_post };
        let (kd1, kw1) = rhs(yred, emag, pm, &d, &w);
        let mut d2 = [0.0f64; 3];
        let mut w2 = [0.0f64; 3];
        for i in 0..3 {
            d2[i] = d[i] + 0.5 * dt * kd1[i];
            w2[i] = w[i] + 0.5 * dt * kw1[i];
        }
        let (kd2, kw2) = rhs(yred, emag, pm, &d2, &w2);
        let mut d3 = [0.0f64; 3];
        let mut w3 = [0.0f64; 3];
        for i in 0..3 {
            d3[i] = d[i] + 0.5 * dt * kd2[i];
            w3[i] = w[i] + 0.5 * dt * kw2[i];
        }
        let (kd3, kw3) = rhs(yred, emag, pm, &d3, &w3);
        let mut d4 = [0.0f64; 3];
        let mut w4 = [0.0f64; 3];
        for i in 0..3 {
            d4[i] = d[i] + dt * kd3[i];
            w4[i] = w[i] + dt * kw3[i];
        }
        let (kd4, kw4) = rhs(yred, emag, pm, &d4, &w4);
        for i in 0..3 {
            d[i] += dt / 6.0 * (kd1[i] + 2.0 * kd2[i] + 2.0 * kd3[i] + kd4[i]);
            w[i] += dt / 6.0 * (kw1[i] + 2.0 * kw2[i] + 2.0 * kw3[i] + kw4[i]);
            let f = 60.0 * (1.0 + w[i]);
            if f < fmin {
                fmin = f;
            }
            if f > fmax {
                fmax = f;
            }
        }
        for i in 0..3 {
            for j in i + 1..3 {
                let sep = (d[i] - d[j]).abs();
                if sep > max_sep {
                    max_sep = sep;
                }
            }
        }
        if max_sep >= PI {
            stable = false;
            break;
        }
    }
    (stable, fmin, fmax, max_sep * 180.0 / PI)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut json_path: Option<String> = None;
    if args.len() >= 3 && args[1] == "--json" {
        json_path = Some(args[2].clone());
    }

    // ---- AC power flow ----
    let (v, th, pc, qc, iters, maxmis, converged) = ac_power_flow();
    let vref = [1.04f64, 1.025, 1.025, 1.026, 1.013, 1.032, 1.016, 1.026, 0.996];
    let aref_deg = [0.0f64, 9.28, 4.66, -2.22, -3.69, 1.97, 0.73, 3.72, -3.99];
    let mut v_err = 0.0f64;
    let mut a_err = 0.0f64;
    for i in 0..NB {
        v_err = v_err.max((v[i] - vref[i]).abs());
        let deg = th[i] * 180.0 / PI;
        a_err = a_err.max((deg - aref_deg[i]).abs());
    }
    let pload_total = 1.25 + 0.90 + 1.00;
    let pgen_slack = pc[0];
    let pgen_total = pgen_slack + 1.63 + 0.85;
    // Independent loss check: sum |I_series|^2 R over all nine branches and
    // compare it with the net bus injection (generation minus load).
    let mut branch_loss_pu = 0.0f64;
    for l in LINES.iter() {
        let vi = C::new(v[l.from] * th[l.from].cos(), v[l.from] * th[l.from].sin());
        let vj = C::new(v[l.to] * th[l.to].cos(), v[l.to] * th[l.to].sin());
        let i = vi.sub(vj).div(C::new(l.r, l.x));
        branch_loss_pu += (i.re * i.re + i.im * i.im) * l.r;
    }
    let losses_mw = branch_loss_pu * BASE_MVA;
    let net_injection_mw = (pgen_total - pload_total) * BASE_MVA;
    let power_balance = (losses_mw - net_injection_mw).abs() < 1e-5 && losses_mw > 0.0;
    let reference_match = v_err < 0.003 && a_err < 0.20;
    let ac_ok = converged && maxmis < 1e-10 && reference_match && power_balance;

    // ---- DC power flow ----
    let (_th_dc, dc_residual, dc_flows) = dc_power_flow();
    let dc_ok = dc_residual < 1e-9;

    // ---- Swing equation (3-machine classical model) ----
    let y_net = build_ybus(None, None);
    let xd = [0.0608f64, 0.1198, 0.1813];
    let mut emag = [0.0f64; 3];
    let mut edelta = [0.0f64; 3];
    for g in 0..3 {
        let vc = C::new(v[g] * th[g].cos(), v[g] * th[g].sin());
        let s = C::new(pc[g], qc[g]);
        let iv = s.div(vc).conj();
        let e = vc + C::new(0.0, xd[g]) * iv;
        emag[g] = e.abs();
        edelta[g] = e.im.atan2(e.re);
    }
    let mut y_load_net = y_net.clone();
    add_load_shunts(&mut y_load_net, &v);
    let y_pre_full = build_yfull_with_gens(&y_load_net, &xd);
    let yred_pre = kron_reduce(&y_pre_full, NB, 3);
    let pm = pe_all(&yred_pre, &emag, &edelta);
    let mut eq_res = 0.0f64;
    for g in 0..3 {
        eq_res = eq_res.max((pm[g] - pc[g]).abs());
    }
    let eq_ok = eq_res < 1e-7;

    // Fault at bus 7 (index 6) with a large shunt, post-fault trip line 5-6 (6-7).
    let mut y_fault = build_ybus(None, Some((6, 1.0e4)));
    add_load_shunts(&mut y_fault, &v);
    let mut y_post = build_ybus(Some(4), None);
    add_load_shunts(&mut y_post, &v);
    let yred_fault = kron_reduce(&build_yfull_with_gens(&y_fault, &xd), NB, 3);
    let yred_post = kron_reduce(&build_yfull_with_gens(&y_post, &xd), NB, 3);

    let (st_lo0, _, _, _) = simulate(&yred_fault, &yred_post, &emag, &pm, &edelta, 0.02, 2.0);
    let (st_hi0, _, _, _) = simulate(&yred_fault, &yred_post, &emag, &pm, &edelta, 0.80, 2.0);
    let mut cct = 0.5f64;
    if st_lo0 && !st_hi0 {
        let mut lo = 0.02f64;
        let mut hi = 0.80f64;
        for _ in 0..16 {
            let mid = 0.5 * (lo + hi);
            let (st, _, _, _) = simulate(&yred_fault, &yred_post, &emag, &pm, &edelta, mid, 2.0);
            if st {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        cct = 0.5 * (lo + hi);
    }
    let (stable, fmin, fmax, max_sep_deg) =
        simulate(&yred_fault, &yred_post, &emag, &pm, &edelta, 0.85 * cct, 2.0);
    let (stable_after, _, _, _) =
        simulate(&yred_fault, &yred_post, &emag, &pm, &edelta, 1.15 * cct, 2.0);
    let unstable = !stable_after;
    let swing_ok = eq_ok && stable && unstable && cct > 0.05 && cct < 0.6 && fmin > 59.0;

    let bool_i = |b: bool| if b { 1 } else { 0 };
    println!("ac_buses {}", NB);
    println!("ac_branches {}", NL);
    println!("ac_newton_iterations {}", iters);
    println!("ac_mismatch_max {:.3e}", maxmis);
    println!("ac_converged {}", bool_i(converged && maxmis < 1e-10));
    println!("ac_voltage_max_error {:.6}", v_err);
    println!("ac_angle_max_error_deg {:.6}", a_err);
    println!("ac_reference_match {}", bool_i(reference_match));
    println!("ac_loss_mw {:.4}", losses_mw);
    println!("ac_generation_mw {:.4}", pgen_total * BASE_MVA);
    println!("ac_load_mw {:.4}", pload_total * BASE_MVA);
    println!("ac_power_balance {}", bool_i(power_balance));
    println!("ac_slack_pg_mw {:.4}", pgen_slack * BASE_MVA);
    println!("dc_buses {}", NB);
    println!("dc_branches {}", NL);
    println!("dc_max_injection_residual {:.3e}", dc_residual);
    println!("dc_solved {}", bool_i(dc_ok));
    println!("dc_flow_1_4_mw {:.4}", dc_flows[0] * BASE_MVA);
    println!("swing_machines 3");
    println!("swing_fault_bus 7");
    println!("swing_cleared_branch 6-7");
    println!("swing_rk4_dt_s 0.0025");
    println!("swing_equilibrium_residual {:.3e}", eq_res);
    println!("swing_equilibrium_match {}", bool_i(eq_ok));
    println!("swing_cct_s {:.4}", cct);
    println!("swing_stable_margin {}", bool_i(stable));
    println!("swing_unstable_margin {}", bool_i(unstable));
    println!("swing_freq_nadir_hz {:.4}", fmin);
    println!("swing_freq_max_hz {:.4}", fmax);
    println!("swing_max_rotor_sep_deg {:.2}", max_sep_deg);
    let all_ok = ac_ok && dc_ok && swing_ok;
    println!("result {}", if all_ok { "ok" } else { "fail" });

    if let Some(path) = json_path {
        let mut j = String::new();
        j.push_str("{\n");
        j.push_str("  \"solver\": \"grid-rev hifi_grid\",\n");
        j.push_str(&format!("  \"ac_newton_iterations\": {},\n", iters));
        j.push_str(&format!("  \"ac_mismatch_max\": {:.6e},\n", maxmis));
        j.push_str(&format!("  \"ac_converged\": {},\n", bool_i(converged && maxmis < 1e-10)));
        j.push_str(&format!("  \"ac_voltage_max_error\": {:.6},\n", v_err));
        j.push_str(&format!("  \"ac_angle_max_error_deg\": {:.6},\n", a_err));
        j.push_str(&format!("  \"ac_reference_match\": {},\n", bool_i(reference_match)));
        j.push_str(&format!("  \"ac_loss_mw\": {:.4},\n", losses_mw));
        j.push_str(&format!("  \"ac_generation_mw\": {:.4},\n", pgen_total * BASE_MVA));
        j.push_str(&format!("  \"ac_load_mw\": {:.4},\n", pload_total * BASE_MVA));
        j.push_str(&format!("  \"ac_power_balance\": {},\n", bool_i(power_balance)));
        j.push_str(&format!("  \"dc_max_injection_residual\": {:.6e},\n", dc_residual));
        j.push_str(&format!("  \"dc_solved\": {},\n", bool_i(dc_ok)));
        j.push_str(&format!("  \"dc_flow_1_4_mw\": {:.4},\n", dc_flows[0] * BASE_MVA));
        j.push_str(&format!("  \"swing_equilibrium_residual\": {:.6e},\n", eq_res));
        j.push_str(&format!("  \"swing_cct_s\": {:.4},\n", cct));
        j.push_str(&format!("  \"swing_stable_margin\": {},\n", bool_i(stable)));
        j.push_str(&format!("  \"swing_unstable_margin\": {},\n", bool_i(unstable)));
        j.push_str(&format!("  \"swing_freq_nadir_hz\": {:.4},\n", fmin));
        j.push_str(&format!("  \"swing_max_rotor_sep_deg\": {:.2},\n", max_sep_deg));
        j.push_str(&format!("  \"result\": \"{}\"\n", if all_ok { "ok" } else { "fail" }));
        j.push_str("}\n");
        std::fs::write(&path, j).expect("write json");
    }
    if !all_ok {
        std::process::exit(1);
    }
}
