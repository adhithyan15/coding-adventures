# BVM21a — Four more engines: Lua 5.4, Berry, JerryScript, AtomVM

**Status:** design only (2026-12-28). Nothing here has been built, flashed
or measured. Amends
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

It is written to the harness as issue #24200 leaves it: every image's flash
clock is read back and recorded, `mix` is reported as cycles per loop
iteration beside the median gap, and Espruino has an `-O2` variant.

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
   toolchain, SDK, CPU clock, flash mode and flash clock are then Board
   VM's by construction, on all three boards.
2. **AtomVM is a firmware, so the bench core goes into it,** as it went
   into MicroPython and Espruino: a component with a NIF collection, built
   by AtomVM's own ESP-IDF and Pico projects.
3. **Each engine is compiled at `-O2`. Where its own build uses other
   flags, those are a second, labelled variant.** Only JerryScript differs
   (`-Os`).
4. **Stock placement is the row; IRAM placement is a labelled ESP32-only
   variant.** None of the four puts its interpreter loop in RAM. Board VM,
   MicroPython and wasm3 do.
5. **A source form and a precompiled form are separate rows,** as in
   BVM21. Loading is outside every timed region, and its cost is reported
   as its own figure.
6. **The 32-bit arithmetic is written the way the language requires, and
   the integer width is a build variant where the engine makes it one.**
   Lua and Berry each get a stock 64-bit row and a 32-bit row.
7. **No result is truncated to fit.** A binding accepts a result only if it
   is an integer inside the range its row declares. Anything else is a
   faulted trial.
8. **A row exists only if its run equals Board VM's, digest for digest.**
   See [The check that fails closed](#the-check-that-fails-closed).
9. **A board an engine does not support is reported as not supported, with
   the reason.** A board it supports on paper but does not fit is reported
   as "does not fit", with the shortfall. Neither is worked around
   silently.
10. **Versions are the latest release of each project. Pre-releases and
    unreleased heads are owner questions.**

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
  none to be official. On the Pico, whose bench port has no `malloc`, the
  host glue gives newlib-nano's `malloc` a fixed 48 KiB arena, the size
  wasm3's fixed heap has there.
* **Berry** is C99 with a port file (`default/be_port.c`) the embedder
  rewrites, and a configuration header. Its README claims a core under
  40 KiB and a heap under 4 KiB on a Cortex-M4 [D]. It also ships no board
  port.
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
the core gains a split trial:

```
bench_trial_begin()   clear the trace, read the counter
        ... the Erlang process calls workload() ...
bench_trial_end(r)    read the counter, emit the trial
```

```erlang
run(0) -> bvmbench:done();
run(N) ->
    bvmbench:trial_begin(),
    R = (catch workload()),
    bvmbench:trial_end(R),
    run(N - 1).
```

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
  starts, before its first effect. The glue reads the counter around the
  load and reports `load_cycles` with the board facts after the trials.
* One engine instance serves all 30 trials, so a trial can pay for
  collecting an earlier trial's garbage. That is how a long-running
  script behaves, and it shows as spread between trials.
* Engine sources are compiled through one-line wrappers carrying the
  optimisation level, as the WebAssembly runtimes are. A `#pragma GCC
  optimize` is close to, but not identical to, the command-line flag; the
  build records the flags each object was compiled with.
* On the ESP32 the image is the Arduino core build BVM20 uses
  (`FlashSize=4M,PartitionScheme=default,CPUFreq=240`; ESP-IDF 5.5 under
  it): DIO, 80 MHz flash, 240 MHz CPU, 1,000 Hz tick.

**Placement.** Each build records, from its ELF, the address and section of
the engine's dispatch function (`luaV_execute`, `vm_exec` in `be_vm.c`,
`vm_loop`, `context_execute_loop`), and the same for Board VM's run loop. On
the ESP32 the four engines' loops are in flash, read through the cache,
where Board VM's, MicroPython's and wasm3's are in IRAM. The study of
MicroPython and Espruino found that flash-resident code moved by 1.7x with
the flash clock, so this is stated on every row.

The `_iram` variant (ESP32 only) moves the object file holding the
dispatch function into IRAM and its read-only data into DRAM, without
editing the engine: section renaming on that one object in the hosted
build, a linker fragment in AtomVM's ESP-IDF project. It is labelled "not
how the project ships". If the object does not fit in IRAM the variant is
recorded as not built, with its size.

