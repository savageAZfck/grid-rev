# grid-rev Traceability Matrix

| Requirement | Source implementation | Verification target | Receipt |
| --- | --- | --- | --- |
| GRID-001 AC convergence | `tools/hifi_grid.rs` `ac_power_flow`, Newton-Raphson Jacobian | `tests/prove_operational.sh` | `ac_converged 1`, `ac_mismatch_max <= 1e-10` |
| GRID-002 AC reference match | `tools/hifi_grid.rs` 9-bus data + `vref` / `aref_deg` | `tests/prove_operational.sh` | `ac_voltage_max_error 0.000369`, `ac_angle_max_error_deg 0.004751`, `ac_reference_match 1` |
| GRID-003 AC power balance | `tools/hifi_grid.rs` loss and slack computation | `tests/prove_operational.sh` | `ac_loss_mw 4.6410`, `ac_power_balance 1` |
| GRID-004 DC power flow | `tools/hifi_grid.rs` `dc_power_flow` | `tests/prove_operational.sh` | `dc_max_injection_residual 4.441e-16`, `dc_solved 1` |
| GRID-005 Swing equilibrium | `tools/hifi_grid.rs` internal EMF, Kron reduction, load shunts | `tests/prove_operational.sh` | `swing_equilibrium_residual 9.548e-15`, `swing_equilibrium_match 1` |
| GRID-006 Swing margins | `tools/hifi_grid.rs` `simulate` RK4 + bisection | `tests/prove_operational.sh` | `swing_stable_margin 1`, `swing_unstable_margin 1` |
| GRID-007 CCT and nadir | `tools/hifi_grid.rs` bisection and frequency tracking | `tests/prove_operational.sh` | `swing_cct_s 0.3025`, `swing_freq_nadir_hz 59.5453` |
| GRID-008 grid_flow reversibility | `src/grid_flow.cy`, `tools/gen_grid.rs` | `tests/prove_grid.sh`, `tests/prove_verilog.sh` | `revcheck max|delta| 0.000000`, `dc_energy_delta 0`, `rewind_max_delta 0` |
| GRID-009 swing_eq reversibility | `src/swing_eq.cy`, `tools/gen_grid.rs` | `tests/prove_grid.sh`, `tests/prove_verilog.sh` | `swing_energy_delta 0`, `swing_coi_drift 0`, `rewind_max_delta 0` |
| GRID-010 relay_plc masking | `src/relay_plc.cy`, `tools/gen_grid.rs` | `tests/prove_grid.sh` | `relay_votes_clean 3`, `relay_votes_single_channel_loss 2`, `relay_single_channel_loss_masked true` |
| GRID-011 rev_emit gates | coyote-apple `rev_emit`, `tests/lib.sh` `rev_emit_kernel` | `tests/prove_grid.sh` | `garbage_bits_max 0`, `landauer_floor_joules 0.0` |
| GRID-012 structural Verilog | `tools/verilog_export/src/main.rs` `emit` | `tests/prove_verilog.sh` | `assign per gate = 1`, behavioral 0 |
| GRID-013 Verilog parity | `tools/verilog_export/src/main.rs` `sim` vs `coyote run` VM wrapper | `tests/prove_verilog.sh` | `PASS verilog ... parity_out=...` |
| GRID-014 energy certificate | `tools/verilog_export/src/main.rs` `cert`, `coyote adiabatic` | `tests/prove_verilog.sh` | `verdict pass`, `garbage_bits_max 0` |
| GRID-015 TMR structure | `tools/verilog_export/src/main.rs` `emit_tmr` | `tests/prove_tmr.sh` | `tmr_replicas 3`, replicas cone count = `base_gates`, `assign tmr_scrub_flag` |
| GRID-016 TMR SEU masking | `tools/verilog_export/src/main.rs` `tmr_sim` | `tests/prove_tmr.sh` | `tmr_seu_injected 64`, `tmr_seu_masked 64`, `tmr_sdc 0` per kernel |
| GRID-017 SCADA roundtrip | `tools/scada_core.rs` encode/decode | `tests/prove_scada.sh` | `payload_roundtrip 12`, `dnp3_crc16_selftest 1`, `crc32_ieee_selftest 1` |
| GRID-018 SCADA rejection | `tools/scada_core.rs`, `tools/scada_frame.rs` | `tests/prove_scada.sh` | CRC/block-CRC/header/short/length/bounds/APPID/replay lines all 1 |
| GRID-019 SCADA zero heap | `tools/scada_core.rs`, `tools/scada_core_nostd.rs`, `tools/static_alloc.rs` | `tests/prove_scada.sh` | 0 heap symbols in no_std object, no heap types in source, 0 undefined heap symbols in binary |
| GRID-020 offline bundle | `tests/audit_bundle.sh`, `tests/verify_audit.sh` | `tests/prove_audit.sh` | `shasum -a 256 -c` all OK |
| GRID-021 films | `demo/render_hq.rs`, `Makefile` `demo` / `demo_hq` | `tests/prove_demo.sh`, `tests/prove_demo_hq.sh` | decode 1920x1080 30 fps and 3840x2160 60 fps, h264 + aac |
| GRID-022 assurance docs | `ASSURANCE_CASE.md`, `nerc_cip_iec61508.json`, `requirements.tsv` | `tests/prove_audit.sh` | files present in bundle; SIL-4 and NERC CIP strings present |

## Safety-case claims to evidence

| Claim | Evidence source |
| --- | --- |
| C1-C3 operational physics | `artifacts/logs/operational_physics.log`, `artifacts/operational_physics.json` |
| C4-C5 reversible kernels | `artifacts/logs/{grid_flow,swing_eq,relay_plc}_{check,revcheck,run}.log`, `artifacts/verilog/*.net.json` |
| C6 Verilog equivalence | `artifacts/logs/{grid_flow,swing_eq,relay_plc}_{emit,cert,sim}.log`, `artifacts/certs/*.json` |
| C7 TMR SEU masking | `artifacts/logs/{grid_flow,swing_eq,relay_plc}_tmr_{emit,sim}.log`, `artifacts/verilog/*_tmr.v` |
| C8 relay channel-loss masking | `artifacts/logs/relay_plc_run.log` |
| C9-C10 SCADA integrity and no-heap | `artifacts/logs/scada_frame.log`, `build/scada_core_nostd.o` symbol gate |
| C11 offline bundle | `artifacts/audit/SHA256SUMS.txt`, `artifacts/logs/verify_audit.log` |
