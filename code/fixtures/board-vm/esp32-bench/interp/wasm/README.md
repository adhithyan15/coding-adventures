# BVM21 WebAssembly harness (wasm3, WAMR)

The three BVM20 workloads (`mix`, `toggle`, `pulse`), written once in C,
compiled to WebAssembly, and run on the boards by a WebAssembly runtime,
measured by the same C code as Board VM. See
[BVM21](../../../../../specs/BVM21-board-vm-against-on-board-interpreters.md)
for the protocol.

A runtime is built into the board's BVM20 firmware with `../../build.sh`'s
`hosted` mode: the BVM20 bench core and the board's own BVM20 port, with
`bench_workload()` running the module under the runtime. Each of the five
imports a module may have calls one BVM20 hook, so every effect is timed
by exactly the code that times Board VM's live, embedded and native builds.

```
  bench core ── bench_workload() ── runtime ── module's "workload"
      ▲                                              │ call bvm.gpio_write
      └──────── bvm_hook_gpio_write ◄── host glue ◄──┘ (hosts/*.c)
```

| Path | What it is |
| --- | --- |
| `workloads/bvm_imports.h` | the five imports (module `bvm`) and the export macro |
| `workloads/{toggle,mix,pulse}.c` | each workload as an exported `workload()` |
| `wasm_module.py` | checks a module (only `bvm` imports, no memory, data, globals or start) and writes it as a C header |
| `hosts/wasm3_host.c` | wasm3 glue: loads the module once, runs `workload` per trial |
| `hosts/wamr_host.c` | WAMR glue: the same, through WAMR's embedding API |
| `build_wasm.sh` | compiles the modules, stages a runtime, builds one image per workload |
| `sweep.py` | flashes and collects every cell of one runtime on one board |
| `test_wasm.py` | every runtime on the host against `oracle.py`; the glue's refusals; the module check |
| `test_sweep.py` | the sweep's refusals, with the flasher and host tool faked |

## Pinned inputs

| Input | Version | Where from | Checked by |
| --- | --- | --- | --- |
| WASI SDK | 35.0 (`wasi-sdk-35.0-arm64-macos.tar.gz`, clang 23.1.6) | GitHub release `wasi-sdk-35` of WebAssembly/wasi-sdk | its `VERSION` file |
| wasm3 | v0.9.0, commit `0cd38327f0c721e75172f4f1eeb55854dc0517af` | tag `v0.9.0` of wasm3/wasm3 | `git rev-parse HEAD`, clean checkout |
| WAMR | 2.4.6, commit `0fa421193212b3fb45c7f59ec53662cc2851fcc7` | tag `WAMR-2.4.6` of bytecodealliance/wasm-micro-runtime | `git rev-parse HEAD`, clean checkout |

The WASI SDK archive's SHA-256 is
`257b6c4cf1fa06006418c59e7c53a5ccf7d7020a8f18698ddef5550c17db3109`, the
digest GitHub publishes for that release asset. The board toolchains are
BVM20's (ESP32 Arduino core 3.3.13, Arduino Renesas core 1.5.3, the Pico's
Rust port with Arm GCC 7-2017q4).

## The modules

Each workload is compiled to a freestanding wasm32 module, with no WASI and
no C library:

```sh
clang --target=wasm32-unknown-unknown -mcpu=mvp -O2 -nostdlib \
    -Wl,--no-entry -Wl,-z,stack-size=0 -Wl,--initial-memory=0 -Wl,--strip-all
```

MVP features only, so every runtime accepts them; no stack and no linear
memory, since the workloads keep every value in locals. `wasm_module.py
check` refuses any module that needs more than that, so a module never asks
a runtime for memory the boards would have to find. The modules are 174
(`toggle`), 265 (`mix`) and 346 (`pulse`) bytes.

The imports take and return `i32`. A runtime's glue checks each argument
against the hook's C type before calling it (`gpio_open(65538, 1)` would
otherwise become pin 2) and turns a refused hook into a trap, so the trial
is reported as faulted, as the Board VM reports a refused effect.

## Trusted modules only

The host glue (`hosts/*.c`) runs the three modules this harness compiles
from its own sources, checked by `wasm_module.py`. It is a measurement
harness, not a sandbox: do not reuse it to run WebAssembly from anyone
else. wasm3's embedded configuration has no native-stack limit on any of
the three boards (`d_m3MaxNativeStack 0`), and WAMR's native-stack check on
ESP-IDF depends on the FreeRTOS trace facility and was not tested here.

## Runtimes and modes

| Runtime | Mode in the chunks | Boards | Settings |
| --- | --- | --- | --- |
| wasm3 v0.9.0 | `wasm3_interp` | ESP32, Pico, Uno R4 | wasm3's embedded defaults (1 KiB code pages, no cascaded opcodes); ops in IRAM on the ESP32; 48 KiB fixed heap on the Pico; 1 KiB wasm stack |
| WAMR 2.4.6 classic interpreter | `wamr_classic` | ESP32 | WAMR's ESP-IDF interpreter build; 1 KiB wasm stack, no app heap |
| WAMR 2.4.6 fast interpreter | `wamr_fast` | ESP32 | the same, with WAMR's fast (pre-compiled) interpreter |

