# BVM21a — Four more engines: Lua 5.4, Berry, JerryScript, AtomVM

**Status:** design only (2026-12-28), revised after review rounds 1 and 2 (see
the [review record](#review-record)). Nothing here has been built,
flashed or measured. Amends
[BVM21](BVM21-board-vm-against-on-board-interpreters.md); the workloads, the
hooks, the oracle and the measures are
[BVM20](BVM20-interactive-to-native-benchmark.md)'s and are not changed.

BVM21 compares Board VM with MicroPython, Espruino, wasm3 and WAMR. This
amendment adds four engines a reader will ask about next:

| Engine | Language | Why it is here |
| --- | --- | --- |
| Lua 5.4 | Lua | the reference small register VM; NodeMCU and eLua put it on these chips |
| Berry | Berry | the scripting engine inside Tasmota, written for microcontrollers |
| JerryScript | JavaScript | a bytecode JavaScript engine, where Espruino has none |
| AtomVM | Erlang | runs real BEAM modules on the ESP32 and the Pico; we ship an Elixir client |

It is written to the harness as issue #24200 leaves it: every image's
flash clock and flash read mode are read back and recorded, `mix` is
reported as cycles per loop iteration beside the median gap, and Espruino
has an `-O2` variant. #24200 has not landed. It is a prerequisite of the
first work item here, not an assumption the gates may lean on.

## How to read the evidence

| Tag | Meaning |
| --- | --- |
| [S] | read in the engine's source at the version named (nothing was built) |
| [D] | stated by the project's own documentation or release page |
| [C] | computed for this document with a few lines of Python |
| [N] | not verified; the work item that builds it must establish it |

Source was read in the survey's shallow clones: AtomVM `v0.6.6` and
`v0.7.0-beta.0`, JerryScript `v3.0.0`, Berry `v1.1.0`, Lua `v5.4.8`. Lua is
pinned one patch release later (5.4.9, below), so every Lua [S] claim is to
be checked again in the pinned tarball before it is relied on.

## Decisions

1. **Three of the four are libraries, so they are hosted in Board VM's own
   bench firmware.** Lua, Berry and JerryScript ship no firmware of their
   own. They are built with `build.sh`'s `hosted` mode, as wasm3 and WAMR
   are: the BVM20 core, the board's own BVM20 port, and a
   `bench_workload()` that calls the script's `workload` function. The
   toolchain, SDK and image settings are then Board VM's, on all three
   boards. The clocks and the flash read mode are still read back from
   the running image and gated, not taken from the configuration.
2. **AtomVM is a firmware, so the bench core goes into it,** as it went
   into MicroPython and Espruino: a component with a NIF collection, built
   by AtomVM's own ESP-IDF and Pico projects.
3. **The headline row is each engine built the way its project ships
   release images. Any other optimisation level is its own labelled
   row.** This holds for the engines BVM21 already has as well as the
   new ones; see [The headline rule](#the-headline-rule). `-O2` is run
   as a variant wherever the release build is not `-O2`.
4. **Stock placement is the row; IRAM placement is a labelled ESP32-only
   variant.** None of the four puts its interpreter loop in RAM. Board VM,
   MicroPython and wasm3 do.
5. **A source form and a precompiled form are separate rows,** as in
   BVM21. Loading is outside the effect region and every gap, and its
   cost is reported as its own figure.
6. **The 32-bit arithmetic is written the way the language requires, and
   the integer width is a build variant where the engine makes it one.**
   Lua and Berry each get a stock 64-bit row and a 32-bit row.
7. **No result is truncated to fit, and every image proves its integer
   width.** A binding accepts a result only if it is an integer inside
   the range its row declares. The glue asserts the width at compile
   time, the boot chunk reports it, and the comparison checks it.
8. **A row exists only if its run equals Board VM's, digest for digest,
   workload by workload.** See
   [The check that fails closed](#the-check-that-fails-closed).
9. **A board an engine does not support is reported as not supported, with
   the reason.** A board it supports on paper but does not fit is reported
   as "does not fit", with the shortfall. Neither is worked around
   silently.
10. **Versions are the latest release of each project. Pre-releases and
    unreleased heads are owner questions.**
11. **Engine sources are not edited, with one exception that is recorded
    and hashed.** `luaconf.h` sets `LUA_32BITS` to 0 unconditionally, so
    a command-line `-DLUA_32BITS=1` does nothing (round 1 compiled it
    and got 8-byte integers). The `lua32` build, and only it, changes
    that one line. Berry's width is set in `berry_conf.h`, which is the
    embedder's file by Berry's design, so `berry32` has its own
    configuration header and no engine file is touched. See
    [Lua](#lua-549) and [Berry](#berry-v110).
12. **All three workloads are run on every engine:** `toggle`, `mix` and
    `pulse`, as in BVM20 and BVM21. None is excluded.
13. **No build may reach the network, and every source is verified
    before it is used.** See
    [Sources and builds](#sources-and-builds).

## The headline rule

The row quoted for an engine is the engine as its project builds release
images. A different optimisation level is a different, labelled row, and
is never the one quoted as "the engine". The rule covers the engines
BVM21 already measures as well as the four added here.

| Engine | Headline row: as the project ships | Variant rows | Departures from the project's build, stated on the row |
| --- | --- | --- | --- |
| Board VM | its release build | none | none |
| MicroPython | the port's own board configuration and flags (`ESP32_GENERIC`, `RPI_PICO`), bytecode | `native` and `viper` are forms, not flag variants | the Uno R4 board definition is ours |
| Espruino | the `ESP32_IDF4` release build, whose interpreter is compiled `-Og` | `-O2` (#24200) | radios switched off; variable store capped; runs on core 0, where every other ESP32 row runs on core 1 |
| wasm3 | its embedded configuration at `-O3`, as its ESP32 and Arduino examples build it | none | none |
| WAMR | its ESP-IDF interpreter build at `-O3` | none | runs on a thread of its own |
| Lua | the makefile's `-O2`, stock `luaconf.h` | `lua32`; `_iram` | library set without `io`, `os`, `package`, `debug` |
| Berry | the Makefile's `-O2`, the default `berry_conf.h` | `berry32`; `_iram` | none |
| JerryScript | `MinSizeRel` (`-Os`) | `_o2`; `_iram` | no link-time optimisation; heap sized by us |
| AtomVM | `sdkconfig.release-defaults` (`-O2`) on the ESP32; on the Pico the build type its release workflow uses [N: to be read from its workflow file at the pin] | `_iram` | one scheduler (SMP off); main task on core 1 |

Three things are made equal for every row on a board, and are departures
from several projects' release images: the CPU clock, the flash clock
and the flash read mode. BVM21 already requires the first; the study of
MicroPython and Espruino showed why the other two are needed. Each is
read back from the running image and printed with the table.

**The core is gated only where it is a configuration line.** The ESP32's
cycle counter is per core, and the two cores do not carry the same
background work, so each image reports the core its bench runs on. The
hosted engines share Board VM's build (Arduino's loop, core 1), and
AtomVM's main task is put there by one `sdkconfig` line, so for those
the comparison requires core 1. Espruino pins its own task to core 0 in
its source (`targets/esp32/main.c:168`). Moving it would be an engine
edit, and decision 11 allows only one. So Espruino's core is recorded
and printed on its row as a stated departure, and is not gated.
MicroPython needs no departure: its port sets `MP_TASK_COREID` to 1
unless the build is single-core (`ports/esp32/mphalport.h:51-55` at
v1.29.0 [S]), so the dual-core `ESP32_GENERIC` build runs on core 1. Its
core is recorded, and gated at 1 like the others.

**What this amendment changes for rows BVM21 has already published.**
Four things, and no more:

1. *Espruino's `-O2` image is a labelled variant.* Its headline stays
   the stock `-Og` build.
2. *The flash clock is made equal, so the ESP32 rows of MicroPython and
   Espruino must be run again.* Both ran with flash at 40 MHz against
   Board VM's 80 MHz. The study's single runs at 80 MHz put Espruino
   about 1.7x faster (41 to 43% fewer cycles) and MicroPython's `mix`
   about 9% faster in bytecode and 10% in `native`; MicroPython's
   `toggle` and its `viper` rows did not move. The published figures
   stand as measured at 40 MHz until the new runs replace them, and are
   labelled so.
3. *Espruino's row carries "core 0".* No figure changes; a departure
   that was unstated is now stated.
4. *Trial 1 is left out of wasm3's and WAMR's call regions.* This
   changes no published figure: BVM21 publishes effect regions and
   gaps, which the load never touched. Call-region statistics for
   hosted rows have n = 29, and say so.

## Engines, versions and boards

| Engine | Pin | Commit | License | Released |
| --- | --- | --- | --- | --- |
| Lua | 5.4.9 (`lua-5.4.9.tar.gz`) | tag `v5.4.9` = `312b9efaa1061c2c4cad08554dbc1351c3270eef` on the `lua/lua` mirror | MIT | 2026-08-25 [D]; lua.org says it is the last 5.4 release |
| Berry | `v1.1.0` | `b5ede66721937533fbf5c286ef44a5111ea30c75` | MIT | 2022-08-01 [D] |
| JerryScript | `v3.0.0` | `50200152feb724a74a5f64e44d7885151537cfad` | Apache-2.0 | 2024-12-18 [D] |
| AtomVM | `v0.6.6` | `ff993a80963298b532c1e573f883951ecaac9fef` | Apache-2.0 OR LGPL-2.1-or-later | 2025-06-23 [D] |

The Lua tarball's SHA-256 is
`2335b6c582a52654f94612bf10d2f4672805d05329aa6568b1d8cd9e5c6fb8e6`, as
lua.org's download page lists it. The other three are fresh clones checked
with `git rev-parse HEAD` and a clean tree, as wasm3 and WAMR are.

| Engine | ESP32 DevKit V1 | Raspberry Pi Pico | Arduino Uno R4 WiFi |
| --- | --- | --- | --- |
| Lua 5.4.9 | yes | yes | to be attempted; may not fit |
| Berry v1.1.0 | yes | yes | to be attempted; may not fit |
| JerryScript v3.0.0 | yes | yes, as an unofficial port | to be attempted as an unofficial port; expected not to fit |
| AtomVM v0.6.6 | yes, official | yes, official | **not supported** |

The evidence, engine by engine:

* **Lua** is ISO C and asks its host for an allocator function, a C
  library and nothing else. The project ships no board port; there is
  none to be official. It allocates through a function its host
  supplies; see [Memory](#memory) for what each board gives it.
* **Berry** is C99 with a port file (`default/be_port.c`) the embedder
  rewrites, and a configuration header. Its README claims a core under
  40 KiB and a heap under 4 KiB on a Cortex-M4 [D]. It also ships no board
  port, and it needs `malloc`, as Lua does.
* **JerryScript** has an ESP-IDF target in its tree
  (`targets/baremetal-sdk/espressif`), last tested by the project with
  ESP-IDF `release/v4.4` [D]. Here it is hosted in Board VM's firmware with
  a port file of ours (the `jerry_port_*` functions of `jerryscript-port.h`
  [S]), so it is not that target. It has no RP2040 or Renesas target (its
  targets are Espressif, Particle, Mbed OS, NuttX, OpenWrt, RIOT and Zephyr
  [S]), so the Pico and Uno R4 rows are labelled "unofficial port", as
  MicroPython's Uno R4 row is.
* **AtomVM** has platform directories for `esp32`, `rp2040`, `stm32`
  (through libopencm3), `generic_unix` and `emscripten` [S]. There is no
  Renesas RA platform, so the Uno R4 is not supported; writing one would
  be a new port of AtomVM, not a measurement of it.

The Uno R4 has 32 KB of RAM, of which the bench keeps a 6.3 KB trace and a
2 KB stack, and 240 KB of flash above the bootloader. Whether an engine
fits is found by building it: the image must link, and the sweep's
stack-paint check must pass. "Does not fit" is a result and is printed in
the table with the number of bytes it is short.

## Hooks

Every engine reaches the hardware through the six BVM20 hooks, compiled
from the same `bench_core.c`. A hook reads the cycle counter as its first
and last act, and the effect gap runs from one hook's last read to the
next hook's first. So the hook's own cost is the same C code in every row
and lies outside every gap. What lies inside the gap is the engine's cost
of calling a native function, which is part of what is being measured.

Each engine has a thin binding that does what MicroPython's does and no
more: check each argument's range before narrowing it to the hook's C
type, call the hook, turn a refused hook into the language's error.

| Engine | Binding | How the script names a hook |
| --- | --- | --- |
| Lua | a global table `bvm` of C functions (`lua_CFunction`) | `local gpio_write = bvm.gpio_write` once, then a local call |
| Berry | a native module `bvmbench` in the module table | `var gpio_write = bvmbench.gpio_write` once, then a global call |
| JerryScript | a global object `bvmbench` of external functions | `var gpio_write = bvmbench.gpio_write;` once, as the Espruino sources do |
| AtomVM | a NIF collection for module `bvmbench` | `bvmbench:gpio_write(2, Level)` |

Binding a hook to a name once follows the Espruino and MicroPython
workloads, so no row pays a table or property search per call that
another row was spared.

**Truthiness differs, and the binding must not guess.** In Lua the integer
0 is true. `gpio_write`'s level is therefore read by type: a boolean is
its value, an integer is high when non-zero, anything else is an error.
The same rule is written out for Berry, JerryScript and Erlang (`true`,
`false` or an integer) so that `gpio_write(2, 0)` is low everywhere.

### Calling the workload

Lua, Berry and JerryScript can call a script function from C
(`lua_pcall`, `be_pcall`, `jerry_call`), so the core's trial loop is
unchanged: `bench_workload()` runs between two counter reads.

AtomVM cannot: a NIF has no way to call back into Erlang [N; no such
function is in `erl_nif.h` or `nifs.h`]. So the Erlang side drives, and
the core gains two things: a poll that parses the host's commands
without running the trials itself, and a split trial.

```
bench_core_poll()     read waiting serial bytes; answer #I and #R in
                      place; return the trial count of a #T n, else 0
bench_trial_begin()   clear the trace, read the counter
        ... the Erlang process calls workload() ...
bench_trial_end(r)    read the counter, emit the trial
```

```erlang
loop() ->
    case bvmbench:poll() of
        0 -> ok;
        N -> run(N)
    end,
    loop().

run(0) -> bvmbench:done();
run(N) ->
    bvmbench:trial_begin(),
    R = (catch workload()),
    bvmbench:trial_end(R),
    run(N - 1).
```

* **How `#T n` arrives.** The `poll` NIF reads the port's serial, exactly
  as `bench_core_loop()` does, and hands the count to Erlang as an
  integer. Erlang never reads the console itself.
* **One console, two writers.** AtomVM's own output and ESP-IDF's log go
  to the UART the port writes to (USB CDC on the Pico). The Erlang side
  prints nothing and the log level is "error". If AtomVM does print, for
  example a crash report, the line lands inside a chunk, the chunk's
  FNV-1a hash fails, and the trial is counted corrupt. That is the
  existing fail-closed path; nothing is filtered.
* **Which core.** With SMP off AtomVM runs in ESP-IDF's main task, which
  is on core 0 by default, where Arduino's loop, and so Board VM, is on
  core 1. The image sets `CONFIG_ESP_MAIN_TASK_AFFINITY_CPU1` so both
  measure on core 1. The boot chunk reports the core the bench runs on
  for every ESP32 image; the comparison requires core 1 of AtomVM and
  the hosted engines, and prints it for the rest (see
  [The headline rule](#the-headline-rule)).

The effect region and every gap are defined by the hooks and do not
change. AtomVM's **call region** additionally holds one NIF return and one
NIF call; it is reported with that note and is not compared with the
others' call regions.

## The four embeddings

Common to the three hosted engines:

* The script, in each form, is compiled into the image as a C array by a
  checked generator, as `wasm_module.py` does for a module. One image per
  workload and form. There is no upload path, because these libraries
  have none; one would be ours.
* The engine is created and the script loaded when the first trial
  starts, before its first effect. So the load is outside the effect
  region and every gap, but inside trial 1's call region. Call-region
  figures for hosted rows therefore use trials 2 to 30 (n = 29), and
  say so; the wasm3 and WAMR rows, which load the same way, get the same
  treatment. No published figure moves, since BVM21 publishes effect
  regions and gaps only.
  The glue reads the counter around the load and reports `load_cycles`
  with the board facts after the trials.
* One engine instance serves all 30 trials, so a trial can pay for
  collecting an earlier trial's garbage. That is how a long-running
  script behaves, and it shows as spread between trials.
* Engine sources are compiled, unedited, through one-line wrappers
  carrying the optimisation level, as the WebAssembly runtimes are. A
  `#pragma GCC optimize` is close to, but not identical to, the
  command-line flag; the build records the flags each object was
  compiled with.
* On the ESP32 the image is the Arduino core build BVM20 uses
  (`FlashSize=4M,PartitionScheme=default,CPUFreq=240`; ESP-IDF 5.5 under
  it): 240 MHz CPU, 1,000 Hz tick, and whatever flash clock and read
  mode that build really runs at. Its image header says DIO at 80 MHz,
  but the Arduino core's default menu entry is QIO and its bootloader
  may switch mode after the header is read, so the mode is [N] until
  read back; see [Flash clock and read mode](#flash-clock-and-read-mode).

**Placement.** Every build, on every board, records from its ELF the
address and section of the engine's dispatch function (`luaV_execute`,
`vm_exec` in `be_vm.c`, `vm_loop`, `context_execute_loop`), and the same
for Board VM's run loop. On the ESP32 that says IRAM or mapped flash; on
the Pico, RAM or XIP flash; on the Uno R4 everything is in internal
flash. On the ESP32 the four engines' loops are in flash, read through
the cache, where Board VM's, MicroPython's and wasm3's are in IRAM. The
study of MicroPython and Espruino found that flash-resident code moved by
1.7x with the flash clock, so placement is a column of the table on the
ESP32 and the Pico.

The `_iram` variant (ESP32 only) moves the object file holding the
dispatch function into IRAM and its read-only data into DRAM by renaming
that one object's sections in the hosted build, and by a linker fragment
in AtomVM's ESP-IDF project. No engine source is edited for it. It is
labelled "not how the project ships". If the object does not fit in IRAM
the variant is recorded as not built, with its size.

### Flash clock and read mode

A flash-resident loop is as fast as the flash is read, so two images
compare only if they read flash the same way. The gate is on registers
read from the running image, never on configuration or the image header.

| Board | Read back and gated | Notes |
| --- | --- | --- |
| ESP32 | SPI0's clock register, and the read-mode bits of SPI0's control register (fast read, dual or quad, output or I/O) | both come from #24200, whose worker has been asked to add the read mode. A hosted image shares Board VM's build, so a difference there is a harness fault. AtomVM's `sdkconfig` is set to whatever Board VM's image reads back, then gated the same way. |
| Pico | the XIP controller's baud divider and its two read-format registers (`SSI_BAUDR`, `SSI_CTRLR0`, `SSI_SPI_CTRLR0`). The SHA-256 of the image's 256-byte second-stage boot block is recorded, not gated. | Board VM's Rust port and pico-sdk each bring their own second stage, so the two blocks' hashes will differ even when they program the flash identically; what matters is the three registers they leave behind. Hosted engines share Board VM's block. AtomVM's comes from pico-sdk: if its registers differ, pico-sdk's own options for the second stage and its divider are set to match and the row says so; if they cannot be made equal, the row is not printed. |
| Uno R4 | not applicable | code runs from the RA4M1's internal flash with no cache and no external clock; the field is recorded as `n/a` so that its absence elsewhere is an error |

A sweep fails a cell whose readback differs from the Board VM run it will
be compared with, and `compare_interp.py` checks it again.

### Memory

| Board | Lua and Berry (`malloc`) | JerryScript (its own heap) |
| --- | --- | --- |
| ESP32 | the system heap | 64 KiB |
| Pico | a fixed 48 KiB arena handed to newlib-nano's `malloc`, since the bench's Rust port has none; the size wasm3's fixed heap has there | 64 KiB |
| Uno R4 | the Arduino core's heap, which is the RAM left after the bench | 8 KiB attempted |

Each image reports the heap's size and its high-water mark with the board
facts after the trials. AtomVM manages its own process heaps on top of
the platform's allocator on both of its boards.

### Lua 5.4.9

* Build: the core and library files from the tarball's `src/`, without the
  two programs `lua.c` and `luac.c`. Stock flags are `-O2` [S], so there is
  one flag variant. Computed-goto dispatch is on by default under GCC
  (`LUA_USE_JUMPTABLE`) [S].
* Libraries opened: base, coroutine, table, string, math, utf8. `io`,
  `os` and `package` need a filesystem and a process, which no board
  here has, and `debug` is left out with them.
* Two builds: stock `luaconf.h` (64-bit integers, `double`), and `lua32`
  (32-bit integers, `float`), the option `luaconf.h` provides for small
  machines [S]. The option cannot be set from the command line: the
  header says `#define LUA_32BITS 0` with no `#ifndef` around it [S,
  line 125 at 5.4.8]. So the `lua32` build script changes that line to
  `#define LUA_32BITS 1` in its exported copy, by an exact replacement
  that must match once, and records the SHA-256 of the header before and
  after. The stock build uses the tarball's header untouched. This is
  the only engine source line this amendment changes.
* The `lua32` glue contains `_Static_assert(sizeof(lua_Integer) == 4,
  ...)`, and the stock glue asserts 8, so an image of the wrong width
  cannot be built. The host `luac` for each build comes from the same
  exported copy, with the same assert.
* Precompiled form: `luac -s` built on the host from the same pinned
  source with the same `LUA_32BITS` setting. A chunk's header carries
  the sizes of an instruction, an integer and a float and a test value
  of each, and `lundump.c` refuses a mismatch [S]; it does not carry
  pointer or `size_t` width, so a chunk made on the 64-bit host loads on
  a 32-bit board [N].
* Lua does not verify bytecode (`luai_verifycode` is empty [S]). The
  chunks are ours; the README says, as the WebAssembly one does, that
  this harness is not a sandbox.

### Berry v1.1.0

* Build: `src/*.c`, our `be_port.c`, and the constant tables Berry's
  `coc` tool generates before compiling (`BE_USE_PRECOMPILED_OBJECT`,
  on in the default configuration [S]). Stock flags are `-O2` [S].
  `coc` is a Python program in the engine's tree that writes generated
  files; how it is run is in [Sources and builds](#sources-and-builds).
* Configuration: `berry_conf.h` is the embedder's file; Berry ships a
  default one and expects it to be replaced. The stock build uses the
  default byte for byte (its hash is checked): 64-bit integers
  (`BE_INTGER_TYPE 2`), `double`, instruction counting for the
  observability hook on (`BE_USE_PERF_COUNTERS 1`) [S]. No hook is
  installed. Like Lua's header, it defines its settings unconditionally,
  so a `-D` on the command line would not change them.
* Second build, `berry32`: its own `berry_conf.h`, derived from the
  default by two exact replacements that must each match once: 32-bit
  integers and single floats
  (`BE_INTGER_TYPE 0`, `BE_USE_SINGLE_FLOAT 1`), which is how Tasmota
  configures its copy (its `berry_conf.h` selects type 0 or 1, both 32 bits
  on these chips, and single floats [S, Tasmota's repository]). Berry
  applies C's signed operators directly to its integers (`ibinop`,
  `be_vm.c:39` [S]), so a 32-bit product that wraps is undefined behaviour
  in C. This build is compiled with `-fwrapv`, which defines it, and the row
  says so. Its glue contains `_Static_assert(sizeof(bint) == 4, ...)`,
  and the stock glue asserts 8.
* How `-fwrapv` is applied, and how its presence is checked. A
  `#pragma GCC optimize` in the wrappers would leave nothing on any
  recorded command line, so it is not used for this. The flag is a real
  compiler argument for the whole `berry32` image: `compiler.c.extra_flags`
  in the Arduino builds, the equivalent argument in the Pico's
  `build.rs`. That also reaches everything else the build compiles: the
  bench core, the board port and the Arduino core's own C files. The
  hooks and the port's pin and counter functions run inside the effect
  region, so none of that code may change. The build script therefore
  makes two checks and refuses the image if either fails: every Berry
  object's entry in the build's recorded compile commands contains
  `-fwrapv`; and every object the build compiles that is not Berry's or
  its glue has compiled text byte-identical to the same object in the
  stock `berry` image. The list of objects compared is recorded, and an
  object present in one build and missing from the other is a failure.
* Precompiled form: a `.bec` file written by the host `berry -c` from
  the same source and configuration. Its header records whether
  integers and reals are 8 bytes [S], so it must come from a matching
  build. Berry loads bytecode through its file port (`be_fopen`), so the
  port serves the compiled-in array as a read-only file.
* Not built: solidified code (Berry constants generated as C and linked
  into flash). It is a firmware build step, the analogue of MicroPython's
  frozen modules, which BVM21 did not measure either.

### JerryScript v3.0.0

* Build: `jerry-core`'s source files compiled one by one, as its CMake
  build compiles them, with a port file of ours. The single-file
  amalgamation is not used: the `_iram` variant has to move `vm.c`'s
  object alone, and one build shape for every JerryScript row is better
  than two. Profile `es.next`, 64-bit numbers, 16-bit compressed
  pointers, the engine's own heap: all defaults [S].
* Heap: 64 KiB (`JERRY_GLOBAL_HEAP_SIZE`) on the ESP32 and the Pico; the
  default, 512 KiB, exists on no board here. The Uno R4 is attempted at
  8 KiB. The boot chunk reports it.
* Flags: the project's own `MinSizeRel` (`-Os`) is the headline [S], and
  `-O2` is the variant (`_o2`). Upstream's link-time optimisation is on
  by default [S] and is not reproduced in the hosted build; the rows say
  so.
* Forms: source (parsed on the board); a snapshot made on the host by
  `jerry-snapshot` and executed in place from flash, which is what the
  API does unless told to copy; and the same snapshot copied to RAM
  (`JERRY_SNAPSHOT_EXEC_COPY_DATA`) [S]. The last two differ only in
  where the bytecode is, as Espruino's `ram` and `flash` do.
* A snapshot is trusted input and must match the engine's version and
  feature flags [S]. Whether one made on a 64-bit host runs on a 32-bit
  board is [N]. If the board refuses it, the snapshot is made by a
  one-off image of the same engine on the board and read back; the row
  then says where its snapshot came from.

### AtomVM v0.6.6

* ESP32: AtomVM's ESP-IDF project, built with ESP-IDF v5.5.2 (installed;
  MicroPython's build uses it). Upstream suggests v5.4.x for this
  release [D], so building on v5.5.2 is [N]; see
  [owner question 6](#owner-questions).
* Configuration: `sdkconfig.defaults` plus `sdkconfig.release-defaults`,
  which selects `-O2` (`CONFIG_COMPILER_OPTIMIZATION_PERF`) [S]. Added,
  each as one exact line and recorded: CPU 240 MHz; the flash clock and
  read mode Board VM's image reads back; 1,000 Hz tick; main task on
  core 1; log level error; `AVM_DISABLE_SMP=ON`.
* Pico: AtomVM's `rp2040` project with `AVM_DISABLE_SMP=ON`, at the
  pico-sdk it pins, supplied as a verified local copy (see
  [Sources and builds](#sources-and-builds)), 125 MHz, console on USB
  CDC as both it and BVM20's Pico port use [S].
* `pulse` sleeps inside the `sleep_ms` NIF, through the same hook as
  every other row. Idiomatic Erlang would wait in a `receive ... after`,
  which the hook would not see. With one scheduler and one process a
  blocking NIF holds nothing else up; the port's delay sleeps whole
  ticks, as Espruino's does, so the idle task still runs.
* The bench component reuses the ports MicroPython's module uses
  (CCOUNT and `gpio_set_level`; the extended SysTick and `gpio_put`).
* Form: BEAM files compiled on the host by `erlc`, packed by AtomVM's
  own `packbeam` into an `.avm` written to the `main.avm` partition.
  There is no source form: AtomVM has no compiler on the board. v0.6.6
  predates OTP 28 (support arrives in 0.7 [S, its changelog]) and this
  machine has OTP 28, so `erlc` comes from OTP 27.
* The pack holds the workload, the driver and the `bvmbench` stubs only.
  The arithmetic and comparison operators are built into the VM, so no
  standard library is flashed.
* The VM executes BEAM code in place from the memory-mapped partition
  (ESP32) or XIP flash (Pico) [S], so the program, as well as the
  interpreter, is read through the flash cache.

## Exact workload semantics

`mix` keeps a 32-bit state: `state = state * 1664525 + 1013904223 +
level`, then `state ^= state >> 13`, with a logical shift, 256 times from
`0x12345678` with `level` always 1. The final state is **`0x3B14078C`**
[C, the same arithmetic as `oracle.py`]. Read as unsigned, 244 of the 256
states are above 2^27; read as signed 32-bit values, as JavaScript holds
them after `| 0`, 237 fall outside ±(2^27 − 1) [C].

The multiply and add could be done at any width and cut to 32 bits later.
The shift cannot: it brings bits 32 and up back down. So a wider language
must cut to 32 bits before the shift on every iteration.

| Engine | Integers | Faithful form | Is there a shorter "natural" form? |
| --- | --- | --- | --- |
| Lua, stock | 64-bit, wrapping, `>>` logical [S] | `& 0xFFFFFFFF` after the add | no: unmasked gives `0x34246F98` in its low 32 bits [C] |
| Lua, `lua32` | 32-bit, wrapping, `>>` logical | no mask | this is it |
| Berry, stock | 64-bit signed, `>>` arithmetic [S] | `& 0xFFFFFFFF` after the add; the state is then never negative | no: unmasked, the product overflows a signed 64-bit integer, which is undefined in C |
| Berry, `berry32` | 32-bit signed, `>>` arithmetic | no mask on the add (`-fwrapv`); `(state >> 13) & 0x7FFFF` and `(state >> 31) & 1` | no: unmasked shifts give `0x20BEE4C5` [C] |
| JerryScript | doubles; bitwise operators give int32 | Espruino's text: `(state * 1664525 + 1013904223 + level) \| 0`, `>>>` | natural and faithful are the same; `>>` in place of `>>>` gives `0x20BEE4C5` [C] |
| AtomVM v0.6.6 | 64-bit at most; overflow raises an error [S] | `band 16#FFFFFFFF`, `bsr`, `bxor` | no: unmasked raises `overflow` within a few iterations |

**What the masking costs, and whose cost it is.** The mask is what a
programmer in that language must write, so it belongs in the row. What is
reported beside the row, as BVM21 does for MicroPython's big integers, is
the cost of the engine's *number representation*, which a reader could
mistake for interpreter speed:

* **Lua and Berry, stock:** every integer operation is 64-bit on a 32-bit
  CPU. The multiply and the `%` in `toggle` are library calls. The
  32-bit build is the row that isolates this.
* **JerryScript:** an integer is stored in the value word only within
  ±(2^27 − 1) (`ECMA_INTEGER_NUMBER_MAX` [S]). Above that it is a double
  in an 8-byte heap cell, allocated when the value is made and freed
  when it is released (`ecma_free_number` [S]), and the multiply leaves
  the integer path (`vm.c`, `VM_OC_MUL` [S]). None of the three boards has
  double-precision hardware, so those are software floats. The product
  stays below 2^53 [C], so it is exact.
* **AtomVM:** an integer is immediate within 28 bits; above that it is a
  boxed 64-bit term on the process heap [S]. Nearly every `mix` state is
  boxed.

**The width is checked, not trusted.** Every image's boot chunk carries
`int_bits`: 64 or 32 for Lua and Berry, taken from `sizeof` in the glue
that also holds the static assert; `f64` for JerryScript; `i64` for
AtomVM. `sweep_common.py` holds the value each mode must report, and the
sweep and the comparison both refuse a cell that reports another.

For each, the sweep records the heap allocated during one `mix` trial and
how many collections ran, where the engine can report them. The `mix16`
diagnostic ([owner question 5](#owner-questions)) puts a number on it.

### The sources

`toggle` writes pin 2 500 times, high first. `pulse` writes pin 2 high,
sleeps 100 ms, writes it low and sleeps 200 ms, five times, through
`gpio_write` and `sleep_ms`; it has no arithmetic and returns nothing.
Each is written as the language's plain counted loop (in Erlang, a tail
call), and every source is checked in. `mix` in each language:

```lua
-- Lua, stock. The lua32 source is the same without "& 0xFFFFFFFF".
local gpio_open, gpio_read = bvm.gpio_open, bvm.gpio_read
local gpio_write, gpio_close = bvm.gpio_write, bvm.gpio_close
function workload()
  gpio_open(2, 1)
  gpio_open(4, 2)
  local state = 0x12345678
  for _ = 1, 256 do
    local level = gpio_read(4)
    state = (state * 1664525 + 1013904223 + level) & 0xFFFFFFFF
    state = state ~ (state >> 13)
    gpio_write(2, state >> 31)
  end
  gpio_write(2, 0)
  gpio_close(2)
  gpio_close(4)
  return state
end
```

```berry
# Berry, stock. berry32 drops the first mask and adds the two shift masks.
def workload()
  gpio_open(2, 1)
  gpio_open(4, 2)
  var state = 0x12345678
  for i : 0 .. 255
    var level = gpio_read(4)
    state = (state * 1664525 + 1013904223 + level) & 0xFFFFFFFF
    state = state ^ (state >> 13)
    gpio_write(2, state >> 31)
  end
  gpio_write(2, 0)
  gpio_close(2)
  gpio_close(4)
  return state
end
```

```erlang
%% Erlang. A loop is a tail call.
workload() ->
    bvmbench:gpio_open(2, 1),
    bvmbench:gpio_open(4, 2),
    State = mix(256, 16#12345678),
    bvmbench:gpio_write(2, 0),
    bvmbench:gpio_close(2),
    bvmbench:gpio_close(4),
    State.

mix(0, State) -> State;
mix(N, State0) ->
    Level = bvmbench:gpio_read(4),
    State1 = (State0 * 1664525 + 1013904223 + Level) band 16#FFFFFFFF,
    State2 = State1 bxor (State1 bsr 13),
    bvmbench:gpio_write(2, State2 bsr 31),
    mix(N - 1, State2).
```

JerryScript runs the `workload` function of BVM21's Espruino `mix.js` and
`toggle.js`, byte for byte; a test compares the function text. Only the
lines that bind the hooks differ. A second JavaScript source using
`Math.imul`, which Espruino lacks and JerryScript has [S], is run as a
labelled variant, since it is what a JavaScript programmer would reach
for first.

Berry's `for i : 0 .. 255` is the idiomatic loop and calls an iterator
on each pass. `toggle` in Berry counts up and writes `i % 2 == 0`, which
gives the same levels in the same order.

### The check that fails closed

1. **The integer width.** The glue's static assert stops a build of the
   wrong width; the boot chunk's `int_bits` is checked per cell (above).
2. **The binding's range rule.** A workload's result is accepted only if
   it is an integer (in Lua, of integer subtype; in JavaScript, a number
   with no fraction) inside the row's declared range: `0 .. 2^32 − 1` for
   the stock Lua and Berry rows, JerryScript and AtomVM. Outside it, or
   of another type, the trial is faulted. The value is never cut to 32
   bits to make it fit. For the two 32-bit builds the range is
   `−2^31 .. 2^31 − 1`, read as its two's-complement bits. That is every
   value such a build can hold, so there the range rule refuses nothing
   but a wrong type. What protects those rows is rule 1, which makes the
   build what it claims to be, and rules 3 and 4.
3. **Per trial,** as today: the effect sequence and the result equal the
   oracle's, for `mix` the value `u32 0x3B14078C`.
4. **End of run, per workload.** For each mode and each of `toggle`,
   `mix` and `pulse`, `compare_interp.py` computes a digest: SHA-256
   over the workload's name, the trial count, and then for each trial in
   order the status, result kind, result value, effect count and every
   effect's kind, pin and argument, in a fixed binary encoding with
   timestamps left out. It computes the same digest over the board's
   Board VM live run of that workload and over the oracle repeated for
   the same number of trials. All three must be equal, for all three
   workloads, or none of that mode's rows is printed. If the Board VM
   run is missing, a field is missing, a trial is missing or corrupt, a
   trial count differs, or the digests differ, the reason is printed and
   the exit status is 1.
5. **What it was compared with.** The comparison's output records the
   Board VM run it used: its path, the SHA-256 of its `meta.json`, and
   the commit that file names. A table cannot then be read against a
   different Board VM run than the one that admitted it.

**Negative controls on the host,** for every engine before anything is
flashed. Each must be refused:

| Control | Refused because |
| --- | --- |
| stock Lua, `mix` without the mask | out of range (`0x34246F98` if it were cut) |
| stock Berry, `mix` without the mask | refused, for whatever reason: the 64-bit product overflows, which is undefined in C without `-fwrapv`, so no particular value is required of it |
| `berry32`, `mix` without the two shift masks | value `0x20BEE4C5` |
| JavaScript, `mix` with `>>` in place of `>>>` | value `0x20BEE4C5` |
| Erlang, `mix` without `band`, run on AtomVM v0.6.6's own `generic_unix` build | the trial faults with `overflow` |
| the same module run on the host's Erlang/OTP | the state becomes a big integer and the range rule refuses it; this shows `overflow` is AtomVM's behaviour, not Erlang's |
| any 64-bit or JavaScript row: a correct `mix` returning `state + 2^32` | out of range above, with no overflow anywhere on the way |
| any 64-bit or JavaScript row: a correct `mix` returning `-1` | out of range below; the value is not read as `0xFFFFFFFF` |
| the `lua32` glue compiled against the unpatched header; the `berry32` glue against the default configuration | the static assert stops the build |
| a boot chunk reporting a width other than its mode's | the sweep and the comparison refuse the cell (tested with a doctored file) |
| a loop one iteration short | effect count and value differ |
| a workload returning a float; one returning nothing | wrong type; wrong result kind |

**Flashed controls, per engine per board.** Host controls show the
checker can refuse; they do not show that it can refuse *this engine on
this board*, where the binding, the link and the collection are
different code. So each sweep first flashes control images, collects
each as an ordinary cell, and requires the stated refusal of every
trial:

| Control image | Engines | Must show |
| --- | --- | --- |
| `mix` with 255 iterations | all | every trial a mismatch with the oracle |
| `mix` without the mask | stock Lua | every trial faulted by the board's range rule (Lua's 64-bit wrap is defined, so this is safe to run) |
| a correct `mix` returning `state + 2^32` | stock Berry, JerryScript, AtomVM | every trial faulted by the board's range rule |

Stock Berry gets the second form and not the unmasked one because its
unmasked overflow is undefined behaviour, and a control must not depend
on that. On `lua32` and `berry32` no value is out of range, so the range
rule cannot be exercised on the board at all; for those two builds it is
tested on the host only (the wrong-type cases), and the board is covered
by the 255-iteration control and the width assert.

The refusals are written to `meta.json`. A run without those records is
not complete, and `compare_interp.py` refuses it.

A finding for the existing rows: MicroPython's binding uses
`mp_obj_get_int_truncated` and Espruino's uses `jsvGetInteger`, both of
which cut silently. Their sources are masked, so no published number is
affected, but rule 2 should be applied to them too.

## Fairness traps, and what is measured

### Lua

* **Source and `luac` run the same bytecode.** Lua compiles source to the
  same form `luac` writes. With loading outside the timed region the two
  rows should agree; the pair is run to show that, not assumed. What
  differs is `load_cycles`, RAM while loading, and debug information
  (`luac -s` strips it; it is not used on the path timed).
* **Both run from RAM.** Lua copies a chunk into its heap, so neither
  form reads its bytecode through the flash cache. Only the interpreter
  does.
* **Global against local.** A hook reached as a global costs a table
  lookup per call; the sources bind locals, and say so.
* **Collection.** The stock `mix` loop allocates nothing: integers live
  in the value. The collector can still run a step at a call; the sweep
  records the collector's count before and after.

Forms: `lua_source`, `lua_luac`, `lua32_source`, `lua32_luac`; on the
ESP32 also `lua_luac_iram` and `lua32_luac_iram`.

### Berry

* **Source and bytecode,** as for Lua: the same instructions once
  loaded.
* **Instruction counting is on by default** and is paid on every
  instruction. The stock row keeps it; it is named in the row's notes.
* **The `for` iterator** costs a call per pass that a `while` loop would
  not. The idiomatic form is measured and published.
* **`berry32` depends on `-fwrapv`.** Without it the result is whatever
  the compiler made of undefined behaviour. The check above would catch
  a wrong answer, but not a right answer reached by luck, so the flag is
  required and recorded, and the row is labelled.
* **Collection.** Berry collects when its allocated bytes pass a
  threshold [S]. Integers are unboxed, so `mix` should allocate only the
  loop's range and iterator. Recorded per trial.

Forms: `berry_source`, `berry_bytecode`, `berry32_source`,
`berry32_bytecode`; on the ESP32 also `berry_bytecode_iram` and
`berry32_bytecode_iram`.

### JerryScript

* **Snapshot against source** differ in load cost and in where the
  bytecode is: parsed code is in the engine's heap in RAM, a snapshot
  executes from flash unless copied. So three forms, and the flash one
  moves with the flash clock.
* **The same text as Espruino.** Espruino re-reads source on every pass
  and JerryScript compiles once, so the pair shows that difference
  between two JavaScript engines directly. It does not show that
  JavaScript is fast or slow.
* **Heap size sets how often it collects.** 64 KiB is our choice, not
  the project's; it is in the boot chunk.
* **`-Os` is the project's default,** so by the headline rule it is the
  row quoted. The `-O2` rows sit beside it so a reader can see what the
  flag alone is worth, as Espruino's `-O2` row does for its `-Og`.

Forms: `jerry_source`, `jerry_snapshot`, `jerry_snapshot_ram` at `-Os`,
each also with `_o2`; on the ESP32 also `jerry_snapshot_iram`; and the
`Math.imul` source as `jerry_imul_source`.

### AtomVM

* **Two schedulers, one counter per core.** With SMP on, the process can
  move between cores, and CCOUNT and SysTick are per core. SMP is
  disabled, which is not AtomVM's default on these boards, and the row
  says so. On the ESP32 the bench is also moved to core 1, where Board
  VM's runs.
* **`pulse` blocks in a NIF,** which is not how Erlang code waits. It is
  the only way the wait goes through the timed hook.
* **Reductions.** A process is descheduled after 1,024 reductions [S],
  and every call, to a NIF as well as to Erlang, is one [S]. `toggle`
  makes about 1,000 calls and `mix` about 770, so a trial crosses a
  slice boundary about once, at a point that drifts from trial to trial.
  The scheduler pass lands in one gap. It is not removed: it is what
  running on AtomVM costs. The median gap ignores it; cycles per
  iteration includes it; the analysis also reports each trial's largest
  gap so it can be seen.
* **Collection.** Boxed states fill the process heap and it is collected
  as it grows. Recorded per trial.
* **The developer build is `-Og`.** `sdkconfig.defaults` sets no
  optimisation level, so ESP-IDF's default applies. The release
  configuration is used, and the build refuses an image whose
  `sdkconfig` does not say `PERF`.
* **Radios are linked but never started.** The boot chunk reports both
  off, as for Espruino.
* **Version.** v0.6.6 is 18 months old. v0.7.0-beta.0 adds a native-code
  compiler with Xtensa and Cortex-M0+ back ends [D]; see
  [owner question 1](#owner-questions).

Forms: `atomvm_beam`; on the ESP32 also `atomvm_beam_iram`.

### What each row measures, and what it cannot claim

| Row | It measures | It cannot claim |
| --- | --- | --- |
| Lua, stock | PUC Lua 5.4.9 as configured out of the box, hosted in our firmware, running our loop | anything about NodeMCU or eLua, which are other Lua versions with their own flash storage and modules |
| Lua, 32-bit | the same with the integer width a small-device build would pick, which takes one changed line of `luaconf.h` | that 5.4 users in general run this configuration |
| Berry, stock | Berry v1.1.0's default configuration | Tasmota's Berry, which is a later, modified copy in a much larger firmware |
| Berry, 32-bit | v1.1.0 with Tasmota's two number settings | the same; and nothing without `-fwrapv` |
| JerryScript | the engine at its own `-Os` and at `-O2`, without link-time optimisation, with a heap we sized | a product built on it (IoT.js and the like); the project's ESP-IDF target |
| AtomVM | the stable interpreter with one scheduler, running BEAM from flash | AtomVM with SMP; AtomVM 0.7's native code; Elixir specifically (it compiles to the same BEAM, not run here) |
| any `_iram` row | what the interpreter does once its loop is in RAM | how the project ships |
| any Pico or Uno R4 row of JerryScript | our port of it | the project's support for the board |

For all of them: one unit of each board, device-instrumented timing,
three short workloads: two loops and a sequence of waits. No row
measures edit-to-run latency (three engines have no upload path here),
memory in a real program, or behaviour under a workload that allocates
or uses strings or tables. Footprint is
reported as BVM20 defines it, with the note that the hosted images carry
no console, filesystem or REPL.

## Sources and builds

Everything fetched is somebody else's code. These rules follow
`interp/wasm/build_wasm.sh`, and each refusal below has a test.

**Verification fails closed.**

* Each build script holds the full 40-character commit, or the full
  SHA-256, of every input it uses, and exits non-zero on a mismatch. A
  missing checksum is a mismatch.
* A tarball is hashed before it is opened, and extracted into a new,
  empty directory.
* A git source reaches a build only as `git archive <pinned commit>`
  into a new, empty directory, so no untracked or ignored file, hook or
  local configuration in the clone can come along.
* A plain Pico has no radio. If AtomVM's Pico build compiles with only
  `lib/tinyusb` present, the other four submodules (`cyw43-driver`,
  `btstack`, `lwip`, `mbedtls`) are not fetched at all. Whether it does
  is [N] until tried; its `gpiodriver.c` includes a `cyw43` header [S],
  which may or may not be compiled for the non-wireless board. If any
  of the four is needed, the build's error naming it is recorded as the
  reason before it is fetched.
* The one edited file (`luaconf.h` for `lua32`) and the two derived ones
  (`berry32`'s configuration, the Uno R4 pattern BVM21 already uses) are
  made by exact replacements that must each match once, and the result's
  hash is recorded.

**No build reaches the network, and the operating system enforces it.**
Every build, for every engine and host tool, runs inside one wrapper:

```sh
sandbox-exec -p '(version 1)(allow default)(deny network*)' <build>
```

Loopback is allowed only if a build proves it needs it, and then by
name. If the sandbox cannot be set up, the wrapper exits non-zero and
nothing is built. Settings a build tool can ignore are a second layer,
not the control: `FETCHCONTENT_FULLY_DISCONNECTED=ON` for CMake, ESP-IDF's
component manager off, git restricted to local files, the proxy
variables pointed at a closed local port, and `NO_PROXY` unset so no
host is exempted from them. An attempt to fetch then fails the build
instead of quietly succeeding. This holds for all four
engines and their host tools.

**AtomVM's two fetches are replaced by verified local copies.**

* *pico-sdk.* AtomVM v0.6.6's Pico project fetches a fork,
  `github.com/pguyot/pico-sdk`, at a tag [S]. Our script clones it
  itself and refuses unless `HEAD` is
  `1d68df97567bcadb89eaf18d4caead0d45151cb8`. It then checks each
  submodule it uses against the commit that tree records:

  | Submodule | From | Commit |
  | --- | --- | --- |
  | `lib/tinyusb` | `github.com/hathach/tinyusb` | `86c416d4c0fb38432460b3e11b08b9de76941bf5` |
  | `lib/cyw43-driver` | `github.com/pguyot/cyw43-driver` (also a fork) | `027c9c0e0bd6ae2433f36ab55191b84c8fd690c4` |
  | `lib/lwip` | `github.com/lwip-tcpip/lwip` | `239918ccc173cb2c2a62f41a40fd893f57faf1d6` |
  | `lib/mbedtls` | `github.com/Mbed-TLS/mbedtls` | `a77287f8fa6b76f74984121fdafc8563147435c8` |
  | `lib/btstack` | `github.com/bluekitchen/btstack` | `72ef1732c954d938091467961e41f4aa9b976b34` |

  The build is given `-DPICO_SDK_PATH=<the verified copy>`, and after
  configuring, the script reads the path CMake settled on and fails if
  it is any other directory. The fork is used for the AtomVM Pico image
  and nothing else; MicroPython's and Board VM's Pico builds keep the
  SDKs they have.
* *Unity.* The Pico project includes its `tests` directory
  unconditionally, and that fetches the Unity test framework `v2.5.2`
  from `github.com/ThrowTheSwitch/Unity` [S]. It is supplied as a
  verified checkout at `0b899aec14d3a9abb2bf260ac355f0f28630a6a3`
  through `FETCHCONTENT_SOURCE_DIR_UNITY`. The host build passes
  `AVM_BUILD_RUNTIME_ONLY=ON`, which leaves the tests out [S]. No fetch
  was found in the ESP32 project [S]; the network rule above is what
  makes that safe to be wrong about.

**Untrusted trees are kept at arm's length.**

* Each download has its own new, empty directory. Our scripts live
  outside it and are never run from inside it.
* Builds are out of tree, or on the exported copy when the engine's
  build writes into its own tree (Berry's `coc` writes generated
  headers).
* Our Python runs with `-I`. `coc` is the engine's Python and imports
  six sibling modules by bare name, which `-I` would not find. A runner
  of ours checks that the exported `tools/coc` directory holds exactly
  the files the pinned commit lists, appends that one directory to the
  module path after the standard library, and runs it from a fresh
  empty working directory.
* `erlc` is called by absolute path, from a fresh directory holding only
  our `.erl` sources.
* Host tools built from an engine (`luac`, `berry`, `jerry-snapshot`,
  `packbeam`) are given only our own source files as input.

**Publishing.**

* Only the output of `publish_copy.py` is published or committed. Raw
  runs, images and build trees stay out of git.
* `test_publish_copy.py` is extended with each new engine's real chunk
  and boot-line shapes before that engine's first publish. A test takes
  a line's shape, never its values: every MAC address, unique ID,
  serial number, path and host name is replaced with a made-up one
  before the line enters a test file.
* `build.sh`'s path remapping and its refusal of an image that still
  contains the home path apply to hosted images already. The AtomVM
  build scripts apply the same two steps to AtomVM's images.

### As built: the shared scaffolding (N0)

The harness is `code/fixtures/board-vm/esp32-bench`. Where it differs from
the text above, or says something the text left open:

* **The digest's "effects"** are the oracle's event kinds (open, write,
  read, close, sleep). Clock reads are not effects. Each number is four
  little-endian bytes under the tag `BVM21a-digest-v1`.
* **The compared run** is recorded by its directory's name, not its path (a
  path names a person's machine), with the commit in its `meta.json` and the
  SHA-256 of that file and of every raw file. The hashes are taken only of a
  `publish_copy.py` copy, and a comparison of any other directory is refused:
  the hash of an unredacted file, printed beside the redacted copy, would let
  a reader test guesses at what was removed.
* **A run's record assumes nothing.** A missing `status`,
  `dirty_files_at_start`, `commit`, `trials` or (for an interpreter)
  `interpreter` is refused, as are a second boot chunk in a cell and a
  `dispatch_region` other than `iram`, `flash`, `ram`, `mixed` or `none`
  (`none` for Board VM's native builds only). A published comparison has at
  least 30 trials per cell; `--not-for-publication` admits fewer, and an
  unpublished Board VM run, and marks every row.
* **Both runs** must carry the new boot fields. Runs made before N0 have no
  core, controls or placement and are refused, so Board VM's must be run
  again with each comparison.
* **A refused result** is its own trial status, 100. The 32-bit builds'
  range is in `core/bench_result.h`; their glue arrives with their items. The
  bounds are integers cast to double: MicroPython's Uno R4 port compiles
  with `-fsingle-precision-constant`, under which `4294967295.0` is
  4294967296.
* **Controls** run in each engine's first mode, before any cell; a control
  not refused stops the sweep. N0 makes `mix255` and `plus32` for
  MicroPython and Espruino and `mix255` for wasm3 and WAMR; each engine's
  item makes its own.
* **Board VM itself has no flashed control.** The host controls and the
  oracle check of every trial are what admit its run.
* **`boot2`**: the Pico's second-stage SHA-256 is recorded and no longer
  gated; `ssi_baudr`, `ssi_ctrlr0`, `ssi_spi_ctrlr0` and `xip_ctrl` (whether
  the XIP cache is on) are. A Pico comparison with no boot record is refused.
* **Placement** for engines with no single dispatch function: wasm3 records
  `op_ContinueLoopIf` (every loop's back edge; each operation is its own
  function), Espruino `jspeStatement` (it has no bytecode). A linker's veneer
  is not the function.
* **The wrapper** is `nonet.sh`. It always applies its own deny profile and
  never takes an outer sandbox on trust: a probe cannot tell a full denial
  from one that allows an address it did not try (an allow-list proxy's
  port). On macOS 26.7 a sandboxed process can apply a second profile only if
  it is identical to the one in force, so under any other sandbox the wrapper
  refuses. That is observed behaviour, checked by `test_nonet.py`, not a
  documented promise. It then refuses unless every address an inherited
  `*_proxy` variable names, loopback and a documentation address (192.0.2.1)
  fail with "not permitted". Build scripts go through it on every run. So a
  build cannot be run from inside a differently sandboxed tool; run it
  outside. It does not stop a process asking a system service over Mach
  IPC to fetch, and it refuses to run on Linux.
* **Which builds are in place.** MicroPython builds inside its checkout, so
  the checkout must be v1.29.0 with nothing edited or untracked, submodules
  included. Espruino builds a fresh clone and the hosted engines a `git
  archive` export or a hashed tarball, which an untracked file cannot enter.
  Board VM's firmware builds in place from this repository, and the run's
  record lists its uncommitted and untracked files.
* **ESP-IDF's component manager is off except for MicroPython's ESP32
  build**, which cannot build without it (`mdns`, `lan867x`). The network
  rule is the control: a component not already on disk fails the build.
  Those components are pinned by the port's lockfile, not by our script; the
  build record carries the SHA-256 of each component's directory
  (`managed_components`), and a MicroPython ESP32 record without them (the
  board being the one the run's record names, which its cells must agree with) is
  refused.
* **Upload costs.** `espruino-put` always says how many attempts an upload
  took and how many of them a board restart ended. The Espruino sweep records
  both per raw file, `compare_interp.py` prints them and withholds a cell with
  no record, for a control as for a cell. A record that cannot be (no
  attempt, or as many restarts as attempts) counts as none. A cell that took
  more than one attempt is marked on its main-table row and kept. On the Linux
  build, which only the harness test runs, uploads can
  crash the interpreter (an unlocked input buffer filled from a second
  thread, confirmed with sanitizers); the test counts crashes and restarts
  per cell. Why a board restarted during an upload (panic, watchdog or
  brownout) is not recorded yet: issue #24270.
* **Call-region figures** are printed by `compare_interp.py`, with their
  count.
* **Variant modes** (`_iram`, `jerry` `_o2`) are not yet in the sweep's
  table of modes; each engine's item adds them with its builds.

## Downloads

Official sources only, each pinned. Nothing below was downloaded to write
this; pages and release metadata were read.

| # | What | From | Size | Check |
| --- | --- | --- | --- | --- |
| 1 | `lua-5.4.9.tar.gz` | `https://www.lua.org/ftp/` | 373,429 bytes | SHA-256 above |
| 2 | Berry `v1.1.0` | `github.com/berry-lang/berry` | about 2 MB | commit above |
| 3 | JerryScript `v3.0.0` | `github.com/jerryscript-project/jerryscript` | about 21 MB shallow (62 MB full) | commit above |
| 4 | AtomVM `v0.6.6` | `github.com/atomvm/AtomVM` | about 10 MB shallow (15 MB full) | commit above |
| 5 | Erlang/OTP 27.3.4.21 source, `otp_src_27.3.4.21.tar.gz` | the `OTP-27.3.4.21` release of `github.com/erlang/otp` | 101,866,573 bytes | SHA-256 `4bb23047fde3ee05acf6c3285e71aca8a601d01f970a51cc09d92b216423e989`, from the release's `SHA256.txt` |
| 6 | pico-sdk as AtomVM v0.6.6 pins it: tag `v1.5.1+conditional-variables+cyw43-assoc-callback` of `github.com/pguyot/pico-sdk`, with the submodules the build uses | that repository; submodules from the five repositories listed above | about 4 MB, plus about 65 MB for `tinyusb` alone if the build needs no other, or up to about 0.35 GB if it needs all five (GitHub's reported sizes); the fetch is stopped and reported if it passes 0.5 GB | commit `1d68df97567bcadb89eaf18d4caead0d45151cb8` and the five submodule commits above |
| 7 | Unity `v2.5.2`, which AtomVM's Pico project fetches for its tests | `github.com/ThrowTheSwitch/Unity` | about 7 MB | commit `0b899aec14d3a9abb2bf260ac355f0f28630a6a3` |

About 0.15 GB for certain, about 0.5 GB at most. **Nothing planned
exceeds 1 GB.**

OTP 27 is built from source without wx, ODBC or documentation, into a
prefix under the dependency directory; Homebrew's `erlang@27` would bring
wxWidgets with it. CMake, Ninja, the Xtensa and Arm compilers, ESP-IDF
v5.5.2, the Arduino cores and `gperf` are already present.

Three things could add a download, and each stops for the owner first:

* **ESP-IDF v5.4.x**, if AtomVM v0.6.6 will not build unmodified on
  v5.5.2. With the tools its installer fetches this may **exceed 1 GB**.
* **AtomVM `v0.7.0-beta.0`** (about 19 MB) and the pico-sdk tag it pins
  (`v2.1.1+…` of the same fork), if owner question 1 is answered yes. It
  runs on the OTP 28 already installed.
* **A later Berry** (about 2 MB), if owner question 3 asks for it.

## Work breakdown

One item per engine per board. Every item's "done when" includes the
common gate:

* the host test passes every mode and all three workloads against
  `oracle.py`, and refuses every host negative control;
* the images are built with the network denied, from sources verified as
  [Sources and builds](#sources-and-builds) requires, with their hashes
  recorded;
* the sweep's flashed controls were refused, and the sweep is then
  complete: 30 trials per cell, every trial matching, clean tree;
* each image's CPU clock, flash clock, flash read mode (or the Pico's
  three registers), core, integer width and dispatch placement are
  recorded; the clocks, the read mode, the core and the width equal
  what the mode must report and what Board VM's run reports;
* `compare_interp.py` exits 0, with the three per-workload digests equal
  and the Board VM run it used recorded;
* the harness README and BVM21's status table carry the rows.

| Item | What | Done when (beyond the common gate) |
| --- | --- | --- |
| N0 | Shared. **Prerequisite: #24200 has landed, with the read-mode readback.** Hosted-script scaffolding generalised from `interp/wasm`; the binding range rule; `int_bits` and core in the boot chunk; per-workload digests and the compared-run record in `compare_interp.py`; the flashed-control step in `sweep_common.py`; `load_cycles`; trial 1 left out of hosted call regions; placement record on every board; the Pico's flash readback; `bench_core_poll` and `bench_trial_begin`/`_end`; the network-denied build wrapper | the existing wasm3, WAMR, MicroPython and Espruino tests still pass; the digest refuses a doctored run, a wrong trial count and a wrong workload name in tests; a run with no flashed-control record is refused in a test; the range rule is applied to the MicroPython and Espruino bindings; the headline table is in BVM21 with Espruino's `-O2` as a variant row and its core printed; three tests run inside the build wrapper and each must fail to connect: a direct `curl --noproxy '*'` (or a plain socket), a CMake `file(DOWNLOAD)`, and a git fetch over https; the wrapper exits non-zero when the sandbox cannot be set up |
| L-E | Lua on the ESP32 | six modes run; source and `luac` rows' agreement, or lack of it, is stated; the patched header's two hashes are recorded |
| L-P | Lua on the Pico | four modes run on the 48 KiB arena; its high-water mark is recorded |
| L-U | Lua on the Uno R4 | four modes run with the stack check passing, or "does not fit" is recorded with the shortfall |
| B-E | Berry on the ESP32 | six modes run; a `berry32` image is refused when any Berry object's recorded compile command lacks `-fwrapv`, or when any object that is not Berry's or its glue differs in text from the stock image's |
| B-P | Berry on the Pico | four modes run on the 48 KiB arena; its high-water mark is recorded |
| B-U | Berry on the Uno R4 | four modes run on the core's heap, or "does not fit" is recorded |
| J-E | JerryScript on the ESP32 | the eight modes run; where the snapshot was made is recorded |
| J-P | JerryScript on the Pico | the seven non-IRAM modes run, labelled unofficial port |
| J-U | JerryScript on the Uno R4 | the modes run at an 8 KiB heap, or "does not fit" is recorded |
| A-E | AtomVM on the ESP32 | `atomvm_beam` and its IRAM variant run with SMP off, on core 1, in the release configuration; each trial's largest gap is reported as a column, so scheduler passes can be seen |
| A-P | AtomVM on the Pico | `atomvm_beam` runs with SMP off; the configured pico-sdk path is the verified copy; which submodules were needed, and why, is recorded; the three SSI registers equal Board VM's, or the row is withheld |
| A-U | AtomVM on the Uno R4 | no work: the tables print "not supported: no Renesas RA platform" |

Order: N0, then L-E (the simplest, and it proves the scaffolding), B-E,
J-E, A-E, then the Pico items, then the Uno R4 items. The board is held
by one item at a time. Each item is its own branch and pull request.

Optional items, each waiting on its owner question: A7-E and A7-P (AtomVM
0.7 beta: interpreted, ahead-of-time native, compiled on the device);
D16 (the `mix16` diagnostic on every engine, Board VM included).

## Risks

* **Hosting is our integration.** A slow hosted row may be our glue's
  fault. The glue is the same shape for three engines and for the
  WebAssembly runtimes, the per-engine binding is a few lines, and all
  of it is published.
* **`#pragma GCC optimize` is not the command line.** If an engine's row
  moves when its objects are instead compiled with real flags, the
  wrappers are replaced for every hosted engine, wasm3 and WAMR
  included.
* **AtomVM on a newer ESP-IDF, and pico-sdk 1.5.1 under GCC 14,** may
  not build unmodified. The item stops and asks; it does not patch the
  engine quietly.
* **The flash gate depends on #24200.** Until it lands with the read
  mode, no row here can pass its gate, by design. If the ESP32's Board
  VM image turns out to run in a mode AtomVM's ESP-IDF build cannot be
  set to, the AtomVM ESP32 row is withheld and that is reported.
* **The Uno R4 may host none of them.** Then the Uno R4 columns say so,
  and that is a finding about 32 KB boards, not a gap in the run.
* **A reviewer may say the comparison favours an engine by choosing its
  best form, or disfavours it by choosing its worst.** The headline rule
  fixes which row is quoted, every form measured is a row, every source
  is published, and the forms not measured (Berry's solidified code,
  AtomVM 0.7's native code unless the owner asks) are listed with the
  reason.

## Review record

| Round | Reviewer | Result |
| --- | --- | --- |
| 0 | the author, against source | every [S] claim was read at the file named; the constants marked [C] were recomputed twice, once as unsigned 32-bit arithmetic and once as signed with `\| 0`; nothing was built |
| 1 | design review (Fable) | 3 major, 9 minor, 3 nits. Confirmed: the arithmetic, both negative-control constants, every source pin. All findings addressed in this revision, listed below |
| 1 | security review | 3 medium, 2 low. All addressed in [Sources and builds](#sources-and-builds) |
| 2 | design review (Fable) | round 1 closed; the two new constants recomputed as correct; 1 major, 6 minor, all addressed below |
| 2 | security review | 2 low, 1 informational, all addressed below |
| 3 | both | sound; one minor, one nit and one [N] to resolve, all addressed below |

Round 1's findings and where each is answered:

| Finding | Answer |
| --- | --- |
| M1. `-DLUA_32BITS=1` has no effect; Berry's header is the same | decision 11; one recorded line of `luaconf.h` for `lua32`; `berry32` has its own header; static asserts; `int_bits` gated per cell |
| M2. `pulse` was missing | decision 12; all three workloads on every engine; AtomVM sleeps in a NIF; digests and gates are per workload |
| M3. the flash gate rested on unlanded work, and on the clock alone | #24200 is a prerequisite of N0; read mode gated with the clock; the Pico's equivalent defined; not applicable on the Uno R4; "DIO" no longer asserted |
| m1. which row is the headline | [The headline rule](#the-headline-rule), for old and new engines; JerryScript's headline is now `-Os` |
| m2. `jerry_snapshot_iram` could not move one file of an amalgamation | JerryScript is built file by file; the amalgamation is not used |
| m3. loading is inside trial 1's call region | stated; hosted call regions use trials 2 to 30, wasm3 and WAMR included |
| m4. negative controls | one flashed control per engine per board; host controls added for JavaScript `>>`, unmasked Erlang, unmasked stock Berry, and a 32-bit glue on a 64-bit build |
| m5. the range rule is vacuous for 32-bit builds | said so; the width assert, the per-trial oracle check and the digest protect them |
| m6. placement on the Pico | recorded on every board; a column on the ESP32 and the Pico |
| m7. the AtomVM driver | `poll` NIF, shared console, core 1 |
| m8. the digest | includes the workload name and trial count; the compared Board VM run is recorded by path and hash |
| m9. Berry needs an arena too | [Memory](#memory) |
| nits | 237, not 244, for JavaScript's signed states; "every form is a row" narrowed; A-E's largest gap is a column |
| S1. the pico-sdk fork | cloned by our script, `HEAD` and five submodule commits checked, `PICO_SDK_PATH` verified after configuring, used for one image only |
| S2. Unity is fetched by AtomVM's tests | listed with its commit, supplied locally; host tests left out; every build runs with the network denied |
| S3. verification must fail closed | full commits and hashes in the scripts, hash before extract, `git archive` only, each refusal tested |
| S4. untrusted trees | own directories, out-of-tree builds, `-I`, the `coc` runner, `erlc` by absolute path |
| S5. publishing | `publish_copy.py` output only, its test extended first, path remapping applied to AtomVM |

Round 2 closed every round 1 finding, recomputed the two new constants
as correct, and found one major and six minor points; security found two
low and one informational.

| Finding | Answer |
| --- | --- |
| M. the core gate would refuse Espruino's existing row, which pins core 0 in its own source | the core is gated only where it is a configuration line (hosted engines, AtomVM); Espruino's is recorded and printed as a departure; no engine edit |
| m1. "this changes one thing" for published rows was wrong | the four changes are listed under [The headline rule](#the-headline-rule) |
| m2. trial-1 exclusion | changes no published figure; n = 29 stated |
| m3. the Pico's second-stage hash | recorded, not gated; the three SSI registers are the gate |
| m4. how `-fwrapv` is applied and checked | a real compiler argument for the whole image; checked in the recorded compile commands; the bench core's text must be unchanged |
| m5. the flashed control and the range rule | a second flashed control exercises the board's range rule on every engine that has an out-of-range value; `lua32` and `berry32` are host-only for that rule, and say so |
| m6. two host controls | unmasked stock Berry must only be refused, with no constant; unmasked Erlang names AtomVM's `generic_unix` build, with the host OTP case beside it |
| S-low 1. network denial must be enforced by the OS | `sandbox-exec` wrapper that fails closed; settings kept as a second layer; `NO_PROXY` unset; three tests in N0 |
| S-low 2. publish tests | shapes only; every identifying value replaced |
| S-info. radio submodules on a plain Pico | not fetched unless the build proves it needs them; [N] until tried |

One constant left the document in round 2: the value an unmasked stock
Berry `mix` would give if cut, because it rests on undefined behaviour.

Still open for the next reviewer: the [N] items (chunk and snapshot
portability from a 64-bit host; AtomVM v0.6.6 on ESP-IDF v5.5.2; the
build type of AtomVM's Pico release; the ESP32 image's real flash read
mode; which pico-sdk submodules AtomVM's plain-Pico build needs), and
the claim that a NIF cannot call an Erlang function.

Both reviews then found the design sound. Three follow-ups were asked
for and made:

| Follow-up | Answer |
| --- | --- |
| the `-fwrapv` byte-identity check covered only `bench_core.c` | it covers every compiled object that is not Berry's or its glue: the board port and the Arduino core's C files included |
| the range rule's lower bound was untested | a host control returning `-1` on the 64-bit and JavaScript rows |
| MicroPython's core was [N] | read in the local v1.29.0 tree: core 1 on the dual-core build, so no departure, and it is gated |

## Owner questions

Each states the proposal the design is written to. Questions 9 and 10
were decided by the coordinator during review and are listed for your
confirmation or reversal.

1. **AtomVM 0.7 beta.** v0.6.6 is the stable release but has no native
   code. v0.7.0-beta.0 (2026-09-30) compiles BEAM to Xtensa and
   Cortex-M0+ code, ahead of time or on the device, which is AtomVM's
   answer to ejection and to MicroPython's `viper`. Propose: measure
   v0.6.6 first as the AtomVM row, then add the beta's three forms as
   rows labelled "pre-release".
2. **AtomVM's pico-sdk is a maintainer's fork.** v0.6.6 fetches
   `pguyot/pico-sdk`, not Raspberry Pi's, for a patch not yet upstream
   [S]. It is the source AtomVM's own build names, but it is not an
   official Raspberry Pi release, and one of its submodules is a fork
   too. Propose: accept it under the conditions in
   [Sources and builds](#sources-and-builds) (cloned and checked by us,
   every submodule commit checked, used for that one image). If not,
   the Pico row is "not run".
3. **Which Berry.** `v1.1.0` (2022) is the latest tag. The `master`
   branch has moved since (head `9f6fbc97`, 2026-11-11), and Tasmota
   carries its own copy. Propose: `v1.1.0` as the row, for the same
   reason every other engine is a release; add a pinned `master` commit
   as a second row only if you want it.
4. **When an engine does not fit the Uno R4.** Propose: print "does not
   fit" with the shortfall and stop. The alternative is reduced builds
   (JerryScript's `minimal` profile, Lua without its compiler), each a
   further labelled row and further work.
5. **The `mix16` diagnostic.** To show how much of `mix` is the number
   representation, run the same loop shape with every value under 2^27
   (`state = (state * 13 + 7 + level) & 0xFFFF; state ^= state >> 5`) on
   every engine, Board VM and MicroPython included. It needs an oracle
   entry and a Board VM module, and it never enters the comparison
   table. Propose: yes, as item D16 after the ESP32 items. Without it,
   the artefact is reported as allocations only.
6. **If AtomVM v0.6.6 needs ESP-IDF v5.4.x.** That is a download that
   may exceed 1 GB. Propose: ask you when it happens, with the build
   error; not before.
7. **IRAM variants.** Propose: build them for all four on the ESP32, and
   record "not built" where the dispatch object does not fit. The
   cheaper alternative is to state the placement and stop.
8. **Lua 5.5.** 5.5.1 is current; 5.4.9 is the final 5.4. The request
   names 5.4. Propose: 5.4.9 now, and 5.5.1 as a later row if wanted,
   since it reuses everything here.
9. **Patching one line of Lua (decided: yes).** `lua32` cannot be built
   without changing `#define LUA_32BITS 0` in `luaconf.h`. The change is
   one line, made by script, hashed and stated on the row; the stock
   build is untouched. The alternative is to drop the `lua32` rows, and
   with them the only row that separates Lua's interpreter from its
   64-bit integers.
10. **The headline rule (decided).** The row quoted for an engine is the
    project's own release build; other optimisation levels are separate
    rows. It moves JerryScript's headline to `-Os` and keeps Espruino's
    at its stock `-Og`, with `-O2` beside each. The alternative, `-O2`
    everywhere as the headline, compares compilers' settings and not
    what a user downloads. Decided with it: the core is gated only
    where it is a configuration line, so Espruino's row is printed with
    "core 0" and not re-pinned; and the ESP32 rows of MicroPython and
    Espruino are run again at Board VM's flash clock.
11. **One table or two.** On the ESP32 and the Pico some engines run
    their loop from RAM (Board VM, MicroPython, wasm3) and the four new
    ones from flash. Propose: one headline table with a placement
    column, the `_iram` rows directly under their engines, and a
    sentence above it saying the two groups differ. The alternative is
    two tables, which is safer against a careless reading and makes the
    comparison harder to see.

`pulse` raises no question: no engine is excluded from it.
