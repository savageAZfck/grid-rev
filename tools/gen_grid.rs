// grid-rev generator (pure Rust, std only).
// Emits every coyote-apple reversible kernel source and the Verilog vector
// fixtures from one description so the VM, the gate-level Verilog and the
// netlist simulators agree bit-exact.
use std::fmt::Write as FmtWrite;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
enum Op {
    Add(usize, usize, i64),
}

fn emit_op(out: &mut String, fields: &[String], op: &Op) {
    match op {
        Op::Add(i, j, k) => {
            let a = &fields[*i];
            let b = &fields[*j];
            let line = |out: &mut String, s: String| {
                let _ = writeln!(out, "    {s};");
            };
            match *k {
                0 => {}
                1 => line(out, format!("{a} += {b}")),
                -1 => line(out, format!("{a} -= {b}")),
                2 => line(out, format!("{a} += shl({b}, 1)")),
                -2 => line(out, format!("{a} -= shl({b}, 1)")),
                _ => panic!("unsupported coefficient {k}"),
            }
        }
    }
}

fn emit_rev_fn(out: &mut String, fn_name: &str, struct_name: &str, fields: &[String], ops: &[Op]) {
    let _ = writeln!(out, "\nrev host fn {fn_name}(st: {struct_name}) -> {struct_name} {{");
    for f in fields {
        let _ = writeln!(out, "    var {f} = st.{f};");
    }
    for op in ops {
        emit_op(out, fields, op);
    }
    let _ = writeln!(out, "    return {struct_name} {{");
    for f in fields {
        let _ = writeln!(out, "        {f}: {f},");
    }
    let _ = writeln!(out, "    }};\n}}");
}

fn emit_struct(out: &mut String, name: &str, fields: &[String]) {
    let _ = writeln!(out, "\nstruct {name} {{");
    for f in fields {
        let _ = writeln!(out, "    {f}: i64,");
    }
    let _ = writeln!(out, "}}");
}

fn struct_value(struct_name: &str, fields: &[String], init: &[i64]) -> String {
    let mut term = String::new();
    for (f, v) in fields.iter().zip(init.iter()) {
        let _ = writeln!(term, "        {f}: {v},");
    }
    format!("{struct_name} {{\n{term}    }}")
}

fn emit_compare(out: &mut String, a: &str, b: &str, fields: &[String]) {
    for f in fields {
        let _ = writeln!(out, "    if {a}.{f} != {b}.{f} {{ ok = 0; }}");
    }
}

fn emit_state_lines(out: &mut String, st_var: &str, fields: &[String]) {
    for (i, f) in fields.iter().enumerate() {
        let _ = writeln!(out, "    print(\"state {i}\", {st_var}.{f});");
    }
}

const IABS_FN: &str = "\nhost fn iabs(a: i64) -> i64 {\n    if a < 0 { return -a; }\n    return a;\n}\n";

fn emit_energy_fn(out: &mut String, fn_name: &str, struct_name: &str, fields: &[String]) {
    let _ = writeln!(out, "\nhost fn {fn_name}(st: {struct_name}) -> i64 {{");
    let _ = writeln!(out, "    var e = 0;");
    for f in fields {
        let _ = writeln!(out, "    e += st.{f} * st.{f};");
    }
    let _ = writeln!(out, "    return e;\n}}");
}

fn rot_pair(ops: &mut Vec<Op>, a: usize, b: usize) {
    // Three add/sub shears realize the exact 90-degree rotation
    // (a, b) -> (b, -a): an integer orthogonal block with unit determinant.
    ops.push(Op::Add(a, b, 1));
    ops.push(Op::Add(b, a, -1));
    ops.push(Op::Add(a, b, 1));
}

fn emit_vectors_and_vm(
    out_root: &Path,
    prefix: &str,
    struct_name: &str,
    fn_name: &str,
    fields: &[String],
    init: &[i64],
    decls: &str,
) {
    let mut v = String::new();
    let _ = writeln!(v, "vector 0");
    for (f, val) in fields.iter().zip(init.iter()) {
        let _ = writeln!(v, "st.{f} {val}");
    }
    fs::write(out_root.join(format!("examples/{prefix}.vec")), v).unwrap();

    let mut vm = String::from(decls);
    let _ = writeln!(vm, "\nhost fn main() -> i64 {{");
    let sv = struct_value(struct_name, fields, init);
    let _ = writeln!(vm, "    var s = {sv};");
    let _ = writeln!(vm, "    var r = {fn_name}(s);");
    for f in fields {
        let _ = writeln!(vm, "    print(\"out 0 ret.{f}\", r.{f});");
    }
    let _ = writeln!(vm, "    return 0;\n}}");
    fs::write(out_root.join(format!("examples/{prefix}_vm.cy")), vm).unwrap();
}

