SHELL := /bin/bash
ROOT := $(CURDIR)
COYOTE ?= $(HOME)/coyote-apple/target/release/coyote-apple
FFMPEG ?= $(shell command -v ffmpeg 2>/dev/null)
ifeq ($(strip $(FFMPEG)),)
FFMPEG := $(firstword $(wildcard $(HOME)/Library/*/*/lib/*/site-packages/imageio_ffmpeg/binaries/ffmpeg-*))
endif

.PHONY: all build gen fonts demo demo_hq prove prove_grid prove_operational prove_scada \
        prove_verilog prove_tmr prove_audit prove_demo prove_demo_hq prove_hq clean

all: prove

build:
	mkdir -p build artifacts/logs artifacts/verilog artifacts/certs artifacts/scada
	rustc -O --edition 2021 tools/gen_grid.rs -o build/gen_grid
	rustc -O --edition 2021 tools/hifi_grid.rs -o build/hifi_grid
	rustc -O --edition 2021 tools/scada_frame.rs -o build/scada_frame
	rustc --crate-type lib --emit=obj -C panic=abort -O tools/scada_core_nostd.rs -o build/scada_core_nostd.o
	rustc -O --edition 2021 demo/render_hq.rs -o build/render_hq
	cd tools/verilog_export && cargo build --release --offline
	chmod +x tests/*.sh

gen: build
	./build/gen_grid "$(ROOT)" > /dev/null

fonts:
	swift demo/gen_font_atlas.swift demo/fonts

demo: build
	mkdir -p demo
	FFMPEG="$(FFMPEG)" ./build/render_hq demo/grid_showcase.mp4 1920 1080 30 20
	FFMPEG="$(FFMPEG)" bash tests/prove_demo.sh

demo_hq: build
	mkdir -p demo
	FFMPEG="$(FFMPEG)" ./build/render_hq demo/grid_showcase_4k60.mp4 3840 2160 60 20
	FFMPEG="$(FFMPEG)" bash tests/prove_demo_hq.sh

prove_grid: build
	COYOTE="$(COYOTE)" bash tests/prove_grid.sh

prove_operational: build
	COYOTE="$(COYOTE)" bash tests/prove_operational.sh

prove_scada: build
	bash tests/prove_scada.sh

prove_verilog: build
	COYOTE="$(COYOTE)" bash tests/prove_verilog.sh

prove_tmr: build
	COYOTE="$(COYOTE)" bash tests/prove_tmr.sh

prove_demo: build
	COYOTE="$(COYOTE)" bash tests/prove_demo.sh

prove_demo_hq: build
	COYOTE="$(COYOTE)" bash tests/prove_demo_hq.sh

prove_audit: build
	bash tests/prove_audit.sh

prove: build gen prove_grid prove_operational prove_scada prove_verilog prove_tmr demo prove_audit
	@echo "ALL GRID-REV PROOFS PASS"

prove_hq: demo_hq
	@echo "GRID-REV 4K60 FILM VERIFIED"

clean:
	rm -rf build artifacts
