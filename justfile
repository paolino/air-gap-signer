default:
    @just --list

# Build all workspace crates
build:
    cargo build --workspace --exclude echo-hex

# Build WASM interpreters
build-wasm:
    cargo build -p echo-hex -p cardano-tx --target wasm32-unknown-unknown --release

# Cross-compile the Raspberry Pi binaries (static aarch64)
build-pi:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "$(uname -s)" != Linux ]; then echo "build-pi: skipped, needs a Linux host"; exit 0; fi
    cargo build -p signer-pi --release --target aarch64-unknown-linux-musl
    for bin in signer-pi signer-pi-demo; do
        f=target/aarch64-unknown-linux-musl/release/$bin
        file "$f"
        file "$f" | grep -q "ARM aarch64.*statically linked"
    done

# Compile the same PIN entry library for the proposed Cortex-M33 controller
build-panel-input:
    cargo build --locked -p panel-input --release --target thumbv8m.main-none-eabihf

# Build the STM32H573 decoder firmware (fmt, clippy, image)
build-stm32-decoder:
    cd firmware/stm32-decoder && cargo fmt --check
    cd firmware/stm32-decoder && cargo clippy --locked --release -- -D warnings
    cd firmware/stm32-decoder && cargo build --locked --release

# Run the decoder firmware on the STM32H573 board (BOARD_HOST, default sesimbra): the decoder against the Pi, the review model's walks and the kit's display against the host (BOARD_TIMEOUT seconds, default 3600)
stm32-decoder-on-board report="stm32-decoder-report.log": build-stm32-decoder build-wasm
    firmware/stm32-decoder/scripts/run-walks-on-board.sh firmware/stm32-decoder/target/thumbv8m.main-none-eabihf/release/stm32-decoder {{report}}
    firmware/stm32-decoder/scripts/compare-with-pi.sh {{report}}
    firmware/stm32-decoder/scripts/compare-walks.sh {{report}}
    firmware/stm32-decoder/scripts/compare-draws.sh {{report}}

# Replay the switch traces on the board (the shared code on the M33, then the demo's loops in real time with every page drawn) and compare with the host's transcript (BOARD_HOST, default sesimbra; BOARD_TIMEOUT seconds, default 3600)
stm32-replay-on-board report="stm32-replay-report.log":
    cd firmware/stm32-decoder && cargo build --locked --release --bin kit-replay
    firmware/stm32-decoder/scripts/run-walks-on-board.sh firmware/stm32-decoder/target/thumbv8m.main-none-eabihf/release/kit-replay {{report}}
    firmware/stm32-decoder/scripts/compare-replay.sh {{report}}

# Flash the kit's demo: the review of the transaction named (from inputs.txt or inputs-review-corpora.txt), paged with the kit's controls; with `pin`, the PIN practice trial first
stm32-kit-demo name="0a0f9d4c3b15" pin="":
    #!/usr/bin/env bash
    set -euo pipefail
    cd firmware/stm32-decoder
    list=inputs.txt
    grep -q "^{{name}} " $list || list=inputs-review-corpora.txt
    {{ if pin == "pin" { "STM32_KIT_PIN=1" } else { "" } }} STM32_DECODER_INPUTS=$list STM32_KIT_DEMO={{name}} cargo build --locked --release --bin kit-demo
    scripts/flash-demo.sh target/thumbv8m.main-none-eabihf/release/kit-demo

# Flash the wiring check and the bounce measurement: the screen asks for each control in turn (ATTACH_SECONDS, default 10, of its report are printed)
stm32-controls-check:
    cd firmware/stm32-decoder && cargo build --locked --release --bin kit-controls-check
    firmware/stm32-decoder/scripts/flash-demo.sh firmware/stm32-decoder/target/thumbv8m.main-none-eabihf/release/kit-controls-check

# Run all tests
test: build-wasm
    cargo test --workspace --exclude echo-hex

# The review model against the review the Pi showed before, on every corpus input (release: levels of 4,029 rows)
test-review-model:
    cargo test --release -p review-model

# The kit draws every screen pixel for pixel as the Pi does, on every corpus input (release: the Pi rasterises each glyph)
test-review-display:
    cargo test --release -p review-display

# Format code
format:
    cargo fmt --all

# Check formatting
format-check:
    cargo fmt --all -- --check

# Lint
lint:
    cargo clippy --workspace --exclude echo-hex -- -D warnings

# Build and verify Lean 4 formalization and oracle driver
lean:
    #!/usr/bin/env bash
    set -euo pipefail
    cd lean
    lake build
    # Check that no sorry or admit appears in Lean source files
    if grep -rnE '\b(sorry|admit)\b' AirGapSigner.lean AirGapSigner/; then
        echo "error: sorry or admit found in Lean sources" >&2
        exit 1
    fi
    # Kernel axiom check: reject sorryAx or non-standard axioms
    axioms=$(lake env lean --stdin <<'EOF'
    import AirGapSigner
    #print axioms AirGapSigner.ok_ne_refused
    EOF
    )
    if grep -q 'sorryAx' <<<"$axioms"; then
        echo "error: sorryAx detected in Lean kernel axioms" >&2
        exit 1
    fi
    # Positive smoke check on the oracle driver
    out=$(lake exe air-gap-signer-oracle <<< '{"surface":"surfaces"}')
    test "$out" = '{"status":"ok","surfaces":[]}'
    # Negative control: malformed JSON and unknown surface must fail non-zero
    if lake exe air-gap-signer-oracle <<< 'not-json' >/dev/null 2>&1; then
        echo "error: oracle accepted invalid JSON" >&2
        exit 1
    fi
    if lake exe air-gap-signer-oracle <<< '{"surface":"nonexistent"}' >/dev/null 2>&1; then
        echo "error: oracle accepted unknown surface" >&2
        exit 1
    fi

# Full CI pipeline
ci: format-check lint build build-wasm build-pi build-panel-input build-stm32-decoder test test-review-model test-review-display lean gerbers schematic

# Build documentation
build-docs:
    mkdocs build

# Serve documentation locally
serve-docs:
    mkdocs serve

# Deploy documentation to GitHub Pages
deploy-docs:
    mkdocs gh-deploy --force

# Generate SE050 breakout board Gerber files
gerbers:
    cd hardware/SE050_breakout && python3 generate_gerbers.py

# Generate SE050 breakout board schematic SVG
schematic:
    cd hardware/SE050_breakout && python3 generate_schematic.py

# Run desktop simulator
sim usb_dir="./test-usb" keystore="./keys.json":
    cargo run -p signer-sim -- --usb-dir {{usb_dir}} --keystore {{keystore}}

# Clean build artifacts
clean:
    cargo clean
