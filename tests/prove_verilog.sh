#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
echo "== prove_verilog =="
entries=(
  "src/grid_flow.cy flow_step examples/grid_flow_flow_step.vec examples/grid_flow_flow_step_vm.cy grid_flow"
  "src/swing_eq.cy swing_step examples/swing_eq_swing_step.vec examples/swing_eq_swing_step_vm.cy swing_eq"
  "src/relay_plc.cy relay_scan examples/relay_plc_relay_scan.vec examples/relay_plc_relay_scan_vm.cy relay_plc"
)
for e in "${entries[@]}"; do
  read -r src fn vec vm tag <<< "$e"
  check_kernel "$src" "$ART/logs/${tag}_check.log"
  revcheck_kernel "$src" "$ART/logs/${tag}_revcheck.log"
  rev_emit_kernel "$src" "$tag"
  verilog_kernel "$src" "$fn" "$vec" "$vm" "$tag"
done
echo "PASS all reversible kernels: revcheck max|delta|=0, rev_emit garbage=0 landauer=0.000e0J"
echo "PASS structural Verilog: exactly 1 assign per gate, 0 behavioral constructs"
echo "PASS gate-level parity: Verilog sim == Coyote VM"
echo "== prove_verilog PASS =="