Each runtime's sources compile at `-O3` (wasm3's own ESP32 and Arduino
examples, WAMR's release builds) through one-line wrappers, so the bench's
own files keep the board's flags. WAMR runs on a POSIX thread of its own,
pinned to the bench's core, as WAMR's ESP-IDF example runs it: its ESP-IDF
platform calls `pthread_self()`, which asserts on the Arduino loop task
(`hosts/wamr_host.c`). The module is loaded and instantiated
when the first trial starts, before its first effect: the load is outside
every number reported, as Board VM's upload is.

### Not built

* **WAMR's AOT mode** (`wamrc`, the analogue of Board VM's ejection to C).
  WAMR 2.4.6 publishes `wamrc` for macOS only as an x86_64 build. Its LLVM
  has no Xtensa backend (it has X86, AArch64, ARM, Mips), and it links
  Homebrew's `/usr/local/opt/zstd/lib/libzstd.1.dylib`, which is not
  installed here. WAMR's own Xtensa recipe (`build-scripts/build_llvm.py
  --platform xtensa`) builds Espressif's LLVM fork (`xtensa_release_18.1.2`)
  from source: a clone of llvm-project, well past this harness's 1 GB limit
  for a download, before an LLVM build of an hour or more.
* **WAMR on the Pico and the Uno R4.** WAMR has no platform layer for
  either board's bench port, which runs on bare metal (WAMR 2.4.6's
  platform layers are for operating systems: ESP-IDF, Zephyr, NuttX,
  RT-Thread, RIOT, AliOS and desktop systems); one would be a new port of
  WAMR, not a measurement of it.

## Running it

wasm3 is at v0.9.0 and WAMR at WAMR-2.4.6. The build also needs what
`build.sh` does: `BVM_ESP32_TOOLS`, `BVM_UNO_R4_ARDUINO` and
`BVM_ARDUINO_CLI`. For another board, say `pico` or `uno_r4` in place of
`esp32`. Images are built in a new private directory, never a predictable
`/tmp` path.

```sh
export BVM_WASI_SDK=/path/to/wasi-sdk-35.0-arm64-macos
export BVM_WASM3_DIR=/path/to/wasm3
export BVM_WAMR_DIR=/path/to/wasm-micro-runtime
export BVM_BENCH_HOST=/path/to/bvm-bench
work=$(mktemp -d) && [ -d "$work" ] &&
    bvm-bench emit "$work/emit" &&
    ./build_wasm.sh wasm3 esp32 "$work/emit" "$work/wasm3-esp32" &&
    ./build_wasm.sh wamr_fast esp32 "$work/emit" "$work/wamr_fast-esp32"
```

Then, on the board (one image per workload, so each cell flashes one; `$work`
as above):

```sh
python3 sweep.py wasm3 esp32 <port> 240000000 30 "${work:?}/wasm3-esp32" <new-run-dir>
python3 ../../compare_interp.py <bvm20-run-dir> <new-run-dir> [<other-bvm21-runs>...]
```

The clocks are the BVM20 firmware's: 240000000 (ESP32), 125000000 (Pico),
48000000 (Uno R4). `<image-dir>/images.sha256` lists the SHA-256 of every
file `flash.sh` writes for each image (ESP32: bootloader, partition table,
`boot_app0.bin` and app, all from the build directory; Pico: the ELF; Uno
R4: the binary). The sweep flashes an image only if every one of them is
listed and still matches, and only if the list itself still has the hash
in `firmware.sha256`, which the run records as its `firmware_sha256`.
The WebAssembly runs of 2026-12-28 were made before this check and
hashed the app binary only; their NOTE.txt says how each was verified. The runtime's sources are exported from the pinned commit
with `git archive` (`<out-dir>/runtime-src/`), so nothing else in the
checkout reaches the build. On the Uno R4, after each
cell's trials the sweep asks the board for its facts again, without a reset
(`bvm-bench info`), into `<run-dir>/after/`: they carry the stack
high-water marks, and a cell whose stack ran out fails. (The ESP32 runs
esp32-wasm3-b and esp32-wamr_*-c also have `after/` files; they describe a
fresh boot, because the DevKit resets when the host closes its port, and
the sweep no longer asks there.)

The set's `footprint.txt` records the runtime's and the C flags and the
flash settings of the BVM20 build shell the images share, and every board
must read the same settings back.

## Testing without a board

`test_wasm.py` needs `BVM_WASI_SDK`, `BVM_WASM3_DIR` and `BVM_WAMR_DIR`.

```sh
python3 -I test_wasm.py "${work:?}/emit"
python3 -I test_sweep.py
```

The parts that are not WebAssembly's are shared with the other hosted
engines: `../hosted_sweep.py` (the sweep), `../hosted_build.sh` (taking in
pinned sources), `../script_module.py` (a script as a C array) and
`../controls.py` (the flashed controls). `build_wasm.sh` also builds
`control-mix255/`, which the sweep flashes first.

`test_wasm.py` builds each runtime for the host (WAMR on its own darwin or
linux platform layer, with the ESP32 build's definitions otherwise), runs
every workload through `../../host_check.c`'s recording hooks and compares
the effects and result with `oracle.py`. A runtime whose source variable is
unset is skipped, and a skip makes the script exit 1.
