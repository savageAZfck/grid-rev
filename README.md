# grid-rev

Fail-closed, exact-reversible operational power-grid assurance engine in pure Rust and `coyote-apple` (`.cy`) kernels. It runs AC/DC power flow and transient swing-equation physics for a 9-bus, 3-machine grid, exact-integer reversible `.cy` kernels with bit-exact `uncall` rewind, triple-modular-redundant (TMR) industrial PLC Verilog with single-event-upset masking, a zero-heap `no_std` DNP3 / IEC 61850 GOOSE SCADA telemetry core, an offline NERC CIP / IEC 61508 SIL-4 assurance bundle, and a 4K60 showcase film. No Python, no CoreML, no external scientific libraries. `ffmpeg` is used only to encode the MP4 films. The film font atlas is built once by a small CoreText Swift helper (`demo/gen_font_atlas.swift`); rendering stays pure Rust.

## Quick start

```sh
make build       # build generator, physics solver, SCADA tools, renderer and Verilog exporter
make fonts       # optional: rebuild the font atlas with CoreText (demo/fonts/*.bin)
make gen         # regenerate all .cy kernels, vectors and VM wrappers
make prove       # run every fail-closed proof harness + 1080p demo + audit bundle
make demo_hq     # render and decode-check the 4K60 showcase film
make clean
```

`COYOTE` overrides the `coyote-apple` binary path (default `$HOME/coyote-apple/target/release/coyote-apple`). `FFMPEG` overrides the encoder path.

## Proof targets

```sh
make prove_grid        # check + revcheck + rev_emit + run for grid_flow, swing_eq, relay_plc
make prove_operational # hifi_grid AC/DC power flow + swing equation receipts
make prove_scada       # DNP3 + IEC 61850 GOOSE framing gates and no_std zero-heap symbol gate
make prove_verilog     # structural Verilog (1 assign per gate), energy cert, Verilog==VM parity
make prove_tmr         # TMR emit structure + 192 single-lane SEU trials, 0 silent data corruptions
make prove_audit       # offline assurance bundle + SHA-256 verification
make prove_demo        # 1080p30 showcase MP4 decode gate
make prove_demo_hq     # 3840x2160 60 fps showcase MP4 decode gate
make prove             # all of the above (except 4K60 render)
```

## Architecture

| Path | Purpose |
| --- | --- |
| `tools/gen_grid.rs` | Deterministic pure-Rust generator for the `.cy` kernels, example vectors and VM wrappers. |
| `src/grid_flow.cy` | Reversible 3x3 meshed grid (`flow_step`): 9 bus-angle lanes, 12 lossless line couplings built from exact integer 90-degree rotations, energy delta 0, `uncall` rewind. |
| `src/swing_eq.cy` | Reversible swing-equation kernel (`swing_step`): 3 rotor angles, 3 speeds, 3 tie lines, 48 ticks, COI drift 0, energy delta 0, `uncall` rewind. |
| `src/relay_plc.cy` | Reversible industrial PLC relay scan (`relay_scan`): 3 TMR current replicas, 3 voltage lanes, trip timer/latch, overcurrent trip, single-channel loss masking. |
| `tools/hifi_grid.rs` | Operational physics layer: 9-bus Newton-Raphson AC power flow (published reference match), lossless DC power flow, 3-machine classical swing equation with RK4, Kron reduction, fault clearing, bisection critical clearing time. |
| `tools/verilog_export/` | Structural Verilog emitter (`emit`, `--tmr`), gate-level simulator (`sim`), energy certificate merger (`cert`) and TMR SEU simulator (`tmr-sim`). |
| `tools/scada_core.rs` | `no_std` fixed-buffer SCADA framing core: DNP3 link frame (CRC-16/DNP, 16-byte blocks), IEC 61850 GOOSE-like frame (CRC-32/IEEE), replay guard. |
| `tools/scada_frame.rs`, `tools/static_alloc.rs` | Host SCADA selftest harness on a fixed static arena; rejects bad CRC, header, short, length, bounds and replay. |
| `tools/scada_core_nostd.rs` | `no_std` wrapper compiled to an object and checked for zero heap symbols. |
| `demo/render_hq.rs`, `demo/gfx.rs`, `demo/audio.rs` | Pure-Rust film renderer: daylight engineering-dossier art direction on warm paper, real CoreText font atlas (Baskerville / Optima / Menlo, built by `demo/gen_font_atlas.swift` via `make fonts`), antialiased ink lines and type, dark chart plate with live RK4 swing trajectories, animated grid network, kernel rewind strips, TMR voter and SCADA packet lane, procedural 48 kHz stereo score, piped to `ffmpeg`. |
| `tests/` | Fail-closed proof harnesses and the offline assurance bundle builder. |
| `ASSURANCE_CASE.md`, `requirements.tsv`, `nerc_cip_iec61508.json`, `docs/TRACEABILITY.md` | SIL-4 safety case, requirement table, NERC CIP / IEC 61508 control map and traceability matrix. |