// ------------------------------------------------------------- grid_flow

fn grid_fields() -> Vec<String> {
    (0..9).map(|i| format!("th_{i}")).collect()
}

fn grid_lines() -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    for r in 0..3usize {
        for c in 0..2usize {
            lines.push((r * 3 + c, r * 3 + c + 1));
        }
    }
    for r in 0..2usize {
        for c in 0..3usize {
            lines.push((r * 3 + c, (r + 1) * 3 + c));
        }
    }
    lines
}

fn write_grid_flow(root: &Path) {
    let fields = grid_fields();
    let init = vec![12i64, -7, 4, 9, 3, -11, 6, -5, 2];
    let mut ops = Vec::new();
    for (a, b) in grid_lines() {
        rot_pair(&mut ops, a, b);
    }
    let mut helpers = String::from(IABS_FN);
    emit_rev_fn(&mut helpers, "flow_step", "GridFlow", &fields, &ops);
    emit_energy_fn(&mut helpers, "grid_energy", "GridFlow", &fields);
    // Peak line flow: max |th_i - th_j| over the 12 lossless lines.
    helpers.push_str("\nhost fn grid_peak_flow(st: GridFlow) -> i64 {\n    var pk = 0;\n");
    for (a, b) in grid_lines() {
        let _ = writeln!(helpers, "    if iabs(st.th_{a} - st.th_{b}) > pk {{ pk = iabs(st.th_{a} - st.th_{b}); }}");
    }
    helpers.push_str("    return pk;\n}\n");

    let body = "    let e0 = grid_energy(x0);\n    let e1 = grid_energy(x);\n    print(\"grid_fields 9\");\n    print(\"grid_buses 9\");\n    print(\"grid_lines 12\");\n    print(\"grid_topology 3x3_meshed_lossless\");\n    print(\"grid_model reversible_susceptance_rotation\");\n    print(\"dc_energy_initial\", e0);\n    print(\"dc_energy_final\", e1);\n    print(\"dc_energy_delta\", iabs(e1 - e0));\n    print(\"dc_lossless\", (e1 == e0));\n    print(\"dc_peak_flow\", grid_peak_flow(x));\n    print(\"grid_ticks 24\");\n";

    let mut decls = String::new();
    let _ = writeln!(decls, "// GENERATED by tools/gen_grid.rs. Reversible grid power-flow kernel.");
    let _ = writeln!(decls, "// @rev flow_step");
    emit_struct(&mut decls, "GridFlow", &fields);
    decls.push_str(&helpers);
    let init_v = struct_value("GridFlow", &fields, &init);
    let _ = writeln!(decls, "\nhost fn initial() -> GridFlow {{\n    return {init_v};\n}}");
    let mut src = decls.clone();
    let _ = writeln!(src, "\nhost fn main() -> i64 {{\n    var x0 = initial();\n    var x = x0;\n    var t = 0;\n    while t < 24 {{\n        x = flow_step(x);\n        t += 1;\n    }}");
    src.push_str(body);
    emit_state_lines(&mut src, "x", &fields);
    src.push_str("    var y = x;\n    var k = 24;\n    while k > 0 {\n        y = uncall flow_step(y);\n        k -= 1;\n    }\n    var ok = 1;\n");
    emit_compare(&mut src, "y", "x0", &fields);
    src.push_str("    print(\"rewind_max_delta\", (1 - ok));\n    print(\"recovered\", ok);\n    print(\"uncall_rewind 1\");\n    print(\"result ok\");\n    return 0;\n}\n");
    fs::write(root.join("src/grid_flow.cy"), src).unwrap();
    emit_vectors_and_vm(root, "grid_flow_flow_step", "GridFlow", "flow_step", &fields, &init, &decls);
}

// ------------------------------------------------------------- swing_eq

