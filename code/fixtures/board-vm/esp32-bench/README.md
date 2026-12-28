# ESP32 interactive-to-native benchmark (BVM20)

This fixture is the complete, rebuilt-from-scratch experiment behind
[BVM20](../../../specs/BVM20-interactive-to-native-benchmark.md). It asks one
question: what does it cost to develop a board program interactively on the
Board VM, and what do you get when you eject that same program?

There is one VM (`board-vm-runtime`). It is deployed in two places:

* **live** — the VM runs on the board behind the Board VM protocol; the host
  uploads a module over USB-UART and runs it, with no reflash;
* **embedded** — the same VM and the same module bytes are compiled into the
  firmware image and run at boot or on command.

**Native ejection** removes the VM: `board-vm-eject`'s `native_c` proves the
module safe to run without the VM's checks and emits one C function. A fourth
build, **hand-written C** for the same behaviour, is the yardstick for how
good the ejected code is.

Every build reaches the hardware through the same six hook functions
(`bvm_native.h`), implemented once in `sketch/bvm_bench/bench_hooks.cpp`. The
VM's HAL calls them; native code calls them. Each hook records the Xtensa
cycle counter on entry and exit, so all four builds are measured by the same
instrument.

## Layout

| Path | What it is |
| --- | --- |
| `host/` | `bvm-bench`: assembles the workloads (`src/workloads.rs`), ejects them, runs them on the Rust VM with a recording HAL, and drives the board over serial |
| `oracle.py` | Independent Python statement of what each workload must do; uses no Board VM code |
| `handwritten/` | Hand-written C for each workload |
| `host_check.c`, `check_host.py` | Simulated check: VM, ejected C and hand-written C traces must equal the oracle before anything is flashed |
| `firmware/` | Rust static library: the VM behind the hooks, with the protocol endpoint (`live`) or a compiled-in module (`embedded`) |
| `sketch/bvm_bench/` | Arduino sketch: hooks, trace buffer, and the run loop for each mode |
| `build.sh`, `flash.sh` | Build and flash one image |
| `bench.py` | The whole experiment: every mode and workload, then iteration latency |
| `analyze.py` | Checks every trial against the oracle and writes `summary.md`/`summary.json` |
| `results/` | Recorded runs: summary plus compressed raw traces |

## Workloads

| Name | What it does | What it isolates |
| --- | --- | --- |
| `mix` | 256 × (read GPIO4, 32-bit LCG + xorshift, write the top bit to GPIO2); returns the state | Interpretation cost of arithmetic and control flow |
| `toggle` | 1,000 alternating writes to GPIO2 | Per-effect dispatch cost |
| `pulse` | 5 × (HIGH, 100 ms, LOW, 200 ms) | Whether interpretation matters when the program mostly waits |

GPIO2 is the DevKit's blue LED. GPIO4 is configured `INPUT_PULLUP` with
nothing attached, so it reads HIGH and every trace is deterministic.

## Running it

Requirements: Rust 1.100.0, the espup Xtensa toolchain installed as
`+bvm-esp`, arduino-cli with the ESP32 core 3.3.13, and one ESP32 DevKit V1.

```bash
export BVM_ESP32_TOOLS=/path/to/esp32-tools   # export-esp.sh + arduino-data
export BVM_ARDUINO_CLI=/path/to/arduino-cli
cargo +1.100.0 build --locked --offline --release --manifest-path host/Cargo.toml
export BVM_BENCH_HOST=$CARGO_TARGET_DIR/release/bvm-bench

# Simulated stage: no board needed.
$BVM_BENCH_HOST emit /tmp/bvm-emit
python3 check_host.py /tmp/bvm-emit

# Device stage. Back up the board's flash first (esptool read-flash).
python3 bench.py /dev/cu.usbserial-0001 /path/to/run --trials 30 --edits 10
python3 analyze.py /path/to/run
```

## Evidence class

Timing is **device-instrumented**: the ESP32 measures itself with its cycle
counter. The pins are not observed externally, and one unit is not a
population. Edge timing, unit-to-unit spread and energy need more boards and
an external logic analyzer, and are reported separately when added.
