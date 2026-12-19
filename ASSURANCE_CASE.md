# grid-rev Assurance Case

## 1. Scope

`grid-rev` is a local, offline operational power-grid assurance engine. It has six parts:

1. Operational physics solver (`tools/hifi_grid.rs`): 9-bus AC/DC power flow and 3-machine swing-equation transient stability.
2. Exact-reversible `.cy` kernels (`src/grid_flow.cy`, `src/swing_eq.cy`, `src/relay_plc.cy`).
3. TMR industrial PLC Verilog export and SEU simulation (`tools/verilog_export`).
4. Zero-heap `no_std` SCADA telemetry framing core (`tools/scada_core.rs`, `tools/scada_frame.rs`).
5. Offline assurance bundle with SHA-256 manifest (`tests/audit_bundle.sh`, `tests/verify_audit.sh`).
6. Showcase film renderer (`demo/render_hq.rs`).

Out of scope: utility data ingestion, protection system hardware, network transport, certification by an external assessor.

## 2. Safety functions and claims

| ID | Claim | Evidence |
| --- | --- | --- |
| C1 | AC power flow converges to the reference solution for the 9-bus case. | `prove_operational`: Newton 4 iterations, mismatch <= 1e-10, voltage error <= 0.003 pu, angle error <= 0.20 deg, loss 4.6410 MW, balance 1. |
| C2 | DC power flow is lossless and satisfies nodal injections. | `prove_operational`: injection residual <= 1e-9, solved 1. |
| C3 | 3-machine swing model is in equilibrium before the fault and separates at the critical clearing time boundary. | `prove_operational`: equilibrium residual <= 1e-9, stable margin 1 at 0.85 CCT, unstable margin 1 at 1.15 CCT, CCT in (0.05, 0.60) s. |
| C4 | Reversible kernels return bit-exact to initial state after `uncall`. | `prove_grid`: `revcheck` max delta 0.000000, `rewind_max_delta 0`, `recovered 1`, `uncall_rewind 1`. |
| C5 | Kernel energy/COI invariants are exact. | `prove_grid`: energy deltas 0; `dc_lossless true`; `swing_energy_conserved true`; `swing_coi_drift 0`. |
| C6 | Structural Verilog matches the `.cy` semantics. | `prove_verilog`: 1 assign per gate, 0 behavioral constructs, gate-level sim == Coyote VM, energy certificate pass, garbage 0. |
| C7 | TMR masks single-lane upsets and flags disagreement. | `prove_tmr`: 3 replicas, majority voters, scrub flags; 64 trials per kernel masked; SDC 0. |
| C8 | Relay majority voting survives one lost measurement channel. | `prove_grid`: votes 3 -> 2, trip stays 1, `relay_single_channel_loss_masked true`. |
| C9 | SCADA framing rejects corrupted or replayed frames. | `prove_scada`: CRC/header/short/length/bounds/APPID/replay reject gates all 1. |
| C10 | SCADA core needs no heap. | `prove_scada`: 0 undefined heap symbols in `scada_core_nostd.o`, no heap types in `scada_core.rs`. |
| C11 | Assurance bundle verifies offline. | `prove_audit`: every file in `SHA256SUMS.txt` reports OK via `shasum -a 256 -c`. |

## 3. IEC 61508 SIL-4 mapping