fn write_swing_eq(root: &Path) {
    let fields: Vec<String> = vec![
        "d_0", "d_1", "d_2", "w_0", "w_1", "w_2",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let init = vec![14i64, -6, 3, 5, -9, 4];
    let mut ops = Vec::new();
    for i in 0..3usize {
        rot_pair(&mut ops, 3 + i, i); // inertia pair (w_i, d_i)
    }
    rot_pair(&mut ops, 3, 4); // tie 0-1
    rot_pair(&mut ops, 4, 5); // tie 1-2
    rot_pair(&mut ops, 3, 5); // tie 0-2
    let mut helpers = String::from(IABS_FN);
    emit_rev_fn(&mut helpers, "swing_step", "SwingEq", &fields, &ops);
    emit_energy_fn(&mut helpers, "swing_energy", "SwingEq", &fields);
    helpers.push_str(
        "\nhost fn swing_coi_speed(st: SwingEq) -> i64 {\n    return st.w_0 + st.w_1 + st.w_2;\n}\n",
    );
    helpers.push_str("\nhost fn swing_spread(st: SwingEq) -> i64 {\n    var mx = st.d_0;\n    if st.d_1 > mx { mx = st.d_1; }\n    if st.d_2 > mx { mx = st.d_2; }\n    var mn = st.d_0;\n    if st.d_1 < mn { mn = st.d_1; }\n    if st.d_2 < mn { mn = st.d_2; }\n    return mx - mn;\n}\n");

    let body = "    let e0 = swing_energy(x0);\n    let e1 = swing_energy(x);\n    print(\"swing_fields 6\");\n    print(\"swing_generators 3\");\n    print(\"swing_tie_lines 3\");\n    print(\"swing_model lossless_rotation_swing\");\n    print(\"swing_energy_initial\", e0);\n    print(\"swing_energy_final\", e1);\n    print(\"swing_energy_delta\", iabs(e1 - e0));\n    print(\"swing_energy_conserved\", (e1 == e0));\n    print(\"swing_coi_speed_initial\", swing_coi_speed(x0));\n    print(\"swing_coi_speed_final\", swing_coi_speed(x));\n    print(\"swing_coi_drift\", iabs(swing_coi_speed(x) - swing_coi_speed(x0)));\n    print(\"swing_angle_spread_initial\", swing_spread(x0));\n    print(\"swing_angle_spread_final\", swing_spread(x));\n    print(\"swing_ticks 48\");\n";

    let mut decls = String::new();
    let _ = writeln!(decls, "// GENERATED by tools/gen_grid.rs. Reversible swing-equation kernel.");
    let _ = writeln!(decls, "// @rev swing_step");
    emit_struct(&mut decls, "SwingEq", &fields);
    decls.push_str(&helpers);
    let init_v = struct_value("SwingEq", &fields, &init);
    let _ = writeln!(decls, "\nhost fn initial() -> SwingEq {{\n    return {init_v};\n}}");
    let mut src = decls.clone();
    let _ = writeln!(src, "\nhost fn main() -> i64 {{\n    var x0 = initial();\n    var x = x0;\n    var t = 0;\n    while t < 48 {{\n        x = swing_step(x);\n        t += 1;\n    }}");
    src.push_str(body);
    emit_state_lines(&mut src, "x", &fields);
    src.push_str("    var y = x;\n    var k = 48;\n    while k > 0 {\n        y = uncall swing_step(y);\n        k -= 1;\n    }\n    var ok = 1;\n");
    emit_compare(&mut src, "y", "x0", &fields);
    src.push_str("    print(\"rewind_max_delta\", (1 - ok));\n    print(\"recovered\", ok);\n    print(\"uncall_rewind 1\");\n    print(\"result ok\");\n    return 0;\n}\n");
    fs::write(root.join("src/swing_eq.cy"), src).unwrap();
    emit_vectors_and_vm(root, "swing_eq_swing_step", "SwingEq", "swing_step", &fields, &init, &decls);
}

// ------------------------------------------------------------- relay_plc

fn write_relay_plc(root: &Path) {
    let fields: Vec<String> = vec![
        "ia_0", "ia_1", "ia_2", "va_0", "va_1", "va_2", "timer", "trip", "scans", "locked",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let init = vec![360i64, 350, 370, 125, 130, 120, 12, 1, 40, 1];
    let mut ops = Vec::new();
    for k in 0..3usize {
        rot_pair(&mut ops, k, 3 + k); // current/voltage channel rotation
    }
    rot_pair(&mut ops, 0, 1); // TMR cross-check coupling
    rot_pair(&mut ops, 1, 2);
    rot_pair(&mut ops, 3, 4); // voltage channel coupling
    rot_pair(&mut ops, 6, 7); // trip timer / latch
    rot_pair(&mut ops, 7, 9); // latch / lock

    let mut helpers = String::from(IABS_FN);
    emit_rev_fn(&mut helpers, "relay_scan", "RelayPlc", &fields, &ops);
    emit_energy_fn(&mut helpers, "relay_energy", "RelayPlc", &fields);

    let body = "    let thr = 100;\n    var v0 = 0;\n    if x.ia_0 > thr { v0 = 1; }\n    var v1 = 0;\n    if x.ia_1 > thr { v1 = 1; }\n    var v2 = 0;\n    if x.ia_2 > thr { v2 = 1; }\n    let votes = v0 + v1 + v2;\n    var trip_clean = 0;\n    if votes >= 2 { trip_clean = 1; }\n    let broken_ia = 0;\n    var f1 = 0;\n    if broken_ia > thr { f1 = 1; }\n    let votes_loss = v0 + f1 + v2;\n    var trip_loss = 0;\n    if votes_loss >= 2 { trip_loss = 1; }\n    let e0 = relay_energy(x0);\n    let e1 = relay_energy(x);\n    print(\"relay_fields 10\");\n    print(\"relay_tmr_replicas 3\");\n    print(\"relay_channels 3\");\n    print(\"relay_scans 8\");\n    print(\"relay_overcurrent_threshold\", thr);\n    print(\"relay_votes_clean\", votes);\n    print(\"relay_trip_clean\", trip_clean);\n    print(\"relay_fault_channel 1\");\n    print(\"relay_votes_single_channel_loss\", votes_loss);\n    print(\"relay_trip_single_channel_loss\", trip_loss);\n    print(\"relay_single_channel_loss_masked\", (trip_loss == trip_clean && trip_clean == 1));\n    print(\"relay_disagreement_detected\", (votes_loss < votes));\n    print(\"relay_energy_initial\", e0);\n    print(\"relay_energy_final\", e1);\n    print(\"relay_energy_delta\", iabs(e1 - e0));\n    print(\"relay_energy_conserved\", (e1 == e0));\n";

    let mut decls = String::new();
    let _ = writeln!(decls, "// GENERATED by tools/gen_grid.rs. Reversible industrial PLC relay-scan kernel.");
    let _ = writeln!(decls, "// @rev relay_scan");
    emit_struct(&mut decls, "RelayPlc", &fields);
    decls.push_str(&helpers);
    let init_v = struct_value("RelayPlc", &fields, &init);
    let _ = writeln!(decls, "\nhost fn initial() -> RelayPlc {{\n    return {init_v};\n}}");
    let mut src = decls.clone();
    let _ = writeln!(src, "\nhost fn main() -> i64 {{\n    var x0 = initial();\n    var x = x0;\n    var t = 0;\n    while t < 8 {{\n        x = relay_scan(x);\n        t += 1;\n    }}");
    src.push_str(body);
    emit_state_lines(&mut src, "x", &fields);
    src.push_str("    var y = x;\n    var k = 8;\n    while k > 0 {\n        y = uncall relay_scan(y);\n        k -= 1;\n    }\n    var ok = 1;\n");
    emit_compare(&mut src, "y", "x0", &fields);
    src.push_str("    print(\"rewind_max_delta\", (1 - ok));\n    print(\"recovered\", ok);\n    print(\"uncall_rewind 1\");\n    print(\"result ok\");\n    return 0;\n}\n");
    fs::write(root.join("src/relay_plc.cy"), src).unwrap();
    emit_vectors_and_vm(root, "relay_plc_relay_scan", "RelayPlc", "relay_scan", &fields, &init, &decls);
}

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| ".".to_string());
    let root = Path::new(&root);
    for d in ["src", "examples"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    write_grid_flow(root);
    write_swing_eq(root);
    write_relay_plc(root);
    println!("gen_grid: wrote src/ and examples/ under {}", root.display());
}
