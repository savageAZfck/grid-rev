#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
echo "== prove_tmr =="
V="$VT"
tmr_emit() {
  local src="$1" fn="$2" tag="$3" vec="$4"
  local net="$ART/verilog/${tag}.net.json"
  [ -s "$net" ] || "$COYOTE" rev_emit "$src" --json > "$net" 2> "$ART/logs/${tag}_rev_emit.err" || fail "rev_emit failed for $src"
  local out="$ART/verilog/${tag}_tmr.v"
  "$V" emit "$net" "$out" "$fn" --tmr > "$ART/logs/${tag}_tmr_emit.log" 2>&1 || fail "TMR emit failed for $tag/$fn"
  local log="$ART/logs/${tag}_tmr_emit.log"
  assert_line "$log" "tmr_replicas 3"
  local base_gates gates voters scrubs
  base_gates="$(awk '/^base_gates /{print $2}' "$log")"
  gates="$(awk '/^gates /{print $2}' "$log")"
  voters="$(awk '/^tmr_majority_voters /{print $2}' "$log")"
  scrubs="$(awk '/^seu_scrub_flags /{print $2}' "$log")"
  [ -n "$base_gates" ] && [ "$base_gates" -gt 0 ] || fail "missing base_gates for $tag"
  [ "$gates" = "$((base_gates * 3))" ] || fail "TMR gate count $gates != 3*$base_gates for $tag"
  [ -n "$voters" ] && [ "$voters" -gt 0 ] || fail "missing majority voters for $tag"
  [ "$scrubs" = "$voters" ] || fail "scrub flag count mismatch for $tag"
  need_file "$out"
  local g0 g1 g2 always
  g0="$(grep -cE '^[[:space:]]*wire r0_g[0-9]+;' "$out" || true)"
  g1="$(grep -cE '^[[:space:]]*wire r1_g[0-9]+;' "$out" || true)"
  g2="$(grep -cE '^[[:space:]]*wire r2_g[0-9]+;' "$out" || true)"
  [ "$g0" = "$base_gates" ] && [ "$g1" = "$base_gates" ] && [ "$g2" = "$base_gates" ] \
    || fail "TMR cone wire mismatch for $tag: $g0/$g1/$g2 vs $base_gates"
  always="$(grep -cE '\balways\b|\binitial\b' "$out" || true)"
  [ "$always" = "0" ] || fail "behavioral construct found in TMR Verilog $tag"
  grep -Fq "assign tmr_scrub_flag =" "$out" || fail "missing tmr_scrub_flag for $tag"
  echo "PASS TMR emit $tag/$fn replicas=3 cones=$base_gates*3 voters=$voters scrub_flags=$scrubs structural=1 behavioral=0"

  local slog="$ART/logs/${tag}_tmr_sim.log"
  "$V" tmr-sim "$net" "$fn" "$vec" 64 > "$slog" 2>&1 || { cat "$slog" >&2; fail "tmr-sim failed for $tag/$fn"; }
  assert_line "$slog" "tmr_sim_trials 64"
  assert_line "$slog" "tmr_sim_replicas 3"
  assert_line "$slog" "tmr_seu_injected 64"
  assert_line "$slog" "tmr_seu_masked 64"
  assert_line "$slog" "tmr_sdc 0"
  assert_line "$slog" "result ok"
  local scrub_hits
  scrub_hits="$(awk '/^tmr_scrub_detected /{print $2}' "$slog")"
  [ -n "$scrub_hits" ] && [ "$scrub_hits" -gt 0 ] || fail "tmr-sim detected no scrub flag for $tag"
  echo "PASS TMR SEU sim $tag/$fn trials=64 masked=64 scrub_detected=$scrub_hits sdc=0"
}
tmr_emit src/grid_flow.cy flow_step grid_flow examples/grid_flow_flow_step.vec
tmr_emit src/swing_eq.cy swing_step swing_eq examples/swing_eq_swing_step.vec
tmr_emit src/relay_plc.cy relay_scan relay_plc examples/relay_plc_relay_scan.vec
echo "PASS TMR industrial PLC Verilog: 3 replicas, majority voter, scrub flag, 192 single-lane SEU trials masked, 0 silent data corruptions"
echo "== prove_tmr PASS =="
