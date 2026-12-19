#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
COYOTE="${COYOTE:-$HOME/coyote-apple/target/release/coyote-apple}"
VT="$ROOT/tools/verilog_export/target/release/grid-verilog"
ART="${ARTIFACTS:-$ROOT/artifacts}"
mkdir -p "$ART/verilog" "$ART/logs" "$ART/certs" "$ART/scada"

fail() { echo "FAIL: $*" >&2; exit 1; }
need_file() { [ -s "$1" ] || fail "missing or empty file: $1"; }
assert_line() {
  local f="$1" line="$2"
  need_file "$f"
  grep -Fxq -- "$line" "$f" || fail "missing exact line '$line' in $f"
}
assert_has() {
  local f="$1" txt="$2"
  need_file "$f"
  grep -Fq -- "$txt" "$f" || fail "missing '$txt' in $f"
}
check_kernel() {
  local src="$1" out="$2"
  "$COYOTE" check "$src" > "$out" 2>&1 || fail "check failed for $src"
  assert_has "$out" "checked"
  echo "PASS check $src"
}
revcheck_kernel() {
  local src="$1" out="$2"
  "$COYOTE" revcheck "$src" > "$out" 2>&1 || fail "revcheck failed for $src"
  assert_line "$out" "✓ pass — inv∘f = id on every rev pair"
  assert_has "$out" "max|Δ| 0.000000"
  echo "PASS revcheck $src $(grep -oE '[0-9]+ pairs' "$out" | head -1) max|Δ| 0.000000"
}
rev_emit_kernel() {
  local src="$1" tag="$2"
  local out="$ART/verilog/${tag}.net.json"
  "$COYOTE" rev_emit "$src" --json > "$out" 2> "$ART/logs/${tag}_rev_emit.err" || fail "rev_emit failed for $src"
  need_file "$out"
  grep -Fq '"garbage_bits_max": 0' "$out" || fail "rev_emit garbage != 0 in $out"
  if grep -Eq '"garbage_bits_max": [1-9]' "$out"; then fail "nonzero garbage_bits_max in $out"; fi
  grep -Fq '"landauer_floor_joules": 0.0' "$out" || fail "landauer != 0 in $out"
  echo "PASS rev_emit $src garbage=0 landauer=0.000e0J"
}
run_kernel() {
  local src="$1" out="$2"
  "$COYOTE" run "$src" --cpu > "$out" 2>&1 || fail "run failed for $src"
  assert_line "$out" "result ok"
}
verilog_kernel() {
  local src="$1" fn="$2" vec="$3" vm="$4" tag="$5"
  local base="$ART/verilog/$tag"
  local net="$ART/verilog/${tag}.net.json"
  if [ ! -s "$net" ]; then
    "$COYOTE" rev_emit "$src" --json > "$net" 2> "$ART/logs/${tag}_rev_emit.err" || fail "rev_emit failed for $src"
  fi
  "$COYOTE" adiabatic "$src" --json > "$base.adi.json" 2> "$ART/logs/${tag}_adi.err" || fail "adiabatic failed for $src"
  "$VT" emit "$net" "$base.v" "$fn" > "$ART/logs/${tag}_emit.log" 2>&1 || fail "emit failed for $src/$fn"
  local gates gassign always
  gates="$(awk '/^gates /{print $2}' "$ART/logs/${tag}_emit.log")"
  [ -n "$gates" ] || fail "no gate count in emit log for $tag"
  gassign="$(grep -cE '^[[:space:]]*assign g[0-9]+ =' "$base.v" || true)"
  [ "$gassign" = "$gates" ] || fail "structural Verilog gate assign mismatch for $tag: assigns=$gassign gates=$gates"
  always="$(grep -cE '\balways\b|\binitial\b' "$base.v" || true)"
  [ "$always" = "0" ] || fail "behavioral construct found in Verilog for $tag"
  "$VT" cert "$net" "$base.adi.json" "$ART/certs/${tag}_energy_cert.json" "$fn" > "$ART/logs/${tag}_cert.log" 2>&1 || fail "cert failed for $tag/$fn"
  assert_line "$ART/logs/${tag}_cert.log" "verdict pass"
  assert_line "$ART/logs/${tag}_cert.log" "garbage_bits_max 0"
  assert_has "$ART/logs/${tag}_cert.log" "landauer_floor_joules 0."
  "$VT" sim "$net" "$fn" "$vec" > "$ART/logs/${tag}_sim.out" 2>&1 || fail "sim failed for $tag/$fn"
  "$COYOTE" run "$vm" --cpu > "$ART/logs/${tag}_vm_full.log" 2>&1 || fail "VM wrapper failed for $tag"
  grep '^out ' "$ART/logs/${tag}_sim.out" > "$ART/logs/${tag}_sim_only.out" || true
  grep '^out ' "$ART/logs/${tag}_vm_full.log" > "$ART/logs/${tag}_vm.out" || true
  [ -s "$ART/logs/${tag}_sim_only.out" ] || fail "empty Verilog sim output for $tag"
  diff -u "$ART/logs/${tag}_vm.out" "$ART/logs/${tag}_sim_only.out" > "$ART/logs/${tag}_sim_parity.diff" || fail "Verilog/VM parity mismatch for $tag"
  echo "PASS verilog $tag fn=$fn gates=$gates assign_per_gate=1 garbage=0 landauer=0.000e0J parity_out=$(wc -l < "$ART/logs/${tag}_sim_only.out" | tr -d ' ')"
}
