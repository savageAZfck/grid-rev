#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
echo "== audit_bundle =="
AUD="$ROOT/artifacts/audit"
rm -rf "$AUD"
mkdir -p "$AUD/docs" "$AUD/src" "$AUD/tests" "$AUD/tools" "$AUD/examples" \
         "$AUD/artifacts/logs" "$AUD/artifacts/certs" "$AUD/artifacts/verilog"
cp README.md Makefile LICENSE requirements.tsv nerc_cip_iec61508.json ASSURANCE_CASE.md "$AUD/"
cp docs/*.md "$AUD/docs/" 2>/dev/null || true
cp src/*.cy "$AUD/src/"
cp tests/*.sh "$AUD/tests/"
cp tools/gen_grid.rs tools/hifi_grid.rs tools/scada_core.rs tools/scada_core_nostd.rs \
   tools/scada_frame.rs tools/static_alloc.rs "$AUD/tools/"
mkdir -p "$AUD/tools/verilog_export/src"
cp tools/verilog_export/Cargo.toml tools/verilog_export/Cargo.lock "$AUD/tools/verilog_export/"
cp tools/verilog_export/src/main.rs "$AUD/tools/verilog_export/src/"
cp examples/* "$AUD/examples/" 2>/dev/null || true
cp artifacts/logs/*.log "$AUD/artifacts/logs/" 2>/dev/null || true
cp artifacts/certs/*.json "$AUD/artifacts/certs/" 2>/dev/null || true
cp artifacts/operational_physics.json "$AUD/artifacts/" 2>/dev/null || true
cp artifacts/verilog/*.net.json "$AUD/artifacts/verilog/" 2>/dev/null || true
cp demo/render_hq.rs demo/gfx.rs demo/audio.rs demo/gen_font_atlas.swift "$AUD/" 2>/dev/null || true
cat > "$AUD/README.txt" <<'EOF'
grid-rev offline assurance bundle (NERC CIP + IEC 61508 SIL-4 mapping)
Offline verification: cd artifacts/audit && shasum -a 256 -c SHA256SUMS.txt
Contents: README.md, Makefile, LICENSE, ASSURANCE_CASE.md, nerc_cip_iec61508.json,
requirements.tsv, docs/TRACEABILITY.md, src/*.cy, tests/*.sh, tools (generator,
operational physics solver, SCADA core + no_std wrapper + framing harness, static
arena, Verilog exporter with TMR + tmr-sim), examples, proof logs, energy
certificates, operational physics JSON, reversible netlists and renderer source
(render_hq.rs, gfx.rs, audio.rs, gen_font_atlas.swift; font atlas in demo/fonts).
Pure Rust and coyote-apple .cy kernels; no Python, no CoreML, no external
scientific libraries. ffmpeg is used only for final MP4 encoding. The film
font atlas in demo/fonts is generated once by demo/gen_font_atlas.swift
(CoreText, build-time only) and is not stored in this bundle.
EOF
(
  cd "$AUD"
  find . -type f ! -name SHA256SUMS.txt -print0 | sort -z | xargs -0 shasum -a 256 > SHA256SUMS.txt
)
files="$(wc -l < "$AUD/SHA256SUMS.txt" | tr -d ' ')"
echo "audit_bundle_dir artifacts/audit files=$files"
echo "audit_sha256sums artifacts/audit/SHA256SUMS.txt"
echo "result ok"
echo "== audit_bundle PASS =="
