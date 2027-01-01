# Interactive-to-native benchmark (BVM20)

This fixture is the complete experiment behind
[BVM20](../../../specs/BVM20-interactive-to-native-benchmark.md), rebuilt
from scratch. It asks one question on three boards: what does it cost to
develop a board program interactively on the Board VM, and what do you get
when you eject that same program?

(The directory keeps its original name, `esp32-bench`, from when the ESP32
was the only board; it now covers three.)

There is one VM (`board-vm-runtime`). The experiment deploys it in two
places:

* **live**: the VM runs on the board behind the Board VM protocol. The host
  uploads a module over the serial link and runs it, with no reflash.
* **embedded**: the same VM and the same module bytes are compiled into the
  firmware image and run on command.

**Native ejection** removes the VM: `board-vm-eject`'s `native_c` proves the
module safe to run without the VM's checks and emits one C function. A fourth
build, **hand-written C** for the same behaviour, is the yardstick for how
good the ejected code is. It is not a mode anyone would deploy.

## Boards

| Board | CPU | RAM | Cycle counter | Serial | Reflash without hands |
| --- | --- | --- | --- | --- | --- |
| ESP32 DevKit V1 (reference) | Xtensa LX6, 240 MHz | 320 KB usable | CCOUNT | CP2102 USB-UART, 921,600 baud | esptool's reset sequence over DTR/RTS |
| Arduino Uno R4 WiFi | Renesas RA4M1, Cortex-M4F, 48 MHz | 32 KB | DWT CYCCNT | the board's ESP32-S3 USB bridge, 115,200 baud | bootloader entry over SWD through the same bridge (see below) |
| Raspberry Pi Pico | RP2040, Cortex-M0+, 125 MHz | 264 KB | SysTick, extended to 32 bits by its wrap interrupt | USB CDC from the bench itself | `#B` command or a 1200-baud touch into the USB bootloader, then picotool |