| IEC 61508 clause area | Implementation in grid-rev | Verification |
| --- | --- | --- |
| 61508-2 7.4.4 / 7.4.5 architecture and HW fault tolerance | Triple modular redundancy export (`--tmr`), 3 replicas, per-output majority voter and scrub flag. | `tests/prove_tmr.sh`: cone wire counts, voter counts, zero behavioral constructs, `tmr-sim` 64 trials/kernel, SDC 0. |
| 61508-2 7.4.6 diagnostic coverage | Scrub flag reports replica disagreement; SCADA CRC-16/DNP and CRC-32/IEEE, replay guard, length/bounds checks; selftest rejects each fault class. | `tests/prove_scada.sh`, `tests/prove_tmr.sh`. |
| 61508-2 7.4.7 systematic capability | Deterministic pure-Rust generator and single-source kernels; exact-integer reversible operations only; no floating point or branches in rev functions; no heap in the SCADA core. | `tests/prove_grid.sh`, `tests/prove_scada.sh`. |
| 61508-2 7.4.8 data communication | DNP3-style frame with CRC-16/DNP header and per-16-byte-block CRC; GOOSE-like frame with CRC-32/IEEE; sequence replay guard; fixed buffers. | `tests/prove_scada.sh`. |
| 61508-2 7.4.9 / 7.4.10 | no_std core object compiled with panic abort; zero heap symbols checked with nm. | `tests/prove_scada.sh`. |
| 61508-3 7.4.4 software architecture | Two layers: floating-point operational solver plus exact reversible kernels; fixed function per kernel. | `README.md`, `docs/TRACEABILITY.md`. |
| 61508-3 7.4.9 / 7.4.10 modularity and detail design | One kernel per file, generated from one Rust description; vectors and VM wrappers generated beside kernels. | `tools/gen_grid.rs`, `tests/prove_grid.sh`. |
| 61508-3 7.9 verification and validation | Fail-closed shell harnesses assert exact receipt lines and numeric bounds; any missing line fails the gate. | `make prove`. |
| 61508-3 7.10.1 configuration management | Generated sources and evidence collected in a bundle with SHA-256 manifest; deterministic generator. | `tests/audit_bundle.sh`, `tests/verify_audit.sh`, `tests/prove_audit.sh`. |
| 61508-3 7.11 tool confidence | Tools are pure Rust source built locally with `rustc`; `coyote-apple` is the pinned local toolchain; no Python or external solver. | `Makefile`, `tools/`. |
| 61508-7 techniques: FMEA / fault injection | Single-lane SEU injection into TMR gate cones; explicit rejection tests for each SCADA fault class. | `tmr-sim`, `tests/prove_scada.sh`. |
| 61508-7 techniques: restricted language / defensive code | Fixed-size arrays and slices, checked lengths, explicit error enum, no dynamic allocation in core. | `tools/scada_core.rs`. |

## 4. NERC CIP mapping

| NERC CIP requirement area | grid-rev evidence |
| --- | --- |
| CIP-002 / CIP-003 (asset scope and security management) | Offline, local-only tool; scope and documents in the audit bundle; no network services. |
| CIP-004 (personnel and training) | Not applicable to software artifact; bundle README documents procedures. |
| CIP-005 (electronic security perimeter) | No sockets, no network calls, no telemetry export; SCADA frames are fixed local buffers. |
| CIP-006 (physical security) | Not applicable to software artifact. |
| CIP-007 (system security management) | Zero-heap `no_std` framing core; input validation gates (CRC, length, bounds, replay); no Python/CoreML/external crates; fail-closed proofs; SHA-256 manifest. |
| CIP-008 (incident reporting) | Deterministic logs under `artifacts/logs/`; `result ok`/`result fail` lines; bundle includes logs. |
| CIP-009 (recovery plans) | `make clean && make prove` rebuilds all evidence from source; exact rewind proves state rollback in kernels. |
| CIP-010 (configuration change management) | `tools/gen_grid.rs` is the single deterministic source; `gen` regenerates kernels, vectors and wrappers; SHA-256 bundle pins outputs. |
| CIP-011 (information protection) | Proprietary source-available license; standalone offline computation; no data exfiltration path. |
| CIP-013 (supply chain risk management) | Noise-free local toolchain: `rustc`, `cargo --offline` for `serde_json`, local `coyote-apple`; no external scientific packages. |
| CIP-014 (physical security of stations) | TMR PLC kernel and majority voting demonstrate single-channel loss masking for substation relay logic. |

## 5. Evidence gates

All gates run from `make prove`:

- `prove_grid`: source check, revcheck, rev_emit, run receipts for 3 kernels.
- `prove_operational`: AC/DC power flow and swing-equation receipts with numeric bounds and JSON consistency.
- `prove_scada`: DNP3/GOOSE roundtrip, rejection gates, zero-heap symbol and source checks.
- `prove_verilog`: structural Verilog, energy certificate, Verilog/VM parity.
- `prove_tmr`: TMR structure and SEU masking trials.
- `demo`: 1080p30 film render and decode check; `make demo_hq` adds 4K60 decode check.
- `prove_audit`: offline bundle and SHA-256 verification.

## 6. Assumptions and limitations

- Physical claims apply to the single 9-bus test case embedded in `hifi_grid.rs`.
- `.cy` kernels are exact-integer reversible surrogates; they preserve quadratic invariants and support exact rewind, but they are not the floating-point swing integrator.
- TMR masking is verified by gate-level fault simulation at deterministic targets, not by hardware irradiation.
- The IEC 61508 and NERC CIP tables map evidence to clause and control families; an independent assessor must confirm compliance for any regulated deployment.
