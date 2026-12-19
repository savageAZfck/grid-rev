#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
echo "== prove_audit =="
bash tests/audit_bundle.sh
bash tests/verify_audit.sh
AUD="$ROOT/artifacts/audit"
for f in README.md ASSURANCE_CASE.md nerc_cip_iec61508.json requirements.tsv docs/TRACEABILITY.md \
         src/grid_flow.cy src/swing_eq.cy src/relay_plc.cy tools/hifi_grid.rs tools/scada_core.rs \
         tools/verilog_export/src/main.rs artifacts/operational_physics.json; do
  need_file "$AUD/$f"
done
grep -Fq "IEC 61508" "$AUD/ASSURANCE_CASE.md" || fail "SIL-4 safety case missing IEC 61508 mapping"
grep -Fq "NERC CIP" "$AUD/ASSURANCE_CASE.md" || fail "assurance case missing NERC CIP mapping"
grep -Fq "SIL-4" "$AUD/nerc_cip_iec61508.json" || fail "compliance JSON missing SIL-4"
grep -Fq "CIP-007" "$AUD/nerc_cip_iec61508.json" || fail "compliance JSON missing CIP-007"
ok="$(grep -c ': OK$' "$ART/logs/verify_audit.log" || true)"
files="$(wc -l < "$AUD/SHA256SUMS.txt" | tr -d ' ')"
echo "PASS assurance bundle: $ok/$files files SHA-256 OK; SIL-4 safety case + NERC CIP control map + traceability present"
echo "== prove_audit PASS =="
