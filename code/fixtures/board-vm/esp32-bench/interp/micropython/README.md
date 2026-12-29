# BVM21 MicroPython harness

The same three BVM20 workloads (`mix`, `toggle`, `pulse`), written in Python
and run by MicroPython on the board, measured by the same C code as the
Board VM: the BVM20 bench core (`../../core/bench_core.c`) is compiled into
MicroPython as the user C module `bvmbench`. See
[BVM21](../../../../../specs/BVM21-board-vm-against-on-board-interpreters.md)
for the protocol and why it is built this way.

| Path | What it is |
| --- | --- |
| `bvmbench/modbvmbench.c` | the Python module: the six effect hooks, and `serve()` |
| `bvmbench/bench_port_micropython.c` | the bench port on MicroPython's HAL, per board |
| `bvmbench/bench_config.h` | the core's configuration (`BVM_MODE_INTERP`) |
| `bvmbench/micropython.cmake`, `.mk` | user C module build files (CMake and Make ports) |
| `build_mpy.sh` | stages the module with the core and builds one board's image |
| `uno_r4_board.py` | derives the unofficial UNO R4 WiFi board from MicroPython's EK_RA4M1 |
| `flash_mpy.sh` | flashes a `build_mpy.sh` output (checks its SHA-256 first) |
| `sweep.py` | uploads and collects all nine cells on one board, checking the clock |
| `workloads/*.py` | each workload as `workload_bytecode`, `workload_native`, `workload_viper` |
| `workloads/main_template.py` | the board's `main.py`: sets the BVM20 clock, then `serve()` |
| `test_workloads.py` | runs all nine variants under CPython against `oracle.py` (`python3 test_workloads.py`) |
| `disassemble.py` | lists the bytecode MicroPython's compiler makes of each `workload_bytecode` |

## Running it

| Board | MicroPython port | SDK | Clock (as BVM20) | Port the host uses |
| --- | --- | --- | --- | --- |
| ESP32 DevKit V1 | esp32 (ESP32_GENERIC) | ESP-IDF v5.5.2 | 240 MHz | the CP2102's serial port |
| Raspberry Pi Pico | rp2 (RPI_PICO) | pico-sdk 2.3.0 | 125 MHz | `usb:2e8a:0005` |
| Arduino UNO R4 WiFi | renesas-ra (ours, from EK_RA4M1) | FSP 4.4.0 | 48 MHz | `usb:2341:1002` |

`BVM_MPY_DIR` is MicroPython v1.29.0 with the port's submodules updated. For
the ESP32, `IDF_PATH` and `IDF_TOOLS_PATH` name ESP-IDF v5.5.2 and its tools;
the Pico and Uno need cmake, ninja (Pico) and arm-none-eabi-gcc 14.3 on
`PATH`. Images are built in a new private directory, never a predictable
`/tmp` path.

```sh
export BVM_MPY_DIR=/path/to/micropython
export BVM_BENCH_HOST=/path/to/bvm-bench
work=$(mktemp -d) && [ -d "$work" ] &&
    "$BVM_BENCH_HOST" emit "$work/emit" &&
    ./build_mpy.sh <board> "$work/emit" "$work/mpy-<board>" &&
    ./flash_mpy.sh <board> "$work/mpy-<board>" <port> &&
    python3 sweep.py <board> <port> <cpu-hz> 30 "$work/mpy-<board>" <run-dir>
```

The images run their flash as BVM20's do, not as MicroPython's defaults do:
ESP32 at 80 MHz QIO (MicroPython's own `sdkconfig.flash_qio_80m`), Pico with
its stock quad W25Q080 boot2 at `clk_sys`/2. The build writes `footprint.txt`
with those settings and the optimisation flags, and the sweep refuses an
image without it.

`sweep.py` writes `<run-dir>/raw/mpy_<variant>-<workload>.txt`, the layout
`analyze.py` reads, so the traces are checked against the same oracle as
every BVM20 build. Each cell uploads the workload and a `main.py` with
`bvm-bench mpy-put`, then runs `bvm-bench collect`; a cell whose boot chunk
reports another clock fails.

### Fairness: the same primitive as BVM20 on every board

The bench port (`bvmbench/bench_port_micropython.c`) makes each effect with
the primitive the board's BVM20 firmware uses (its header has the table).
Two places differ from MicroPython's own HAL, on purpose: the Pico counts
cycles with SysTick (MicroPython's `ticks_cpu()` there is the microsecond
timer), and the Uno writes pins with one PCNTR3 store as Arduino does
(MicroPython's renesas-ra HAL unlocks the PFS write protection around
each write).

### The unofficial UNO R4 WiFi board

MicroPython has no UNO R4 board. `uno_r4_board.py` derives one from
EK_RA4M1 (same chip) and lists every change: the HOCO clock, the REPL on
the USB bridge's UART, the image at 0x4000 after the Arduino bootloader,
and, to fit, nine unused built-in modules left out, no frozen modules and
a smaller GC heap (12,800 bytes, because the bench's 528-event trace buffer
takes 6.3 KB). The interpreter's configuration (EXTRA_FEATURES level,
computed goto, the Thumb emitter for `@native` and `@viper`) is as on the
other boards.

### The bytecode each workload runs

```sh
make -C "$BVM_MPY_DIR/mpy-cross"
python3 disassemble.py "$BVM_MPY_DIR" toggle
```

This compiles `workload_bytecode` alone with the tree's `mpy-cross` and
prints `tools/mpy-tool.py -d`'s listing of it. It is how the paper counts the
instructions each interpreter runs per pin write: 17 bytecodes in
MicroPython's `toggle` loop, against 14 BVM1 instructions in Board VM's. The
compiler turns `for n in range(500, 0, -1)` into an inline counter, so the
loop has no iterator calls. `native` and `viper` functions compile to machine
code and have no bytecode to list. Nothing here touches a board.

## Notes

* The Python sources are MicroPython, not CPython: `@micropython.viper`
  functions use viper's machine-integer types (`uint`), which CPython and
  ruff do not know.
* `serve()` turns off Ctrl-C while it runs, because the console carries the
  bench protocol. `#X` (sent by `mpy-put`) returns to the REPL.
* The boot chunk carries no MAC address or unique ID.