### Lua 5.4.9

* Build: the core and library files from the tarball's `src/`, without the
  two programs `lua.c` and `luac.c`. Stock flags are `-O2` [S], so there is
  one flag variant. Computed-goto dispatch is on by default under GCC
  (`LUA_USE_JUMPTABLE`) [S].
* Libraries opened: base, coroutine, table, string, math, utf8. `io`,
  `os` and `package` need a filesystem and a process, which no board
  here has, and `debug` is left out with them.
* Two builds: stock `luaconf.h` (64-bit integers, `double`), and
  `-DLUA_32BITS=1` (32-bit integers, `float`), the option `luaconf.h`
  provides for small machines [S].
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
* Configuration: `default/berry_conf.h` unchanged for the stock build:
  64-bit integers (`BE_INTGER_TYPE 2`), `double`, instruction counting
  for the observability hook on (`BE_USE_PERF_COUNTERS 1`) [S]. No hook
  is installed.
* Second build, `berry32`: 32-bit integers and single floats
  (`BE_INTGER_TYPE 0`, `BE_USE_SINGLE_FLOAT 1`), which is how Tasmota
  configures its copy (its `berry_conf.h` selects type 0 or 1, both 32 bits
  on these chips, and single floats [S, Tasmota's repository]). Berry
  applies C's signed operators directly to its integers (`ibinop`,
  `be_vm.c:39` [S]), so a 32-bit product that wraps is undefined behaviour
  in C. This build is compiled with `-fwrapv`, which defines it, and the row
  says so.
* Precompiled form: a `.bec` file written by the host `berry -c` from
  the same source and configuration. Its header records whether
  integers and reals are 8 bytes [S], so it must come from a matching
  build. Berry loads bytecode through its file port (`be_fopen`), so the
  port serves the compiled-in array as a read-only file.
* Not built: solidified code (Berry constants generated as C and linked
  into flash). It is a firmware build step, the analogue of MicroPython's
  frozen modules, which BVM21 did not measure either.

### JerryScript v3.0.0

* Build: `jerry-core` as its own amalgamation (`tools/amalgam.py`), with
  a port file of ours. Profile `es.next`, 64-bit numbers, 16-bit
  compressed pointers, the engine's own heap: all defaults [S].
* Heap: 64 KiB (`JERRY_GLOBAL_HEAP_SIZE`) on the ESP32 and the Pico; the
  default, 512 KiB, exists on no board here. The Uno R4 is attempted at
  8 KiB. The boot chunk reports it.
* Flags: `-O2`, and the project's own `MinSizeRel` (`-Os`) as the second
  variant [S]. Upstream's link-time optimisation is not reproduced in the
  hosted build, and the row says so.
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
  each as one exact line and recorded: CPU 240 MHz; flash DIO at 80 MHz;
  1,000 Hz tick; log level error; `AVM_DISABLE_SMP=ON`.
* Pico: AtomVM's `rp2040` project with `AVM_DISABLE_SMP=ON`, at the
  pico-sdk it pins (see [Downloads](#downloads)), 125 MHz, console on
  USB CDC as both it and BVM20's Pico port use [S].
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
[C, the same arithmetic as `oracle.py`]. 244 of the 256 states are above
2^27 [C].

The multiply and add could be done at any width and cut to 32 bits later.
The shift cannot: it brings bits 32 and up back down. So a wider language
must cut to 32 bits before the shift on every iteration.

| Engine | Integers | Faithful form | Is there a shorter "natural" form? |
| --- | --- | --- | --- |
| Lua, stock | 64-bit, wrapping, `>>` logical [S] | `& 0xFFFFFFFF` after the add | no: unmasked gives `0x34246F98` in its low 32 bits [C] |
| Lua, `LUA_32BITS` | 32-bit, wrapping, `>>` logical | no mask | this is it |
| Berry, stock | 64-bit signed, `>>` arithmetic [S] | `& 0xFFFFFFFF` after the add; the state is then never negative | no |
| Berry, `berry32` | 32-bit signed, `>>` arithmetic | no mask on the add (`-fwrapv`); `(state >> 13) & 0x7FFFF` and `(state >> 31) & 1` | no: unmasked shifts give `0x20BEE4C5` [C] |
| JerryScript | doubles; bitwise operators give int32 | Espruino's text: `(state * 1664525 + 1013904223 + level) \| 0`, `>>>` | natural and faithful are the same |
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

For each, the sweep records the heap allocated during one `mix` trial and
how many collections ran, where the engine can report them. The `mix16`
diagnostic ([owner question 5](#owner-questions)) puts a number on it.

### The sources

`toggle` writes pin 2 500 times, high first. `mix` in each language:

```lua
-- Lua, stock. The LUA_32BITS source is the same without "& 0xFFFFFFFF".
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

1. **The binding's range rule.** A workload's result is accepted only if
   it is an integer (in Lua, of integer subtype; in JavaScript, a number
   with no fraction) inside the row's declared range: `0 .. 2^32 − 1` for
   the stock Lua and Berry rows, JerryScript and AtomVM;
   `−2^31 .. 2^31 − 1`, read as its two's-complement bits, for the two
   32-bit builds. Outside it, or of another type, the trial is faulted.
   The value is never cut to 32 bits to make it fit.
2. **Per trial,** as today: the effect sequence and the result equal the
   oracle's, here `u32 0x3B14078C` for `mix`.
3. **End of run.** `compare_interp.py` computes a run digest: SHA-256
   over, for each workload in a fixed order and each trial in order, the
   status, result kind, result value, effect count and every effect's
   kind, pin and argument, in a fixed binary encoding, with timestamps
   left out. It computes the same digest over the board's Board VM live
   run and over the oracle repeated for 30 trials. All three must be
   equal. If the Board VM run is missing, a field is missing, a trial is
   missing or corrupt, or the digests differ, the row is not printed, the
   reason is, and the exit status is 1.
4. **Negative controls,** run on the host for every engine before
   anything is flashed, each of which must be refused: the unmasked Lua
   source on the stock build (out of range, and `0x34246F98` if cut); the
   `berry32` source without its shift masks (`0x20BEE4C5`); a loop one
   iteration short; a workload that returns a float; one that returns
   nothing.

A finding for the existing rows: MicroPython's binding uses
`mp_obj_get_int_truncated` and Espruino's uses `jsvGetInteger`, both of
which cut silently. Their sources are masked, so no published number is
affected, but rule 1 should be applied to them too.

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
* **`-Os` is the project's default.** Quoting only the `-O2` row would
  flatter it against what a user builds; quoting only `-Os` would repeat
  the Espruino `-Og` trap in reverse. Both are rows.

Forms: `jerry_source`, `jerry_snapshot`, `jerry_snapshot_ram`, each also
with `_os`; on the ESP32 also `jerry_snapshot_iram`; and the `Math.imul`
source as `jerry_imul_source`.

### AtomVM

* **Two schedulers, one counter per core.** With SMP on, the process can
  move between cores, and CCOUNT and SysTick are per core. SMP is
  disabled, which is not AtomVM's default on these boards, and the row
  says so.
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
| Lua, 32-bit | the same with the integer width a small-device build would pick | that 5.4 users in general run this configuration |
| Berry, stock | Berry v1.1.0's default configuration | Tasmota's Berry, which is a later, modified copy in a much larger firmware |
| Berry, 32-bit | v1.1.0 with Tasmota's two number settings | the same; and nothing without `-fwrapv` |
| JerryScript | the engine at `-O2` and at its own `-Os`, with a heap we sized | a product built on it (IoT.js and the like); the project's ESP-IDF target |
| AtomVM | the stable interpreter with one scheduler, running BEAM from flash | AtomVM with SMP; AtomVM 0.7's native code; Elixir specifically (it compiles to the same BEAM, not run here) |
| any `_iram` row | what the interpreter does once its loop is in RAM | how the project ships |
| any Pico or Uno R4 row of JerryScript | our port of it | the project's support for the board |

For all of them: one unit of each board, device-instrumented timing, two
short loops. No row measures edit-to-run latency (three engines have no
upload path here), memory in a real program, or behaviour under a
workload that allocates, uses strings or tables, or waits. Footprint is
reported as BVM20 defines it, with the note that the hosted images carry
no console, filesystem or REPL.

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
| 6 | pico-sdk as AtomVM v0.6.6 pins it: tag `v1.5.1+conditional-variables+cyw43-assoc-callback` of `github.com/pguyot/pico-sdk`, with the submodules the build asks for | that repository; submodules from their own | about 4 MB, plus up to about 0.35 GB if all five submodules are fetched in full (GitHub's reported sizes); the fetch is stopped and reported if it passes 0.5 GB | the tag's ref `1d68df97567bcadb89eaf18d4caead0d45151cb8` and each submodule's commit |

About 0.14 GB for certain, about 0.5 GB at most. **Nothing planned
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
common gate: the host test passes every mode against `oracle.py` and
refuses every negative control; the images are built from clean pinned
sources with their hashes recorded; the sweep is complete (30 trials per
cell, every trial matching, clean tree); the image's flash clock, CPU
clock and dispatch placement are recorded and the first two equal Board
VM's; `compare_interp.py` exits 0 with the run digests equal; the
harness README and BVM21's status table carry the rows.

| Item | What | Done when (beyond the common gate) |
| --- | --- | --- |
| N0 | Shared: hosted-script scaffolding generalised from `interp/wasm`; binding range rule; run digest in `compare_interp.py`; `load_cycles`; placement record; `bench_trial_begin`/`_end` | the existing wasm3, WAMR, MicroPython and Espruino tests still pass; the digest refuses a doctored run in a test; the range rule is applied to the MicroPython and Espruino bindings |
| L-E | Lua on the ESP32 | six modes run; source and `luac` rows' agreement, or lack of it, is stated |
| L-P | Lua on the Pico | four modes run on the 48 KiB arena; its high-water mark is recorded |
| L-U | Lua on the Uno R4 | four modes run with the stack check passing, or "does not fit" is recorded with the shortfall |
| B-E | Berry on the ESP32 | six modes run; the `berry32` images are refused without `-fwrapv` |
| B-P | Berry on the Pico | four modes run |
| B-U | Berry on the Uno R4 | four modes run, or "does not fit" is recorded |
| J-E | JerryScript on the ESP32 | the eight modes run; where the snapshot was made is recorded |
| J-P | JerryScript on the Pico | the seven non-IRAM modes run, labelled unofficial port |
| J-U | JerryScript on the Uno R4 | the modes run at an 8 KiB heap, or "does not fit" is recorded |
| A-E | AtomVM on the ESP32 | `atomvm_beam` and its IRAM variant run with SMP off and the release configuration; scheduler passes are visible in the per-trial largest gap |
| A-P | AtomVM on the Pico | `atomvm_beam` runs with SMP off |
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
* **The Uno R4 may host none of them.** Then the Uno R4 columns say so,
  and that is a finding about 32 KB boards, not a gap in the run.
* **A reviewer may say the comparison favours an engine by choosing its
  best form, or disfavours it by choosing its worst.** Every form is a
  row and every source is published, so the choice is the reader's.

## Review record

| Round | Reviewer | Result |
| --- | --- | --- |
| 0 | the author, against source | every [S] claim was read at the file named; the two constants marked [C] were recomputed twice, once as unsigned 32-bit arithmetic and once as signed with `\| 0`; nothing was built |

Not yet reviewed independently. Open for the first reviewer: the
[N] items (chunk and snapshot portability from a 64-bit host; AtomVM
v0.6.6 on ESP-IDF v5.5.2) and the claim that a NIF cannot call an Erlang
function.

## Owner questions

Each states the proposal the design is written to.

1. **AtomVM 0.7 beta.** v0.6.6 is the stable release but has no native
   code. v0.7.0-beta.0 (2026-09-30) compiles BEAM to Xtensa and
   Cortex-M0+ code, ahead of time or on the device, which is AtomVM's
   answer to ejection and to MicroPython's `viper`. Propose: measure
   v0.6.6 first as the AtomVM row, then add the beta's three forms as
   rows labelled "pre-release".
2. **AtomVM's pico-sdk is a maintainer's fork.** v0.6.6 fetches
   `pguyot/pico-sdk`, not Raspberry Pi's, for a patch not yet upstream
   [S]. It is the source AtomVM's own build names, but it is not an
   official Raspberry Pi release. Propose: accept it, pinned by commit
   and recorded. If not, the Pico row is "not run".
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

