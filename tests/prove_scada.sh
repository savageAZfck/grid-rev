#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
echo "== prove_scada =="
log="$ART/logs/scada_frame.log"
./build/scada_frame > "$log" 2>&1 || { cat "$log" >&2; fail "scada_frame selftest failed"; }
assert_line "$log" "scada_dnp3_frames 8"
assert_line "$log" "scada_goose_frames 4"
assert_line "$log" "scada_dnp3_header_bytes 10"
assert_line "$log" "scada_dnp3_block_bytes 16"
assert_line "$log" "scada_goose_header_bytes 14"
assert_line "$log" "scada_goose_frame_bytes 50"
assert_line "$log" "scada_goose_length_field 42"
assert_line "$log" "scada_appid 0x3001"
assert_line "$log" "dnp3_crc16_selftest 1"
assert_line "$log" "crc32_ieee_selftest 1"
assert_line "$log" "payload_roundtrip 12"
assert_line "$log" "dnp3_crc_rejected 1"
assert_line "$log" "dnp3_block_crc_rejected 1"
assert_line "$log" "dnp3_header_rejected 1"
assert_line "$log" "short_rejected 1"
assert_line "$log" "length_rejected 1"
assert_line "$log" "bounds_rejected 1"
assert_line "$log" "goose_crc_rejected 1"
assert_line "$log" "goose_appid_rejected 1"
assert_line "$log" "replay_accepted 4"
assert_line "$log" "replay_rejected 1"
assert_line "$log" "zero_alloc_core 1"
assert_line "$log" "result ok"

# no_std core object has zero heap symbols
need_file build/scada_core_nostd.o
heap_syms="$(nm -u build/scada_core_nostd.o | grep -Ei 'malloc|calloc|realloc|free' || true)"
if [ -n "$heap_syms" ]; then
  echo "$heap_syms" >&2
  fail "heap allocation symbols found in no_std SCADA core"
fi
# The shared core source must not use heap types.
if grep -nE '\b(Vec|Box|String|HashMap|BTreeMap)\b|vec!|format!' tools/scada_core.rs > "$ART/logs/scada_core_heap_grep.log" 2>&1; then
  cat "$ART/logs/scada_core_heap_grep.log" >&2
  fail "heap type or macro found in tools/scada_core.rs"
fi
# Host harness binary uses the fixed static arena; no undefined heap symbols.
undef_bin="$(nm -u build/scada_frame | grep -E '^[[:space:]]+_(malloc|calloc|realloc|free)$' || true)"
if [ -n "$undef_bin" ]; then
  echo "$undef_bin" >&2
  fail "undefined heap symbols in scada_frame binary"
fi
echo "zero_alloc_symbols 0" >> "$log"
echo "PASS SCADA: DNP3 8 frames + IEC 61850 GOOSE 4 frames, CRC-16/DNP 0xEA82 and CRC-32 0xCBF43926 selftests pass, 12/12 payload roundtrip, CRC/header/short/length/bounds/block-CRC/APPID/replay gates reject, no_std core 0 heap symbols"
echo "== prove_scada PASS =="