## Measured receipts

Recorded from this machine.

### Operational physics (`tools/hifi_grid.rs`)

```text
ac_buses 9, ac_branches 9, ac_newton_iterations 4,
ac_mismatch_max 1.776e-14, ac_converged 1,
ac_voltage_max_error 0.000369, ac_angle_max_error_deg 0.004751, ac_reference_match 1,
ac_loss_mw 4.6410, ac_generation_mw 319.6410, ac_load_mw 315.0000, ac_power_balance 1,
ac_slack_pg_mw 71.6410
dc_buses 9, dc_branches 9, dc_max_injection_residual 4.441e-16, dc_solved 1,
dc_flow_1_4_mw 67.0000
swing_machines 3, swing_fault_bus 7, swing_cleared_branch 6-7, swing_rk4_dt_s 0.0025,
swing_equilibrium_residual 9.548e-15, swing_equilibrium_match 1,
swing_cct_s 0.3025, swing_stable_margin 1, swing_unstable_margin 1,
swing_freq_nadir_hz 59.5453, swing_freq_max_hz 62.4876, swing_max_rotor_sep_deg 122.42
result ok
```

### Reversible kernels and Verilog

| Kernel | Function | Fields | Revcheck max\|delta\| | Rev_emit garbage |
| --- | --- | ---: | ---: | ---: |
| `grid_flow` | `flow_step` | 9 | 0.000000 | 0 |
| `swing_eq` | `swing_step` | 6 | 0.000000 | 0 |
| `relay_plc` | `relay_scan` | 10 | 0.000000 | 0 |

All kernels: `revcheck` `inv o f = id`, `rev_emit` `garbage_bits_max 0` and `landauer_floor_joules 0.0`, structural Verilog with exactly one `assign` per gate and zero behavioral constructs, gate-level simulation bit-exact with the Coyote VM, energy certificate `verdict pass`.

```text
grid_flow: grid_buses 9, grid_lines 12, dc_energy_initial 485, dc_energy_final 485,
           dc_energy_delta 0, dc_lossless true, dc_peak_flow 19, grid_ticks 24,
           rewind_max_delta 0, recovered 1, uncall_rewind 1, result ok
swing_eq:  swing_generators 3, swing_tie_lines 3, swing_energy_initial 363,
           swing_energy_final 363, swing_energy_delta 0, swing_energy_conserved true,
           swing_coi_drift 0, swing_angle_spread_initial 20, swing_angle_spread_final 20,
           swing_ticks 48, rewind_max_delta 0, recovered 1, uncall_rewind 1, result ok
relay_plc: relay_tmr_replicas 3, relay_channels 3, relay_scans 8,
           relay_overcurrent_threshold 100, relay_votes_clean 3, relay_trip_clean 1,
           relay_votes_single_channel_loss 2, relay_trip_single_channel_loss 1,
           relay_single_channel_loss_masked true, relay_disagreement_detected true,
           relay_energy_initial 437671, relay_energy_final 437671, relay_energy_delta 0,
           rewind_max_delta 0, recovered 1, uncall_rewind 1, result ok
```

### TMR industrial PLC Verilog

`grid-verilog emit <netlist> <out.v> <fn> --tmr` emits three gate-level replicas with one majority voter and one scrub flag per output bit. `tmr-sim` injects 64 single-lane upsets per kernel across deterministic gate targets:

```text
grid_flow flow_step: base_gates 56316, gates 168948, voters 576, scrub_flags 576,
                    trials 64, masked 64, scrub_detected 20, sdc 0
swing_eq  swing_step: base_gates 28254, gates 84762, voters 384, scrub_flags 384,
                    trials 64, masked 64, scrub_detected 18, sdc 0
relay_plc relay_scan: base_gates 37800, gates 113400, voters 640, scrub_flags 640,
                    trials 64, masked 64, scrub_detected 23, sdc 0
```

Three kernels x 64 trials = 192 single-lane upsets injected, 192 masked, 0 silent data corruptions. Structural checks: zero `always`/`initial`, cone wire count equals `base_gates` per replica, scrub flag present.

### SCADA framing (`tools/scada_frame.rs`)

```text
scada_dnp3_frames 8, scada_goose_frames 4, scada_dnp3_header_bytes 10,
scada_dnp3_block_bytes 16, scada_goose_header_bytes 14, scada_goose_frame_bytes 50,
scada_appid 0x3001, dnp3_crc16_selftest 1, crc32_ieee_selftest 1, payload_roundtrip 12,
dnp3_crc_rejected 1, dnp3_block_crc_rejected 1, dnp3_header_rejected 1,
short_rejected 1, length_rejected 1, bounds_rejected 1, goose_crc_rejected 1,
goose_appid_rejected 1, replay_accepted 4, replay_rejected 1, zero_alloc_core 1,
result ok
```

`tools/scada_core_nostd.rs` compiles to `build/scada_core_nostd.o` with 0 undefined `malloc`/`calloc`/`realloc`/`free` symbols, and `tools/scada_core.rs` contains no heap types.

### Showcase films

- `demo/grid_showcase.mp4` - 20 s, 1920x1080, 30 fps, H.264 + AAC.
- `demo/grid_showcase_4k60.mp4` - 20 s, 3840x2160, 60 fps, H.264 + AAC.

Art direction: a daylight engineering dossier on warm ivory paper with drafting grid, Baskerville serif display type, Optima labels and Menlo data type in ink, high-voltage red and copper accents, and one dark chart plate. This is deliberately different from the dark HUD look of the sibling `*-rev` films. Five 4-second plates:

- `00 COVER` - serif `Grid-Rev` title, animated 9-bus network thread, red rule, SIL-4 / IEC 61508 / NERC CIP seal.
- `01 POWER FLOW` - 9-bus single-line diagram with animated branch pulses and bus roles, large `4.6410 MW` loss figure, AC/DC receipt ledger, kernel card.
- `02 TRANSIENT STABILITY` - dark chart plate with real RK4 rotor angles for the stable `0.85 x CCT` case (800 steps), dashed unstable `1.15 x CCT` ghost, fault window, 180-degree limit, `0.3025 s` critical clearing time and receipt column.
- `03 REVERSIBLE KERNELS` - three ledger rows for `grid_flow`, `swing_eq`, `relay_plc` with bar strips that sweep forward and `uncall` back to the exact starting pattern, plus receipts.
- `04 ASSURANCE` - TMR replica cards with an SEU pulse and majority voter freeing the trip output while setting the scrub flag, SIL-4 seal, SCADA packet lane, no-heap and SHA-256 bundle receipts, closing line `Every byte accounted for.`

## Limits

- The `.cy` kernels are exact-integer reversible surrogates: they use lossless orthogonal rotations and do not include floating-point or dissipative terms. Physical accuracy is carried by `tools/hifi_grid.rs`.
- The AC/DC/swing solver uses one 9-bus test system and fixed parameters; it does not ingest utility case files or enforce reactive-power limits.
- DNP3 and IEC 61850 framing implement fixed-size subsets (link-layer style frame and GOOSE-like APDU) for the selftest fixtures, not full protocol stacks.
- The NERC CIP / IEC 61508 documents map this software's evidence to control and clause families. They are not a third-party certification.
- TMR SEU simulation covers single-lane upsets at deterministic gate targets, not radiation-qualified hardware testing.

## License

Source-available proprietary. See `LICENSE`.