Every board runs **byte-identical modules and the same ejected C**. The pins
have the same numbers everywhere: pin 2 is the output and pin 4 is an input
with its pull-up enabled and nothing attached, so it always reads HIGH and
every trace is deterministic. On the ESP32 and the Pico these are GPIO2 and
GPIO4 (GPIO2 is the DevKit's blue LED); on the Uno R4 they are D2 and D4.

## How the code is split

```
  host (bvm-bench, Python scripts)          one serial link
 ------------------------------------------ - - - - - - - - - - - - - -
  core/bench_core.c   hooks, trace, wire format, run loop   (all boards)
  firmware/           the VM: live endpoint or embedded     (all boards)
  ejected / handwritten C                                   (all boards)
 ------------------------------------------ core/bench_port.h
  boards/esp32/   boards/uno_r4/   boards/pico/     (one small port each)
```

Every build reaches the hardware through the same hook functions
(`bvm_hook_gpio_open`, `_write`, `_read`, `_close`, `bvm_hook_sleep_ms`,
`bvm_hook_now_ms`) in `core/bench_core.c`. The VM's HAL calls them; native
and hand-written code call them. Each hook reads the cycle counter on entry
and exit, so all four builds are measured by the same instrument, and the
trace format is shared.

The hooks only accept pins 2 and 4, so a port's pin functions are never
called with any other pin. A port refuses a pin mode it cannot provide (the
RA4M1 has no pull-downs) instead of substituting a different one, and the
hook records the refusal.

A board port (`core/bench_port.h`) is a cycle counter, three pin functions,
a delay and a millisecond clock, non-blocking serial, reset, bootloader entry,
a panic stop (`port_panic`, called if the Board VM library itself panics) and
a line of board facts. Adding a board means writing those and nothing else.

## Layout

| Path | What it is |
| --- | --- |
| `host/` | `bvm-bench`: assembles the workloads (`src/workloads.rs`), ejects them, runs them on the Rust VM with a recording HAL, drives a board over serial, and resolves `usb:<vid>:<pid>` to a port |
| `oracle.py` | Independent Python statement of what each workload must do; uses no Board VM code |
| `handwritten/` | Hand-written C for each workload |
| `host_check.c`, `check_host.py` | Simulated check: the VM's, the ejected C's and the hand-written C's traces must equal the oracle before anything is flashed |
| `core/` | The shared bench core and the port contract |
| `firmware/` | Rust static library: the VM behind the hooks, with the protocol endpoint (`live`) or a compiled-in module (`embedded`); the device is built at compile time, never on a stack |
| `boards/<board>/` | The three ports: Arduino sketches for the ESP32 and Uno R4, a Rust `no_std` binary for the Pico |
| `build.sh`, `flash.sh` | Build and flash one image for one board |
| `bench.py` | The whole experiment on one board: every mode and workload, then iteration latency |
| `record_env.sh` | Toolchain versions, board identity and image hashes for a run |
| `analyze.py` | Checks every trial against the oracle and writes `summary.md` and `summary.json` |
| `compare.py` | Puts several boards' runs side by side, from their summaries only |
| `publish_copy.py` | A copy of a run fit to publish: board MAC addresses and unique IDs, USB serial numbers, the host's home directory and name removed, and checked to analyse exactly as the original |

## Workloads

| Name | What it does | What it isolates |
| --- | --- | --- |
| `mix` | 256 × (read pin 4, 32-bit LCG + xorshift, write the state's top bit to pin 2); returns the state | Interpretation cost of arithmetic and control flow |
| `toggle` | 500 alternating writes to pin 2 | Per-effect dispatch cost |
| `pulse` | 5 × (HIGH, 100 ms, LOW, 200 ms) | Whether interpretation matters when the program mostly waits |

The ESP32 pilot run used 1,000 toggles; the trace of 1,000 did not fit
beside the live VM in the Uno R4's 32 KB, so every board now uses 500.

## What a trial times

A trial's cycle count runs from just before the workload starts to just
after it returns, in every mode. In **live** mode the workload arrives as a
`RUN` frame, so the count brackets the device's whole service of that frame:
receiving its bytes, COBS decoding and the CRC check, decoding the request,
validating the stored module, the run itself, the release that BVM22
requires when a run ends without keep (inside the count here: the run ends,
and the protocol answers only once it has released), and encoding and
sending the `RUN_REPORT` frame. A trial is recorded only for a poll that
served a run (one that made at least one hook call). The host's round trip,
the USB or UART transfer before the first byte arrives and after the last
leaves, is outside it, and is reported separately. In **embedded** mode that is the VM's run of
the compiled-in module through its own entry (its flags and constant pool),
with validation done once at boot. The **release** that BVM22 requires after
a run is outside it: the run ends its halt keeping what the program left, and
the bench core releases it (`bench_embedded_release`) after the clock has
stopped, so the embedded number counts interpretation only, as the native
and hand-written numbers do. A run that faults or exhausts its budget still
releases inside the run (BVM22's table gives keep no say there); no
workload does either. If that release fails the image stops every pin and
runs nothing more.

Every mode's workload closes the pins it opened, and since BVM22 the close
hook (`bvm_hook_gpio_close`, shared by all three boards) returns the pin to
an undriven input. That costs each mode the same cycles per close. An equal
cost added to both sides of a ratio pulls it toward 1, (a + c) / (b + c)
lies between a / b and 1, so the gross ratios between modes shrink a little,
the most where a mode's own time is smallest. Runs recorded before this
change did not include it.

So `analyze.py` reports every region twice: gross, and **net of in-hook
time**. Each hook records `t_in` on entry and `t_out` once its effect has
completed, and the close's mode change falls between the two. The net
figure subtracts `t_out - t_in` for every hook inside the region, which
removes the close's cost and every other effect's own work (a pin write, a
sleep) alike, and leaves what differs between modes: getting from one effect
to the next. What a hook does after `t_out` (storing its trace record and
returning) stays in both figures. The ratio table is given for both.

## Cycles per iteration

Every summary and comparison also reports **CPU cycles per loop iteration**:
the effect region divided by the workload's iteration count (`toggle` 500
writes, `mix` 256 rounds, `pulse` 5 pulses; the counts come from
`oracle.py`, which tests tie to the bytecode). `compare_interp.py` gives it
gross and net of in-hook time, and compares engines on net: the hooks run each
port's own code, which pulls a gross ratio toward 1. The effect gap is a median
over gaps, and `mix` has two kinds of gap (read to write, and write to the
next read) that form separate groups, so its median is one group or the
other and not the cost of anything. Quote cycles per iteration for `mix`.

## Flash clock and build flags

Code that runs from external flash is only comparable at the same flash
clock. Each port reads the clock and read mode back from the hardware (ESP32:
SPI0's clock and control registers; RP2040: the XIP SSI's divider and frame
format; Uno R4: internal flash, so `n/a`, which equals only `n/a`) and puts `flash_hz=` and
`flash_mode=` on the boot line. Each image's `footprint.txt` records what it
was built to use, with its engine, optimisation flags (read from what was
compiled) and ESP-IDF release, and a board that reads back something else
fails, and so does a cell whose image left no footprint. Pico footprints also
hold the SHA-256 of the image's first 256 bytes (the second boot stage), which
must be present and the same across images. `analyze.py`, `compare.py` and
`compare_interp.py` refuse images that

* differ in `flash_hz` or `flash_mode`, unless given `--variable flash_hz`
  (or `flash_mode`), in which case every table names each image's value;
* say nothing (there is no flag for this: rebuild and rerun);
* say `unknown`, unless given `--allow-unknown-flash-hz`, which also labels
  every table.

The comparators are built at Board VM's settings: 80 MHz QIO on the ESP32;
on the Pico the quad W25Q080 boot stage at `clk_sys`/2 (62.5 MHz), which is
pico-sdk's and MicroPython's stock choice for the board.

**Board VM's Pico image before 2026-12-29 was out of specification**, and that
includes the image built from the frozen tag `board-vm-v1.0`: it booted with
the generic `03h` stage, which `rp2040-boot2` builds at `clk_sys`/2, so it
read flash on one data line at 62.5 MHz where the chip allows 50 MHz for
`03h`. Its benchmark figures on the Pico were taken that way. The tag is not
changed; this is the record.

Runs recorded before this check carry no flash fields and are refused; the
MicroPython and Espruino ones ran their flash at 40 MHz DIO.

## Fault tests

`bvm-bench faults <board> <port> <log>`, on a flashed **live** image, sends
programs that try to recurse, grow the stack for ever, overflow the program
store and open one pin again and again. Each must get its typed error (or the
instruction budget), and after each the board must answer HELLO and run
`toggle`. They are in the host tool (`host/src/faults.rs`), not the port
tests, because they have to reach real boards over the wire; `cargo test`
runs them against the fake board, which serves the real device and runtime.
The bytecode has no instruction that calls bytecode, so recursion cannot be
written at all.

The stack cases are refused at upload, by the validator, so they do not reach
the runtime's own `StackOverflow`; host tests do
(`board-vm-runtime/tests/validation.rs`, `cursor_exits.rs`, and
`faulting_hal.rs`, which also fills the handle table: the bench image opens
only two pins, so no program on a board can).

## Against on-board interpreters (BVM21)

`interp/` runs the same workloads under MicroPython
([`interp/micropython/`](interp/micropython/README.md), all three boards) and
Espruino ([`interp/espruino/`](interp/espruino/README.md), ESP32 only), with
the same bench core recording every effect. `interp/sweep_common.py` holds
what the two sweeps share, and `compare_interp.py` puts them beside a
board's BVM20 run:

```sh
python3 compare_interp.py <bvm20-run-dir> <bvm21-run-dir>... [--out table.md]
```

A mode's rows are printed only if, for all three workloads, the SHA-256 of
what the board did (statuses, results and effects, no timestamps) equals that
of the BVM20 run's live cell and of the oracle
([BVM21a](../../../specs/BVM21a-four-more-engines.md)). The output names the
BVM20 run it used by its commit and the SHA-256 of its `meta.json` and raw
files. Both runs need boot lines that name the core, a complete record from a
clean tree, and every sweep needs its flashed controls (`interp/controls.py`)
refused. The BVM20 run given must be its `publish_copy.py` copy, whose hashes
can be printed, and every cell needs 30 trials. An Espruino run also records
what each upload took (attempts, and how many a board restart ended), which
the comparison prints. To look at anything else,
pass `--not-for-publication`: every row then says so.

## Building with the network denied

Every build script re-runs itself under `nonet.sh`, which puts it in a macOS
`sandbox-exec` profile with `(deny network*)`, and exits (status 97) if the
sandbox cannot be set up or does not refuse a connection. So a build never
downloads: every toolchain, source and component must already be on disk.
It applies its own profile even inside another sandbox, which macOS allows
only when the two are identical: a build started from a tool that sandboxes
differently is refused, so run it outside. `test_nonet.py` shows the same
commands connecting outside it. Limits:
`sandbox-exec` is deprecated by Apple, a process can still ask a system
service over Mach IPC to fetch for it, and on Linux it refuses to run.

## Wire format

Everything the board sends is a chunk ending in one 0x00 byte: either a
Board VM protocol frame (live mode: COBS-encoded, with the protocol's own
CRC-16) or a text chunk starting with `#BVM`. Every text chunk ends with a
line `#SUM <h>`, where `h` is the 32-bit FNV-1a hash of the chunk's bytes
before that line. `analyze.py` excludes a trial whose chunk fails its sum as
"corrupt in transit" rather than reading a damaged trace. Every start sends
`#BVMRESET`, so the host can tell a reset from a slow answer.

Host commands are text lines, each preceded by a 0x00 byte that ends
whatever partial frame or line a lost byte left behind:

| Command | Effect |
| --- | --- |
| `#I` | reply with a `#BVMBOOT` chunk: board, build, mode and board facts |
| `#T <n>` | run the compiled-in workload n times (not in live mode): one `#BVMTRACE` chunk per run, then `#BVMDONE`; a count that is not plain digits, or is over 10,000, gets `#BVMERR` instead |
| `#R` | software reset |
| `#B` | reset into the bootloader, where the board has one it can reach |

In live mode, commands share the link with protocol frames; how the two are
told apart is explained at the top of `core/bench_core.c`.

The host is what writes a run's logs, and it refuses anything that would
make them misleading. It uses a boot chunk only if its sum verifies (the
boot chunk carries the CPU clock that every timing is converted with), it
ends a collection if a board line starts with `#HOST` (the prefix of its
own lines in the log), and it gives each collection a deadline and a size
limit, so a board that never stops sending fails the run instead of
hanging it. Waiting for the boot chunk after a reset, waiting for any text
chunk and waiting for a frame's response each have one deadline for the
whole wait, checked before every chunk, so a board that streams chunks of
the wrong kind (a line stuck low sends nothing but empty ones) cannot hold
the host either.

## Running it

Requirements:

* Rust 1.100.0 for the host tool and the Pico, with the `thumbv6m-none-eabi`
  target and picotool on `PATH`;
* for the ESP32: the espup Xtensa toolchain installed as `+bvm-esp`, and
  arduino-cli with the ESP32 core 3.3.13;
* for the Uno R4: arduino-cli with the Arduino Renesas core 1.5.3, which
  brings its Arm GCC, OpenOCD and bossac;
* Python 3 with no packages (the recorded runs used 3.13).

`BVM_ESP32_TOOLS` holds `export-esp.sh` and `arduino-data`;
`BVM_UNO_R4_ARDUINO` is an Arduino data directory with `renesas_uno`
installed. `check.sh` runs every hardware-free check (formatting, lints, tests
of the host tool and the qualification lab, the C core against the oracle,
every firmware mode and board). The build tool has no lane for
`code/fixtures`, so that script is how they are checked: run it before a run
and before a push.

The simulated stage needs no board. It works in a new private directory: what
is built from, or flashed out of, a predictable `/tmp` path could have been put
there by another local user. Its last command tests the bench core's text
protocol on a fake port; with a second argument, the core's output must also
equal that core's byte for byte (for example the core at the commit a
published run used).

The device stage takes one board at a time. Commit first: a run records the
commit and the number of uncommitted files when it starts.

```bash
export BVM_ESP32_TOOLS=/path/to/esp32-tools
export BVM_UNO_R4_ARDUINO=/path/to/arduino-data
export BVM_ARDUINO_CLI=/path/to/arduino-cli
cargo +1.100.0 build --locked --offline --release --manifest-path host/Cargo.toml
export BVM_BENCH_HOST=$CARGO_TARGET_DIR/release/bvm-bench

./check.sh
work=$(mktemp -d) && [ -d "$work" ] &&
    $BVM_BENCH_HOST emit "$work/emit" &&
    python3 check_host.py "$work/emit" &&
    python3 test_core.py "$work/emit"

python3 bench.py esp32  /dev/cu.usbserial-0001 runs/esp32  --trials 30 --edits 10
python3 bench.py uno_r4 usb:2341:1002          runs/uno_r4
python3 bench.py pico   usb:2e8a:000a          runs/pico
for run in runs/*; do ./record_env.sh "$run"; python3 analyze.py "$run"; done
python3 compare.py runs/esp32 runs/pico runs/uno_r4 --out runs/compare.md
```

`bench.py` refuses a run directory that already exists, and writes
`meta.json` when it starts and again when it stops: the commit, the
uncommitted files at the start, every retry, and a status of `complete` or
`failed` with the reason.

`analyze.py <run>` writes `summary.md` and `summary.json` into the run. Its
first section is the run's status: "Complete" only when every mode and
workload has every trial, intact and matching the oracle, the run finished,
the source tree was clean, no stack reached its limit and every iteration
edit was correct. Otherwise it lists each problem and exits with status 1.
The data is still reported either way.

To re-analyse a finished run with a later analyzer, give an output path
outside it (`analyze.py <run> /elsewhere/summary.md`): a run's own summary
is evidence and must not be replaced.

`build.sh` deletes and rewrites `emit/` and `src/` in its output directory,
so it only writes to an empty directory or one it made itself (it leaves a
`.bvm-bench-build` marker).

A full run takes 20 to 40 minutes per board, most of it flashing. Nothing
else may use the board's USB port while it runs.

### Before the first run on a board

**Back up its flash.** Nothing here restores a board for you.

* ESP32: `esptool read-flash 0 0x400000 esp32-backup.bin`.
* Uno R4 WiFi: read it over SWD through the bridge with the core's OpenOCD,
  configured as in `flash.sh`, with
  `-c "init; halt; dump_image uno-backup.bin 0x0 0x40000; shutdown"`. Take
  two dumps and compare them.
* Pico: `picotool save -a pico-backup.bin` from the bootloader.

**Get the bench onto the board once.** After that, every reflash is
unattended.

* ESP32: nothing to do.
* Pico: if it runs other firmware, hold BOOTSEL while plugging it in.
* Uno R4 WiFi: the first flash depends on what the board runs now. If it
  shows up as the bridge (`2341:1002`), `flash.sh` works as is. If its
  sketch drives the RA4M1's own USB (it shows up as `2341:006d`), the sketch
  owns the connector and the bridge is not there to flash through. Holding
  RESET hands the connector to the bridge only while the button is held:
  on release the bootloader waits about half a second and starts the
  sketch again. A 1200-baud touch resets the RA4M1, but on our Mac the host
  then never saw the bridge. Run `boards/uno_r4/first_flash.sh <image-dir>`,
  then hold RESET, plug the board in and release RESET: the script catches
  the RA4M1 over SWD inside that half-second, holds it in its bootloader and
  flashes the bench image (on our board after 16 attempts). The bench does
  not use native USB, so from then on the bridge keeps the connector.

### How the Uno R4 is reflashed

The Uno R4 WiFi's USB connector goes to an ESP32-S3 that acts as a serial
bridge and a CMSIS-DAP debug probe for the RA4M1. The bridge is supposed to
reset the RA4M1 into its bootloader when the host opens it at 1200 baud. On
our board that never reset the RA4M1. So `flash.sh` does over SWD what that
reset would do: it halts the RA4M1, writes `0x07738135` to the backup
register VBTBKR[0] (the bootloader's "stay" value) with PRCR unlocked, and
resets it. Then it waits until bossac sees the SAM-BA bootloader and uploads
with arduino-cli's touch turned off. Finally it writes the register back to 0
over SWD and resets the RA4M1 into the new sketch: once in about a dozen
flashes the value was still set when bossac reset the board, which then
stayed in its bootloader instead of starting the sketch. If anything fails
from the first register write on (the write itself, a silent bootloader, a
failed upload, the final clear), the same reset to 0 runs on the way out, so a failed flash leaves the board
running its previous sketch rather than stuck in the bootloader. One reflash
takes about 13 seconds.

### The Uno R4's stack

The Renesas core gives the main stack 1 KB, at the top of RAM with the heap
just below it, and nothing traps an overflow. The live VM needs more than
that, so the Uno sketch runs the bench on its own 2 KB stack. It paints the
bench stack and the main stack at boot and reports the deepest use it has
seen in its board facts (`#I`):

```
stack_bytes=1024 stack_min_free=756 stack_overflow_bytes=0
bench_stack_bytes=2048 bench_stack_used=1164
```

`stack_overflow_bytes` counts bytes written below the main stack's limit. It
must be 0. Measured: native 728, embedded 876 and live 1,164 bytes of the
bench stack.

### Images that do not depend on the machine

The live VM's cost per GPIO write on the ESP32 depends on where its code and
read-only data sit in flash, because the ESP32 runs code through a flash
cache shared with read-only data. Measured on 2026-12-28: identical code,
built from two checkouts whose paths differed by 57 characters, cost
`mix` 3,946 vs 2,821 cycles per write and `toggle` 2,485 vs 3,052. Absolute
source paths in panic strings had moved the dispatch tables by 160 bytes.

So `build.sh` rewrites every machine-specific path to a fixed one (Rust's
`--remap-path-prefix`, GCC's `-ffile-prefix-map`, and the Uno R4 core's
`PROJECT_NAME`), pins `__DATE__`/`__TIME__` to the commit with
`SOURCE_DATE_EPOCH`, and refuses an image that still contains `$HOME`, the
repo path or the output directory. Each footprint records
`interpreter_loop_bytes`, and `footprint.txt` the image's SHA-256.

Built from two checkouts at different paths, one commit gives:

| Board | Result |
| --- | --- |
| Pico | byte-identical images |
| ESP32 | identical layout; only the app descriptor's ELF hash and the image checksum differ (64 bytes) |
| Uno R4 | one 28-byte generic instance can be shared or emitted, because Cargo derives each path crate's ID from its location; `.text` can differ by 32 bytes |

A replicator should compare `image_sha256` (Pico), and the section sizes and
`interpreter_loop_bytes` (ESP32, Uno R4), with the published run's.

## BVM27 W0 measurements

BVM27 (live control) chooses its constants from measurements. They use this
bench's images with a few additions, all outside the published BVM20 modes:

* `build.sh <board> w0 any <out>` builds the live image plus on-board timers
  (`core/bench_w0.c`, the `#M` command), stack painting on the Pico and the
  loop task's stack mark on the ESP32. It reports `mode=w0`.
* `BVM_BENCH_EXTRA_FEATURES=small-endpoint` builds a live image with the
  smallest endpoint buffers BVM27 2.6 allows, for a static-RAM comparison only.
  The variable is recorded as `extra_features=` in `footprint.txt` and on the
  boot line (`none` otherwise), is refused for embedded, native and
  hand-written builds, and `analyze.py`, `compare.py` and `compare_interp.py`
  refuse to compare images that differ in it unless given
  `--variable extra_features`, in which case every table they write names each
  run's or image's features.
* `bvm-bench w0 <board> <port> <part> <log>` drives one group of
  measurements (`host/src/w0.rs` lists the parts). `ips` and `upload` also run
  against a plain live image.

`w0_summary.py <run-dir>` turns a run's logs and footprints into medians and
spreads. It refuses a board chunk whose `#SUM` does not match and a log that
was cut short, and figures from any image but the plain one; see its header
for the two override flags.

## Publishing a run

A run directory identifies the hardware and the host it ran on: the ESP32's
boot line carries its MAC address and esptool prints it again in the log, the
Uno R4's boot line carries the RA4M1 unique ID, OpenOCD logs the debug
bridge's serial number, port names carry USB serial numbers, and logs carry
the host's paths. Publish a copy made by `publish_copy.py <run> <dest>`, never
the run itself. It works in layers, so that one missed spelling does not
leak:

* it copies only an allowlist: board output and iteration timings under
  `raw/`, `meta.json`, `environment.txt` and the summaries. `bench.log` (tool
  output) and `build/` (images embed host paths; their hashes are in
  `environment.txt`) stay private, and an unexpected file under `raw/` stops
  the copy rather than being dropped;
* it harvests identifier values from every file, `bench.log` included, and
  replaces each in every spelling, case-insensitively;
* it seals the affected chunks again (a boot chunk is used only if its sum
  verifies);
* it then checks the copy, its file names and `REDACTIONS.md` for anything
  *shaped* like an identifier, harvested or not (a separated MAC, a
  `mac`/`uid`/`serial`/`SN`/`SER` field or USB `iSerial` descriptor not
  followed by `REDACTED`, a device or home path, an email address, the
  host name, the Mac's ComputerName and LocalHostName, the user name), and
  that the copy parses exactly as the original on every trial, event and
  verdict.

Any failure deletes the copy. `REDACTIONS.md` in the copy lists what
changed. `test_publish_copy.py` tests each layer with the line shapes the
real tools print.

## Evidence class

Timing is **device-instrumented**: each board measures itself with its own
cycle counter, at the CPU clock it reports at boot. The pins are not observed
externally, and one unit of each board is not a population. Edge timing,
unit-to-unit spread and energy need more units and an external logic
analyzer, and are reported separately when added.

## What the fast form costs (BVM25 5.4)

`python3 fast_size.py` builds the size probe (`firmware/src/size_probe.rs`) for
the three boards, without and with the runtime's fast form, and holds the
difference in RAM and flash to a budget per board. It builds only and touches
no hardware. It needs the toolchains `build.sh` uses, and fails rather than
skips a board it cannot measure. `check.sh` runs it. The figures are recorded
in BVM27 1.4.

The gate also fails on a negative figure, on the fast loop outside its RAM
section, on the stack interpreter's RAM loop reaching anything different, or
anything a different number of times, in the fast build (or `call` newly
reaching anything but a named method), and on a port that names no loop section
having a `board_vm_*` section after all.

Two kinds of check watch the hot paths. The rules above are relative, comparing
the build without the fast form to the build with it: they guard "the fast
feature must not slow the stack interpreter". The committed baselines,
`hot_path_esp32.txt` and `hot_path_pico.txt`, guard hot-path changes in
general: they list what `board_vm_run` and `board_vm_call` reach in the fast
build, and how often, and any difference fails. If a change is intended, run
`python3 fast_size.py --update-baseline` and commit the diff with it. Neither
sees a path grow slower without reaching anything new. `python3 stack_depth.py <library.a> <root>` estimates the deepest stack
below a function in one of the Thumb libraries it leaves in
`firmware/target/fast-size/`; it is an estimate, not a board measurement.

## Embedded fast-path profiling (BVM25 5.5)

Use the usual embedded-build toolchain environment and a separate output
directory for each image.

```sh
BVM_BENCH_EXTRA_FEATURES=embedded-fast ./build.sh pico embedded toggle "$fast_out"
./build.sh pico embedded toggle "$stack_out"
```

The opt-in also works with `esp32`. The Uno R4 requires its memory gate
before enabling it. Both images use the same compiled-in BVM1 module and
BVM20 hooks. The fast image validates and translates the module at boot.
The cycle count excludes translation, release and the route check.
The collector refuses a trial if the runtime selected the stack route or
release failed. Keep each sealed `ran_in=fast` trace beside its footprint.
The footprint distinguishes the opt-in and checks the fast loop's RAM
placement. Declare `extra_features` when comparing this image with the
stack build so the feature difference appears in the output. This build
measures the untimed path. Qualification also needs the same-image fallback
control, measured timed peaks and stack high-water marks required by BVM25.

The sealed boot field `translate_cycles` measures one successful
translation and image check after admission. Reset the board between
independent samples. The steady-state call counter starts after loading the
module and its fast image.

For the ESP32 owned GPIO comparison, set `BVM_BENCH_ESP32_GPIO=owned` for
each engine. The image claims GPIO2 and GPIO4 before timing and still
changes direction and pull during the corresponding hooks. In the fast
embedded build the fixture moves the generated dispatch tables and
ownership helpers into RAM and records the relocated sections.

### Live fast-form profiling

Opt in with `BVM_BENCH_EXTRA_FEATURES=live-fast`. The live fixture translates
after successful program admission, records the resulting cycle count and
reports whether each edit ran on the fast path. The host records the
upload-to-trace interval separately from assembly and validates the complete
trace seal, ordered effects, return and instruction count. An unsupported
module can still run with the admitted stack path.

The Uno edit fixture requires an explicit recorder size of at most 80
events, with `small-endpoint` providing the measured endpoint size.
It uses a 4 KiB switched stack with painted stack and heap guards. This
configuration is intended for short edits and carries a distinct recorder
capacity from the 528-event embedded timing suite.

### BMP388 sensor workload

The [sensor fixture](interp/sensor/README.md) describes the virtual oracle,
supported hardware image builds and the `bench.py --sensor` modes.

### External GPIO trace check

Export raw digital CSV with timestamps, or scalar VCD with its timescale.
Select a capture window containing one complete trial on a GPIO output,
including a sample at the initial pin level before the first write.
The [Saleae export instructions](https://www.saleae.com/support/logic-software/saving-and-exporting-data/binary-and-csv-export-formats-2025-update)
describe the raw digital CSV format.

```sh
python3 verify_logic_analyzer.py digital.csv pulse.collect.txt \
  --channel 'Channel 0' --pin 2 --trial 0 --start 0.15 --stop 1.70 \
  --tolerance-us 1 --clock-ppm 100
```

Use the tolerance and clock-rate allowance recorded for your acquisition.
The numbers in the command illustrate a capture window and measurement
budget. The verifier reads a successful checksum-verified device trial,
checks the selected GPIO transition sequence and looks for a common
offset and clock rate that place all analyzer edges inside the measured
GPIO-write hook windows, with the supplied tolerance. The JSON report
includes interval and pulse-width bounds. Repeated samples and writes
that keep the current level contribute no edges. Unexpected edges in
the selected window fail the comparison. The selected window should
exclude direction-change transitions outside the write sequence.

This verifier covers one GPIO channel for the existing BVM20 fixtures.
BVM24 bus and release qualification uses its sync markers, decoded bus
transactions and wider evidence contract.

Export LaTeX status macros separately from the raw files with
`python3 analyze.py --peripheral-tex peripheral-results.tex`. Pass
`--sensor <sealed-trace>` for each physical BMP388 collection and
`--logic <receipt.json>` for each successful pulse alignment. With no
supplied evidence both statuses are “Not measured”.

### Unified deployment images

Use the same build entry point for ESP32, Pico and Uno R4 WiFi. Set
`BOARD` to `esp32`, `pico` or `uno_r4`, and give each image a fresh
output directory.

```sh
bash build.sh "$BOARD" live-fast any "$OUT/live-fast"
bash build.sh "$BOARD" embedded-fast pulse "$OUT/embedded-fast"
bash build.sh "$BOARD" embedded-stack pulse "$OUT/embedded-stack"
bash build.sh "$BOARD" ejected-c pulse "$OUT/ejected-c"
```

Live and embedded Fast-Form use the shared runtime. GPIO workloads on ESP32
use owned-pin hooks, Pico places fast dispatch and ownership checks in SRAM,
and Uno uses a compact frame and descriptor cache. Uno uses guarded switched
stacks of 2.5 KiB in the live image and 2 KiB in the embedded Fast-Form image.

The deployment default allocates zero recorder bytes. Set
`BVM_BENCH_RECORDER=full` to collect ordered events. Uno Live + Fast defaults
to the board-tiered 80-event buffer in this mode. Set
`BVM_BENCH_RECORDER=digest` in a live build to record the event count and
digest in 12 bytes. The link receipt reports recorder and switched-stack
sizes alongside flash and static RAM. Use the host to qualify 30 live edits
and check return values, instruction counts and the execution route.

```sh
"$BVM_BENCH_HOST" live-sweep "$BOARD" "$PORT" toggle 30 "$RUN/toggle.csv"
"$BVM_BENCH_HOST" live-sweep "$BOARD" "$PORT" mix 30 "$RUN/mix.csv"
"$BVM_BENCH_HOST" virtual-sensor-sweep 30 "$RUN/virtual-bmp388.csv"
```

The digest image also checks the effect count and digest against the
software oracle. Use the full recorder for individual effect timestamps
and the [sensor procedure](interp/sensor/README.md) for I²C capture.
