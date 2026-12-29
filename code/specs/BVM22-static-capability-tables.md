# BVM22 — Static capabilities: one feature bit set

**Status:** proposed design, 2026-12-28; owner decisions recorded the same day
(see [Decisions](#decisions)). [Migration](#6-migration) step 2 is implemented,
in `board-vm-ir/src/features.rs`; nothing uses that module until step 3.
[BVM22a](BVM22a-feature-slots-and-images.md) amends how step 3 is built (the
feature list is on an *image* type and is derived from sealed slot types; the
dispatch stays one `match`) and splits it into eight pull requests. Scope: V1. What is left
for later is listed in [Later](#later).
**Changes:** [BVM00](BVM00-board-vm-architecture.md),
[BVM01](BVM01-board-vm-protocol.md), [BVM02](BVM02-board-vm-bytecode-ir.md),
[BVM03](BVM03-board-vm-rust-runtime.md), BVM04h (the session protocol, on
`claude/board-vm-ruby-python`), [BVM06](BVM06-board-target-matrix.md),
[BVM09](BVM09-board-vm-protocol-conformance-corpus.md),
[BVM14](BVM14-board-port-contract-and-qualification.md),
[BVM18](BVM18-board-profiles-and-peripheral-drivers.md) and
[BVM20](BVM20-interactive-to-native-benchmark.md); see
[What each specification changes](#what-each-specification-changes).

## The idea

A board's features do not change while it runs. Whether it has I²C is fixed
when the firmware is built. Today the board instead *describes itself at run
time*: it keeps a table of capability names in flash, sends it on request, and
searches it for every call in every program on every upload and every run.
The Uno R4 WiFi's description is 1,206 bytes and does not fit its own frame.

BVM22 replaces the description with **one feature bit set**: 64 bits, each
saying whether the board has one feature. Bit `n` means the same feature on
every board. The board sends the set in `HELLO_ACK`, 9 bytes. The host knows
which feature each call needs, so before uploading it checks that a program's
features are a subset of the board's. The board makes the same check once per
upload, so a host that skips it gains nothing.

Everything else a host needs about a board (which pins do PWM, pin names,
limits) is hard-coded on the host, keyed by the board id that `HELLO_ACK`
already carries. Nothing about pins goes on the wire.

Nothing has been released, so the old mechanisms are deleted outright, in the
same steps that bring in their replacements. There is no compatibility path.

## What exists today

Checked in the code at this branch's base:

| Where | What it does | Cost |
| --- | --- | --- |
| `board-vm-ir` `CapabilitySet` | 17 `bool`s, one per call family (GPIO, time, PWM, ADC, DAC, I²C, SPI, UART, LED matrix, CAN, RTC, watchdog, storage, TCP, UDP, Wi-Fi, DNS); `supports(id)` maps each call id to its family | Already a presence set, but a struct, not a wire format |
| `board-vm-device` `admit_module` | Decodes every instruction and searches the advertised descriptor list for each call id, then asks the HAL's `CapabilitySet`, then calls `validate` | A second decode pass and a list search per call |
| `board-vm-device` `handle_run` | Runs `admit_module` again before every `RUN`, and at `PROGRAM_END` and `STORE_PROGRAM` | Inside BVM20's call region on every run |
| `board-vm-device` descriptor tables | 27 hand-written `CapabilityDescriptor` tables, one per combination of peripherals | Names in flash; a new table for each new combination |
| `board-vm-ir` `validate` | Stack depth on every path, jump targets, locals, constant pool, and the capability family of every call | One pass over the code |
| `board-vm-runtime` `run_module`, `run_module_slice` | Call `validate` again; `run_admitted_module_slice` compares the HAL's `CapabilitySet` and validates again if it differs | Repeated passes |
| `board-vm-runtime` `call` | A `match` on the capability id with an arm for every capability on every board; the default arm returns `UnsupportedCapability` | Arms for peripherals the board lacks may stay in the image |
| `board-vm-runtime` `push`, `pop` and the decoder | Check every instruction as it executes; `run_code` already runs unvalidated code | Hot path; this is what makes the interpreter memory-safe |
| `CAPS_REPORT` | Every descriptor with its name; the Uno R4 WiFi's 56 entries encode to 1,206 bytes against a 256-byte payload | A report that cannot be sent |
| Board descriptor crates | One struct per pin: a number, several `bool`s, and `label` and `notes` strings. Each HAL finds a pin by searching the list, then matches on the mode | Stays in V1; see [Later](#later) |
| `board-vm-targets` | Host registry; repeats each board's capabilities as hand-written name lists | A second copy that can drift |

None of `board-vm-ir`, `board-vm-runtime` or `board-vm-device` contains
`unsafe` code.

## Decisions

| # | Question | Decision |
| --- | --- | --- |
| 1 | What a board says about itself | One feature bit set from one global registry. A bit is presence only: no counts, pin numbers or parameters |
| 2 | Where it goes | In `HELLO_ACK`, after the board id: a length byte and 8 bytes. No query message, no names, no digest |
| 3 | The check | Every call id needs exactly one feature bit. The host admits a program only if the bits its calls need are a subset of the board's. The board's validator tests the same bit once per upload |
| 4 | Everything else about a board | Hard-coded host tables keyed by board id: pins and their modes, buses, labels, boot-strap and reserved pins, limits. The HAL keeps its own run-time pin check |
| 5 | Typed pins | The host proves constant pin arguments against its table and refuses computed ones unless a live session opts in; storing and ejecting never accept the opt-in |
| 6 | What leaves the board | Capability names, descriptor tables, `CAPS_QUERY` / `CAPS_REPORT`, the list search, the separate admission scan, admission before every `RUN`, the runtime's repeated validation, `CapabilitySet`. **Structural validation stays**, once per upload |
| 7 | Eject | Every eject form runs the host's admission against the image's feature set and requires proven pins |
| 8 | Migration | Seven steps, each one pull request, measurement first and last; old code is deleted in the step that replaces it |

**Owner decisions, 2026-12-28:**

1. The board keeps one structural validation pass per upload and tests the
   feature bit there.
2. Nothing is shipped, so there is no compatibility mechanism of any kind:
   no legacy host path, no transition period, no board that sends both
   forms. Hosts and boards change together. From the first release on, an
   upgrade path is required ([After the first release](#after-the-first-release)).
3. Computed pins are refused by default. A live session may opt in
   explicitly; shipping never may, and storing a program on the board counts
   as shipping.
4. An ejected-only board is identified by the host's tables alone. There is
   no identity stub firmware.
5. Capabilities are a bit set that all boards sign on to, each bit the
   presence or absence of one feature, not a description of several
   kilobytes.
6. In V1 capabilities are fixed when the firmware is built and checked when a
   session starts. Run-time tuning is later.

## 1. The feature registry

### One table

The registry below is the only list of features. In the repository it is one
source file, `board-vm-ir/src/features.rs`, beside the call ids, because the
validator needs both. Every other crate, host and codec takes its bit numbers
from that file (other languages from a table exported from it).

Rules:

- Bit `n` means the same feature on every board, in every release.
- The registry is append-only. A bit is never reused and never renamed.
- A retired bit stays in the table, marked retired, and no board sets it.
- A test compares the table with a checked-in snapshot of `(bit, name)`
  pairs and fails if any pair changes or disappears.

| Bit | Name | Set when the board |
| ---: | --- | --- |
| 0 | `live_vm` | accepts uploads and runs them (`PROGRAM_BEGIN` … `RUN`); was feature id `0x7001 program.ram_exec` |
| 1 | `stored_programs` | stores programs and runs them (`STORE_PROGRAM`, `RUN_STORED`, boot autorun); was `0x7002 program.store` |
| 2 | `pipelining` | accepts more than one request in flight; was `0x7003 transport.pipelining`. Control requests during a run are not pipelining (BVM27 2.4): every live board serves one `STOP`, `RESET_VM`, `PING`, `HELLO`, `RUN_STATUS` or `BOOTLOADER_REBOOT` while a `RUN` is in flight, with this bit clear |
| 3 | `gpio` | runs digital GPIO |
| 4 | `time` | runs sleep and the millisecond clock |
| 5 | `pwm` | runs PWM output |
| 6 | `adc` | runs analog input |
| 7 | `dac` | runs analog output |
| 8 | `i2c` | runs I²C |
| 9 | `spi` | runs SPI |
| 10 | `uart` | runs a program-owned UART |
| 11 | `can` | runs CAN |
| 12 | `rtc` | runs the real-time clock |
| 13 | `watchdog` | runs the watchdog |
| 14 | `storage` | runs nonvolatile data storage (`storage.*`) |
| 15 | `led_matrix` | runs the LED matrix |
| 16 | `wifi` | runs Wi-Fi association |
| 17 | `tcp` | runs TCP sockets |
| 18 | `udp` | runs UDP sockets |
| 19 | `dns` | runs DNS resolution |
| 20 | `pin_interrupts` | runs pin interrupts. No call or HAL trait exists yet, so `features!` has no name for it and no board can set it |
| 21 | `background_runs` | advances a run while no request is in flight (BVM27 2.7). Generated from the port's `PORT_LIMITS.background_runs`, the same constant the device tests before it refuses a `RUN` with `background_run` set, so the bit and the refusal cannot disagree |
| 22 | `held_resources` | has session-held resources (BVM26): a resource class that outlives the program that opened it. **Reserved**: the feature is pending the owner's approval, its encoding is not specified, and no board sets the bit. See below |
| 23 | `link_loss_release` | releases its outputs on its own when the link goes quiet (BVM26, open question 8). **Reserved**: not specified, and no board sets the bit. See below |
| 24–63 | — | free |

Bit 0 clear means an ejected-only board: it runs only code ejected for it,
and a host refuses a live session. That is the 2 KB case.

Three rules among bits are checked when the firmware is built
([Section 2](#a-board-advertises-only-what-its-hal-runs)):

- `stored_programs` requires `live_vm`, because a program reaches a slot
  only through an upload.
- `dns` requires `udp`, because the `dns.exchange_udp*` calls use a UDP
  socket.
- `watchdog` together with `stored_programs` requires the port's
  watchdog-latch flag ([The watchdog](#run-time-faults-and-release)).

BVM27 adds two more, checked the same way:

- `stored_programs` with boot autorun requires `background_runs`: an
  autorun program is a run with no request in flight.
- A port whose image owns a watchdog for its own halt (BVM27 4.5,
  `image_watchdog_ms > 0` in its `PORT_LIMITS`) sets `watchdog` only if the
  program's watchdog uses a **different timer**. One timer cannot serve
  both: the image's is refreshed by the firmware loop to catch a locked-up
  core, the program's is kicked by the program to catch a hung program. The
  Uno R4's image owns the IWDT, so that port does not set bit 13 in V1; the
  program feature there would use the chip's ordinary WDT.

**Bits 22 and 23 are BVM26's, and both wait on the owner.** They are
entered here so that the numbers are taken once; `features!` has no name
for either until its feature is specified, so no board can set them.

- `held_resources` says a board has BVM26's proposal (a): a resource class
  that survives a change of program and a reset-flagged `RUN`. Only `STOP`,
  `RESET_VM`, a new session (`HELLO`) or a fault releases it, so a failed
  sensor read still turns outputs off. The encoding belongs to a BVM22 and
  BVM03 change that has not been written.
- BVM27 moved the release an upload makes from `PROGRAM_BEGIN` to the
  commit at `PROGRAM_END` (the release table below), so the rule reads, in
  BVM26 as here: a held resource survives a **commit**. When (a) is approved it
  changes that one row of the release table and nothing else of BVM27.
- Two points of (a) are not settled by either document and are decided with
  it: whether `HELLO` releases held resources when no run is in flight
  (BVM26 says a new session releases them; under BVM27 a `HELLO` ends and
  releases a foreground run only, and a background run continues through
  it), and what holds a resource on a board with several program slots.
- `link_loss_release` is a precondition for approving (a) with any actuator
  that can cause harm (a motor, heater, valve, relay or lock). Until a
  board has it, link loss leaves outputs held, with or without (a), and
  BVM26 refuses a `load="power"` actuator.

### Which bit each call needs

Every call id with a constant in `board-vm-ir` needs exactly one bit. This
table is the `CapabilitySet::supports` mapping of today's code, with one
change: today the three `dns.exchange_udp*` calls need both DNS and UDP; here
they need `dns`, and `dns` requires `udp`.

| Call ids | Calls | Bit |
| --- | --- | ---: |
| `0x01`–`0x04` | `gpio.open`, `gpio.write`, `gpio.read`, `gpio.close` | 3 |
| `0x10`, `0x11` | `time.sleep_ms`, `time.now_ms` | 4 |
| `0x20` | `pwm.write` | 5 |
| `0x21` | `adc.read` | 6 |
| `0x22` | `dac.write_u12` | 7 |
| `0x23`–`0x28` | `i2c.open`, `i2c.write_u8`, `i2c.read_u8`, `i2c.write`, `i2c.read`, `i2c.transfer` | 8 |
| `0x29`, `0x2A` | `spi.open`, `spi.transfer` | 9 |
| `0x2B`–`0x2D` | `uart.open`, `uart.write`, `uart.read` | 10 |
| `0x31`–`0x33` | `can.open`, `can.write`, `can.read` | 11 |
| `0x34`, `0x35` | `rtc.now`, `rtc.set` | 12 |
| `0x36`, `0x37` | `watchdog.configure`, `watchdog.kick` | 13 |
| `0x38`, `0x39`, `0x51` | `storage.write`, `storage.read`, `storage.size` | 14 |
| `0x30` | `led_matrix.frame` | 15 |
| `0x42`–`0x44` | `network.wifi_associate`, `network.wifi_disconnect`, `network.wifi_status` | 16 |
| `0x3A`–`0x3D`, `0x46`, `0x49` | `network.tcp_open`, `_write`, `_read`, `_close`, `_connected`, `_available` | 17 |
| `0x3E`–`0x41`, `0x47`, `0x4C`, `0x4D` | `network.udp_open`, `_write`, `_read`, `_close`, `_available`, `_write_bytes`, `_read_bytes` | 18 |
| `0x45`, `0x48`, `0x4A`, `0x4B`, `0x4E`–`0x50` | `network.dns_resolve`, `_set_server`, `_query`, `_response_ipv4`, `_exchange_udp`, `_exchange_udp_retry`, `_exchange_udp_fallback` | 19 |

Every other id needs no bit and is refused on every board, as today. That
includes `0x70 program.emit_event` and `0x71 program.log_u16`, which BVM02
lists and the code does not define: each gets a bit when it gets code.

A test requires every `CAP_*` constant to appear in exactly one row, and
every row's bit to be in the registry. A new call is added with its row in
the same change.

### Encoding

In `HELLO_ACK`, BVM01's encoding:

```text
feature_words: u8            # n; the set is 8·n bytes
feature_bytes: u8[8 · n]
```

Bit `k` of the set is bit `k mod 8` (least significant first) of
`feature_bytes[k div 8]`. The same bytes read as `n` little-endian `u64`
words put bit `k` at bit `k mod 64` of word `k div 64`. Example: a board with
a live VM, GPIO and time sets bits 0, 3 and 4, and sends
`01 19 00 00 00 00 00 00 00`.

| Case | Meaning |
| --- | --- |
| `n = 1` | Every V1 board sends this |
| `n > 1` | A later board with more features. A host reads the bits it knows and treats every other bit as a feature it does not use |
| `n = 0` | No features. The host refuses a live session |
| The payload does not end exactly after `max_frame_payload` | Malformed `HELLO_ACK`; the handshake fails |

A bit beyond the set, or beyond what the host knows, is absent as far as that
host is concerned. A host never refuses a board for setting a bit it does not
know, and never admits a call because of one.

## 2. The board

### The trust model

Bytecode arrives over a wire from any program that can open the port.

| Party | Trusted for | Not trusted for |
| --- | --- | --- |
| Board firmware (runtime, device, HAL) | Memory safety, bounded execution, refusing what it does not offer, never driving a pin its HAL refuses | — |
| Our host library | Good diagnostics, catching mistakes before upload | Nothing the board's safety rests on |
| Any other host, buggy or hostile | Nothing | Everything; it may send any bytes |
| The wire | Nothing beyond CRC-checked framing | Order, delivery, content |
| The host tables | Describing the board that a board id names | Being current; the board's own checks stand |
| The board's reported feature set | Telling the host what to offer | Authentication |

One consequence decides most of this section. A hostile host needs no invalid
program: every pin the board offers is already its to toggle with a valid one.
Upload-time checks therefore defend against *mistakes*, and against a wrong
program causing effects before it stops. Memory safety is defended elsewhere,
by the interpreter checking each instruction as it executes, and that does
not move.

### A board advertises only what its HAL runs

> **Amended by [BVM22a](BVM22a-feature-slots-and-images.md).** The intent of
> this section stands: one statement per feature, from which the bit, the
> validator's test and the dispatch all follow, and which cannot be stated
> falsely. The mechanism below (a macro on the HAL type that sets the bit and
> emits the arms, sealed by the macro) is replaced by BVM22a's: `features!`
> declares an image type whose slots are checked by the compiler, the set is
> computed from the slots, and the runtime's one `match` takes a witness in
> every arm. Where the two differ, BVM22a is the design.

Each HAL feature is a trait of its own (`GpioHal`, `I2cHal`, …) with no
default bodies. A port invokes one macro on its concrete HAL type:
`features!(UnoR4Hal: live_vm, gpio, time)`. For each name it lists, the macro

- sets the bit in `UnoR4Hal::FEATURES`;
- emits the dispatch arms for that feature's calls, and the release arms
  `release_all` uses for it (`pwm_release`, `dac_release`,
  `led_matrix_release`, `gpio_close`, `i2c_close`, `spi_close`, `uart_close`,
  `can_close`, `network_tcp_close`, `network_udp_close`, the last also for a
  pending DNS socket), calling that trait's methods on the concrete type, so the
  trait must be implemented or the image does not compile. Every other use
  the runtime makes of a feature trait is generated the same way, from the
  same list. A listed feature always gets its release arm; there are no
  default or no-op release methods;
- for `live_vm`, `stored_programs` and `pipelining`, requires the device
  type's upload, slot and pipelining handlers.

The macro knows only the names of features that have a HAL trait; naming
any other (today `pin_interrupts`) does not compile.

The runtime is generic over the macro's output, not over the feature traits:
it calls the generated `dispatch` and release arms, and never needs
`H: I2cHal`. A port
therefore gains nothing by implementing a trait it does not list: no arm
calls it, and the symbol check (P8) finds no code for it. What the compiler
cannot see is a listed trait whose methods are stubs that always fail. Port
qualification catches that (BVM14): for every set bit, each of the feature's
operations must succeed on a pin or bus the board's pin table allows.

A `FeatureSet` is built from `FeatureSet::EMPTY` (also its `Default`) with
`with(Feature)`; the constructor from raw bits is hidden from the
documentation and exists for the host codec. Neither is a guard. The real guard is the device and runtime
types: they assert the rules among bits of section 1
(`FeatureSet::first_broken_rule`, their one definition in code) in a constant evaluated
when they are instantiated for a HAL, so an image whose set breaks a rule
does not build however the set was made. The same check refuses any set
with a reserved bit or with a bit the registry does not name (24 to 63
today): firmware must not claim a bit before it has a meaning. A host does
the opposite with a board's set and ignores such bits.

This replaces today's `BoardHal::capabilities()` and the 45 error-returning
default methods BVM14 inventories. It is the compile-time form of the rule
that a board advertises what its HAL runs.

### Leaves the board

All of these are deleted, not kept behind a switch.

| Removed | Why it can go |
| --- | --- |
| Capability names, `CapabilityDescriptor` and every descriptor table | Names are for people; a bit says the same thing, and the names live on the host |
| `CAPS_QUERY` handling and the `CAPS_REPORT` encoder | The set rides in `HELLO_ACK` |
| `CapabilitySet` and `BoardHal::capabilities()` | Replaced by the `FEATURES` constant and the `dispatch` function that `features!` generates for the HAL type |
| The advertised-list search in `admit_module` | `FEATURES` *is* what the product offers. "Advertised" and "supported" were two lists because one was a run-time value; with one constant there is nothing to intersect |
| `admit_module`'s own decode pass | `validate` already decodes every instruction |
| Admission before every `RUN` | It existed because the HAL's abilities could change after upload. A constant cannot. One validation covers every run, provided the bytes that run are the bytes that were validated: `PROGRAM_BEGIN` and any failed `PROGRAM_END` leave no runnable program, and a chunk after `PROGRAM_END` is refused (P9) |
| `validate` inside `run_module`, `run_module_slice` and the re-validation in `run_admitted_module_slice` | The device validates once; the runtime executes |
| Dispatch arms for features the image does not have | See below |

### Stays on the board

| Kept | Why |
| --- | --- |
| The interpreter's own checks on every instruction (decode bounds, stack bounds, types, handles, budget) | Memory safety and bounded execution must not depend on a check made elsewhere |
| The dispatch default arm | Free, and it makes "fails by construction" literal |
| The HAL's existing pin check, at the call | A computed pin cannot be checked anywhere else |
| Structural validation, one pass at `PROGRAM_END` and `STORE_PROGRAM` | See below |

**Features by construction.** A handler whose feature bit is clear is not in
the image, and its message gets `UnsupportedMessage`: `STORE_PROGRAM` and
`RUN_STORED` without `stored_programs`, `PROGRAM_BEGIN` without `live_vm`.

**Dispatch by construction.** The arms of `dispatch` are generated by
`features!` for the listed features only. An absent feature has no arm and
none of its HAL code is reached, so the linker removes it; a present one
costs nothing extra at run time. A program that calls I²C on a board without I²C reaches the default
arm because no I²C code exists in the image. The hot loop gains no check.

**The HAL checks every pin and bus.** Every call that takes a pin or a bus,
on every port, checks pin, mode or bus before touching hardware. That
includes `pwm.write`, `adc.read` and `dac.write_u12`, which take a pin
without opening it, and every bus open. A reserved pin is refused by all of
them. The errors are today's (`InvalidPin`, `UnsupportedMode`); the literal
oracle rows of BVM14 (`gpio_open(6, Input)` and the rest) are unchanged.

This check is the only defence against a hostile host, and against a host
that resolved the wrong board id. The board therefore carries its own pin
facts: every check reads the pin table and bus list in the board's
descriptor crate, a compile-time constant, the same one the host tables are
built from. Today the Uno R4's `normalize_*` helpers read that crate's pin
list for PWM, ADC and DAC, but its GPIO modes are decided inside the backend
and its buses come from a `TargetDescriptor` passed at run time; step 1 makes
them read the shared constant. A token coming back from the runtime is narrowed
with a checked conversion before the check; one that does not fit is
`InvalidPin` (BVM14 records that three adapters narrow with `as u16` today).
The HAL must not substitute another pin or mode for one it refuses.

**As built in step 1.** The ESP32, Pico, Uno R4 and Arduino adapters read
only their crate's constants: none keeps a run-time descriptor for its
checks (the Arduino board keeps the index of a constant it was built from,
and refuses a descriptor that is not one), and every token is narrowed
exactly. The Uno R4 board issues bus tokens itself (the bus number); its
backend's opens return no token, so no `token & 0xff` decoding is left.
One exception, recorded here:

- The BVM20 bench HAL (`fixtures/board-vm/esp32-bench/firmware`) checks the
  descriptor crate's table at `gpio_open` only. `gpio_write`, `gpio_read`
  and `gpio_close` take the token `gpio_open` returned and are not
  re-checked against the table, because that would add work to the toggle
  path whose cycle counts BVM20 publishes. Its hooks still refuse any pin but
  2 and 4. The exception covers the pin checks only: its release is not
  excepted. The bench core's close hook returns the pin to an undriven
  input on all three bench boards, and its fault-stop hook closes both
  bench pins.

(The Pico W once shared the Pico's table, which offered its wireless lines
in every mode; it now has its own, under "Transport pins have no mode".)

### Structural validation stays

The validator stays in every live image and runs once per upload. It is not a
per-board build option, because:

1. To track stack depth it reads every call id anyway; looking up the call's
   bit and testing it costs a few instructions and no RAM.
2. It stops a wrong program (a stack error on one path, a call the board
   lacks) before its first hardware effect. The interpreter would stop it
   safely, but only after pins had been driven.
3. Its cost is one pass, once. What made admission expensive was repetition
   (per run, and twice per upload) and names. Both go.
4. A build option would double what must be verified: every property in
   section 5 would need to hold with and without it.
5. It keeps a later speed-up possible. Under the preconditions in "Run entry
   state" below, a module the board itself validated cannot overflow or
   underflow the stack, so the interpreter could skip its run-time depth
   checks. That is a separate change with its own measurements, not part of
   BVM22, which keeps every run-time check; it would be impossible if
   validation lived only on the host.

A refused upload stays `InvalidBytecode` (`0x0201`) with the offset of the
refused instruction. No new protocol error codes.

### Run entry state

`validate` assumes a run begins with an operand stack of depth 0, or 1 for a
module with `FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES`. The runtime does not
enforce that today: a fresh run clears the locals but not the stack (only
`reset_vm` does), so a `RUN` without `RUN_FLAG_RESET_VM_BEFORE_RUN` after a
run that left values starts deeper than validated, and a flagged module run
on an empty stack starts shallower. The interpreter's own checks catch the
resulting overflow or underflow, so this is not a memory-safety hole, but the
validator's guarantee is false until it is fixed.

**Rule.** A new run (one that does not resume the board's own cursor) starts
only if the operand stack's depth equals the module's validated entry depth.
Otherwise the board refuses the `RUN` with `InvalidProgram` before executing
anything. A refused `RUN` changes no state, with two exceptions, both made
before the check and neither undone by the refusal: if it discarded a paused
background run, that run was released first (see the release table) and
stays released; and a reset-flagged `RUN` has already released everything
and reset the VM, as its flag asks, so it is refused on the empty stack the
reset left (which is how a flagged module's reset-flagged `RUN` is refused).
The host recovers with `RESET_VM` or the reset flag. The board does not clear the stack on its own: that would
silently drop the handle a flagged module was written to receive.

This is a fix to current code, independent of the feature set, and is
migration step 1.

**Found while implementing step 1: a flagged module never starts on a live
device.** An upload releases everything and empties the stack (in step 1's
code at `PROGRAM_BEGIN`; under BVM27 at the commit, see the release table),
so after an upload the stack is at depth 0. A module flagged
`FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES` needs depth 1, which only an
earlier run of the same loaded module could leave, and that run would itself
have needed depth 1. So the device refuses every `RUN` of a flagged module
with `InvalidProgram`. Before the rule it ran on an empty stack and underflowed
where it used the handle it was promised, so nothing that worked is lost. The
flag is still meaningful to a `Runtime` used directly (an embedded image, a
test) that runs two modules in turn. Giving a live session a way to hand a
handle across an upload is a protocol change, and is left to a later
specification.

BVM27 1.9 turns the refusal at every `RUN` into one refusal at upload: a
live device refuses a flagged module at `PROGRAM_END` with `InvalidProgram`,
"persistent handles are not supported on a live device", and the host's
`admit` refuses it before upload under both policies.

An image with no host (the Uno R4 firmware's embedded and ejected programs,
the BVM20 bench's embedded mode) starts every run released, at depth 0, so a
flagged module could never start there either. Such an image refuses a
flagged module when it checks the module (at build or boot), with its own
typed error (`PersistentHandlesUnsupported` in the Uno R4 firmware), rather
than at every run.

**A resumed run refused before it starts.** `run_module_slice` validates
the module on every slice, resumes included. A new run that fails
validation never started, and its refusal changes nothing. A *resumed* run
that fails it (the board's capabilities changed under a paused background
run, or a different module was passed in with the cursor) is over: it can
never run on, so nothing owns what it holds. It is released like a fault and
its cursor discarded, and the error is the validation failure, or
`CleanupFailed` if the release fails. This holds for any user of the
`Runtime`, not only the device.

**Preconditions for ever removing the run-time stack depth checks.** All of
them, each with its own test, and with array accesses still bounds-checked or
proven in bounds:

1. the module passed the board's own `validate` with the same `max_stack` and
   the same feature set the interpreter runs under;
2. the run starts at offset 0 with exactly the validated entry depth (the
   rule above);
3. a resumed run continues only from a cursor the board itself saved, for the
   same module, with the stack untouched in between;
4. the program bytes have not changed since validation (P9);
5. the validator and the interpreter take every instruction's stack effect
   from one shared table, so they cannot disagree.

### Run-time faults and release

Today a run-time fault in `handle_run` or `run_background_slice` is returned
to the host with no cleanup, and the cleanup that `RESET_VM` and `STOP` do
perform is incomplete:

| Resource | How a program takes it | Released today |
| --- | --- | --- |
| GPIO pin | `gpio.open`, a handle | `gpio_close`, which is a no-op on the ESP32, Pico and Uno R4 adapters (BVM14) |
| PWM or DAC output | `pwm.write`, `dac.write_u12`, on a pin number with no handle | Never. Nothing records the pin, so the output keeps driving through a fault, `STOP` and `RESET_VM` |
| I²C, SPI, UART, CAN controller | `*.open`, a handle | The handle slot is freed; `BoardHal` has no close for them, so the hardware is not touched |
| LED matrix | `led_matrix.frame`, no handle | Never |
| Watchdog | `watchdog.configure`, no handle; on some chips it cannot be disarmed | Never. It is not a pin and `release_all` does not try; see "The watchdog" below |
| TCP, UDP socket | `network.*.open`, a handle; plus the pending DNS socket, which is not a handle | `network_tcp_close`, `network_udp_close` |

**The safe state** of a pin is undriven: high impedance, no pull, peripheral
function detached. There is no per-pin exception. A pin that must be held at
a level for the board to be safe (an enable line, say) is listed with no mode
(reserved) in the board's pin table, so the HAL refuses to open it and no
program can take it. Port qualification (BVM14) checks the released state of
every pin a port lets a program drive.

**Transport pins have no mode.** The pins that carry the live image's host
link are reserved the same way: a program that drove them would cut the
host off, and the fault-stop hook, which undrives only pins with a mode,
must leave them alone. On the ESP32 DevKit V1 that is GPIO1 and GPIO3
(UART0, the USB bridge); on the classic AVR Arduinos (Uno R3, classic Nano,
Pro Mini, Mega 2560), D0 and D1 (the USB bridge). Lines owned by something
else on the board are reserved for the same reason: the Pico W's GPIO23 to
GPIO25 go to the wireless chip, so the Pico W has its own table (the Pico's,
with those three reserved; on a Pico, GPIO25 is the LED and keeps its
modes). The Uno R4 and the Pico use native USB, on no header pin. A
`gpio_close` of a reserved pin is `Ok` and touches nothing: it was never
opened, and touching it would disturb what owns it.

**What the runtime records.** Besides the handle table and the pending DNS
socket:

- a bitmap with one bit per pin, set *before* the runtime calls the HAL for
  `pwm.write` or `dac.write_u12`. An adapter may attach or start driving a
  pin and then return an error, so success is the wrong moment to record;
  releasing a pin that was never driven is harmless. The bitmap is sized by
  `PIN_COUNT`, a constant in the board's descriptor crate (highest pin
  number + 1, at most 256 by a compile-time assertion): 5 bytes on the ESP32,
  4 on the Pico, 3 on the Uno R4. A pin at or beyond `PIN_COUNT` is refused
  with `InvalidPin` before the HAL is called;
- one flag, set before the runtime calls the HAL for `led_matrix.frame`.

**What the HAL adds.** `pwm_release(pin)`, `dac_release(pin)`,
`led_matrix_release()` (blank the matrix and undrive its pins), and
`i2c_close`, `spi_close`, `uart_close` and `can_close` taking the adapter
token. Each returns the pins involved to the safe state. `gpio_close` must do
the same; a no-op is no longer conforming. Each belongs to its feature's HAL
trait, so it is compiled only into images whose feature bit is set.

An `*.open` that returns an error has given the runtime no token, so the
runtime cannot undo it. The HAL contract is therefore: an open that fails
leaves every pin it touched in the safe state and nothing claimed. An open
that fails and whose own undoing then fails too may leave a pin driven that
nothing records: the HAL runs its fault-stop hook and returns `BoardFault`,
never the open's own error, so the run faults, releases the rest and the
host learns that the board needed the hook. (The open's own error, when the
undoing succeeded, is returned unchanged.)

**A second open of a live pin or bus.** Each handle records the pin or bus
number it was opened on. An open of a kind (GPIO, I²C, SPI, UART, CAN) on a
pin or bus that an open handle of the same kind already holds is refused
with `ResourceBusy` before the HAL is called. On the ports a token is the pin
or bus number, so a second open that reached the HAL and failed would
release the first handle's pin as it undid itself, and one that succeeded
would alias the first (closing either would undrive both). Sockets carry
no number and are not checked. Across kinds, the rule below applies.

**One owner per pin.** A pin has at most one owner at a time, and the
runtime keeps the rule from what it records, before the HAL is called:

| owner | holds its pins |
| --- | --- |
| a GPIO handle | while open: its pin |
| a bus handle (I²C, SPI, UART, CAN) | while open: its lines, which the port reports through `BoardHal::bus_lines` from its descriptor (the Uno R4's header SPI bus is D11–D13, its header I²C bus A4/A5, that is D18/D19, CAN is D10 and D13) |
| a PWM or DAC output | from the write that records it until the release |
| an SPI chip select | from the transfer that records it until no SPI bus is open |

Anything that would take a pin another owner holds is refused with
`ResourceBusy`: a GPIO open, a bus open (any of its lines), a PWM or DAC
write, a chip select, and an ADC read (below). Only the same output may
take a pin again: a second PWM duty, DAC sample or chip select on one pin is
one owner. Every release undrives only its own kind, so a second owner would
otherwise be undriven under the first, or undrive it: a bus's close
undrives a chip select or line a GPIO handle still holds, a GPIO close
undrives a PWM output. Two buses sharing a line (the Uno R4's SPI and CAN
both use D13) cannot both be open. `bus_lines` has no default, like the
releases; a port with no buses answers none. The check scans the handle
table on the calls that take a pin, never in the dispatch loop.

A kept handle is an owner too. A halt with keep that leaves a GPIO handle
open makes a later run's open of the same pin fail with `ResourceBusy`, and
that fault releases the kept handle, so a program that opens, writes and
keeps a pin cannot simply be run twice: a `STOP` or `RESET_VM`, or a close
in the program, has to come between the runs. This bears on BVM26, whose
persistent handles meet the same rule.

The host is told so. A run that is refused with `ResourceBusy` after it
started with kept handles or outputs held is answered with the usual
`INVALID_PROGRAM` code and the offset of the refused call. Its message
names the cause and the way out: "resource busy while kept handles or
outputs are held: STOP, RESET_VM or close them". The runtime does not say
which owner it collided with, so the words state only what is certain. A
`ResourceBusy` with nothing kept says "resource busy", in place of the
generic "runtime rejected program". The device and the loopback board
answer alike.

**The SPI chip select.** `spi.transfer` names its chip-select pin per call,
with no handle of its own; the port drives it for the transfer and records
it, so the bus's close (or the fault-stop hook) undrives it. The runtime
records it too, before the HAL is called, and holds it until no SPI bus is
open. The pin must be free by the rule above: a pin an open GPIO handle
holds, a bus line (the SPI bus's own included), or a PWM or DAC output is
refused with `ResourceBusy` before the HAL is called, and the Uno R4 port
refuses its own bus lines (D11, D12, D13) itself as well. A pin used as a
chip select cannot then be opened as GPIO, driven by PWM or DAC, or taken by
another bus until the SPI bus is closed.

**Unrecorded state.** A call that changes a pin and is neither a handle nor
in the bitmap must leave nothing behind when it returns. `adc.read` is one:
it analog-enables its pin to sample it, and on the Uno R4 it returns the pin
to the safe state on every path before it answers (a read whose release
fails answers an error), so there is nothing to record. Because it releases
the pin when it is done, it must not touch a pin another owner holds (A0
while the DAC drives it, A4/A5 while the header I²C bus is open, a GPIO
handle's pin): the runtime refuses it there with `ResourceBusy` before the
HAL is called ("One owner per pin"). It holds nothing afterwards. The SPI chip select
is recorded by the port and released by the bus's close, above. Wi-Fi
association is a call the runtime dispatches (`network.wifi_associate`,
which the Uno R4 port forwards to its backend), but no real backend
implements it yet: every one answers `UnsupportedMode` (the backend trait's
default), so no program can join a network, and association is neither
recorded nor released. The backend that implements it must add its release
here (a disconnect on release, and in the fault-stop hook).

Releasing something the HAL never opened or drove returns `Ok`: a pin never
driven, a bus never opened, a feature the board does not offer. The runtime
records an output before the call that drives it, so it releases things
whose write failed before anything was driven, and the fault-stop hook
releases everything it could have driven. A release that answered an error
for a thing that was never there would hold the board in the release-pending
state for good. Only something that may still be driven may fail its
release. The socket closes are the exception: the runtime calls them only
for a socket whose open succeeded, and their defaults refuse, so a port that
implements an open but not its close fails closed rather than leak a live
socket behind an `Ok`.

**One release function.** `Runtime::release_all` closes every handle through
the matching HAL close, closes the pending DNS socket, releases every pin in
the bitmap, releases the LED matrix if its flag is set, and empties the
operand stack. It makes one pass and attempts every resource even after one
fails, as `reset_vm` does today. A resource whose close failed stays
recorded, and the release stays pending; everything else is cleared. It lives
in the runtime, not the device, so every way of running a program gets it:
the device's foreground and background runs, an embedded-VM image, and a
stored program started at boot.

**When it runs.** "Keep" below means the run was started with
`keep_handles_after_run` (BVM01 `RunRequest`), or the module has
`FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES`. This follows BVM03's "When a
program ends" and extends it to what has no handle.

| Event | Release |
| --- | --- |
| Any run-time fault, on any run path | Everything, inside the runtime, before the error is returned; the run's cursor is discarded. Keep does not apply |
| A resumed run refused by validation | Everything, as for a fault ("A resumed run refused before it starts"). A new run refused by validation started nothing and releases nothing |
| `STOP`, `RESET_VM`, a reset-flagged `RUN` | Everything, as today, now complete |
| `PROGRAM_BEGIN`, `PROGRAM_CHUNK`, a `PROGRAM_END` that fails, `already_loaded` | **Step 1's code:** `PROGRAM_BEGIN` releases everything. **BVM27:** nothing. A failed or abandoned upload disturbs no program, no run, no handle and no output. The one exception is `PROGRAM_BEGIN` with `discard_first`, which releases everything when it drops a program |
| A commit at `PROGRAM_END` (BVM27) | Everything, before the slot is assigned, whether or not a run is in progress: a run in progress is discarded, and whatever an earlier run kept is released. If the release fails the commit is refused with `BoardFault`. This is the release `PROGRAM_BEGIN` used to make, moved to the moment the program actually changes |
| A run ends with `BudgetExceeded`: it reached **the run's** instruction or time budget | Everything, foreground or background. The run is over: its cursor is gone and it cannot be resumed, so nothing owns its outputs. Keep does not apply. Step 1's code does this for a foreground run; BVM27 gives a background run a budget for the whole run and the same ending |
| A paused background run is discarded for any reason other than its own resume (a new `RUN`, `STORE_PROGRAM`, a replacing commit, `discard_first`, anything that drops its cursor) | Everything, before the new run's entry-depth check or the store proceeds. Keep does not apply. If the release fails, the `RUN`, `STORE_PROGRAM` or commit is refused with `BoardFault` |
| A slice ends on its quantum (the runtime's slice returns `BudgetExceeded` for the **slice's** limit, the run's budget not yet reached) | Nothing. That is a pause; the next slice resumes it with its handles, driven pins and stack. `STOP` or `RESET_VM` releases them. Step 1's code pauses only background runs this way; under BVM27 every run, foreground too, is executed in slices |
| `Halted` or a returned value, without keep | Everything. This is the only case on an embedded image or a boot autorun without the module flag, where no host can send `STOP` |
| `Halted` or a returned value, with keep | Nothing. Open handles, the operand stack, PWM and DAC outputs and the LED matrix all stay as the program left them, and all stay recorded, so the next fault, `STOP`, `RESET_VM` or halt without keep releases them |

With keep, handle-less outputs are kept as well as handles. A session that
sets a PWM duty in a one-line run and expects it to stay needs that, and
because the bitmap and the flag survive, nothing kept is ever out of
`release_all`'s reach.

A consequence for the entry-depth rule above: after a halt without keep the
stack is empty, so only a run that kept its state can leave the depth a
flagged module needs.

**What the host is told.** If the release completes, the reply is the
original fault (or `BudgetExceeded`) with its bytecode offset. If any close
fails, the release failure wins: the reply is `BoardFault`, "resource cleanup
failed", with the original offset, because an output may still be driven and
that is what needs action first. The board then refuses `RUN` until
`RESET_VM` or `STOP` completes the release.

**The fault-stop hook.** Each port has one. It writes chip registers to
undrive every pin a program could drive: every pin in the board's pin table
that has a mode, and every other pin a call can drive without being in the
table, which today means the LED matrix's pins (the Uno R4's table lists
0–19 and not them). It leaves reserved pins, the transport's pins among
them, alone. It attempts every release even after one fails, and returns
whether every one succeeded: `false` means a pin may still be driven. BVM14
port qualification checks what it leaves, matrix pins included.

**When release fails.** Whenever any release fails, on any image, the image
calls the fault-stop hook at once: a run's own release, `STOP`'s, the
release before a reset-flagged `RUN` or `PROGRAM_BEGIN` (under BVM27, before
a commit), and the discard of a paused background run. A failed release means an output may still be driven,
and a live device may wait any length of time for the host; until then
nothing a program drove stays driven. The runtime keeps its records, so the
release stays pending, `RUN` is refused and the host still learns which
release failed. What follows depends on the image and the request:

| Image or request | After the hook |
| --- | --- |
| Live, any request | Keeps serving in the release-pending state: answers `HELLO`, refuses `RUN` and `RUN_STORED` with `BoardFault`, "resource cleanup failed". `STOP`, a reset-flagged `RUN` and `PROGRAM_BEGIN` retry the release, and a retry that completes it ends the pending state. Under BVM27 an upload no longer retries it: `PROGRAM_BEGIN` and `PROGRAM_END` are refused with `BoardFault`, "resource cleanup failed", while a release is pending, and a `HELLO` that ended a foreground run whose release failed is answered with the release still pending. `STOP`, `RESET_VM` and a reset-flagged `RUN` retry it under BVM27 as here (BVM27 2.4) |
| Live, `RESET_VM` | Retries the release. If it fails again, the hook runs again and the runtime forgets everything it recorded: the pin-driving resources (GPIO and bus handles, PWM and DAC pins, the matrix, chip selects), which the hook has undriven if it reports success, and the sockets (TCP, UDP and the pending DNS socket), which the hook cannot reach and which are abandoned. The VM is reset either way and the pending state ends, so the board does not lock. If the hook reported a release it could not make, a pin may still be driven, and the runtime no longer records it. If no socket was abandoned and the hook undrove everything, the answer is the usual empty `RESET_VM`; otherwise it is `BoardFault` naming what is left, the still-driven pins first ("reset; pins may still be driven; abandoned tcp sockets"), because the empty answer BVM01 requires cannot carry the report |
| Live, `BOOTLOADER_REBOOT` | Reboots anyway: a board that cannot release can always be reflashed, and the reboot clears what the runtime still recorded |
| Embedded | Halts: starts no further run and does not restart |

A pin-driving resource is never forgotten on the strength of a failed close
alone: only after the hook has run, and if the hook itself fails the answer
says a pin may still be driven rather than claim a clean reset. A socket is not a pin, so after the hook
the worst an abandoned one does is stay open toward its peer until the
peer's timeout; the error answer says so.

**The watchdog.** A program may arm it, and some chips cannot disarm it.

- An image with no program running keeps servicing an armed watchdog. That
  holds for a live image that is idle, whatever a halt with keep left open
  or driven, and for a halted embedded image.
- Pins are undriven only in two of those cases: the halted embedded image
  and a live image in the release-pending state. An idle live image keeps
  what keep kept.
- Boot does not autorun a stored program after a watchdog reset, nor after a
  release failure. Both conditions are latched in storage that survives every
  kind of reset, so a later power or pin reset does not autorun either. Only
  a `RESET_VM` that completes the release clears them.
- A port that cannot tell a watchdog reset from another, or cannot keep the
  latch, must not set the `watchdog` bit together with `stored_programs`.
  The `features!` macro enforces it from a port-declared constant,
  `WATCHDOG_LATCH`.

**A wait a program causes is bounded.** None of the above helps if a HAL
call never returns: the board never comes back to its host, so `STOP` and
`RESET_VM` are never served and every output stays driven. Every wait a
program can cause therefore has a limit, the port's `T` (BVM03), and ends in
an error when it is reached; the run's fault then releases what it held. A
limit counted in loop laps is finite, but it is not a time, so a port states
`T` as a range and leaves the real ceiling to a measurement on the board.

On the Uno R4 the D22/D23 UART's read, write and flush each give up after
4 800 000 status polls (`UNO_R4_UART_WAIT_POLLS`) and answer a typed
`Timeout`, which the HAL reports as `BoardFault`. A poll takes at least one
cycle at 48 MHz, so the wait is nominally at least 100 ms, the figure the
Arduino core's `Wire` library uses for its I2C timeout. It can be much
longer. The compiled read loop is 12 instructions a poll, one of them a load
across the RA4M1's peripheral bus, which comes to roughly 20 to 30 cycles,
so the read waits at most about 3 s. The write and flush loops are about 4
instructions a poll, so at most about 1 s.

`Wire`'s own timeout counts 100 000 calls of `micros()`, and this firmware's
`micros()` is a call counter, not a clock. One lap of `Wire`'s wait loop is
about 20 cycles by the same reckoning, so an I2C wait lasts about 40 ms, not
100 ms. The SPI transfer waits only for its own clock.

So the Uno R4's `T` is finite: nominally at least 100 ms, at most about 3 s.
The cycle counts are estimates read from the disassembly. The real ceiling
is a hardware measurement (BVM27's W13), and nothing here claims a wait of
at most 100 ms. The one wait without a limit is a transport waiting for its
host, because that is idle and the bytes it waits for include `STOP`.

All of this is a fix to current code and is migration step 1.

**As implemented in step 1.** Where the code differs from the text above, it
does so in the fail-closed direction, and these differences stand until the
step named:

- *The release operations are required methods of `BoardHal`*, with no
  default, not methods of per-feature traits: the per-feature traits and the
  generated release arms come with the `features!` macro (step 3). A port
  that does not offer a feature implements its release as an explicit `Ok`
  with a comment saying the trait refuses the feature's calls, so nothing of
  it can be driving: the ESP32, Pico, Arduino and BVM20 bench HALs for PWM,
  DAC, the matrix and the buses. A port missing one does not compile.
  `network_tcp_close` and `network_udp_close` keep their refusing defaults: a
  port that opens sockets without overriding them gets `CleanupFailed`, never
  a silent success.
- *Two bitmaps of a fixed 32 bytes*, one for PWM and one for DAC (their
  releases differ), not one sized by `PIN_COUNT`: stable Rust cannot size an
  array by an associated constant of a generic parameter. The compile-time
  assertion that `PIN_COUNT` is at most 256 is kept, and a pin at or beyond
  `PIN_COUNT` is still refused with `InvalidPin` before the HAL is called.
  The cost is 64 bytes of RAM per runtime, against 6 to 10.
- *A second error kind.* `CleanupFailed` is the release failing;
  `CleanupPending` is a run refused because an earlier release is still
  pending. Both reach the host as `BoardFault`, "resource cleanup failed".
- *The fault-stop hook is `BoardHal::fault_stop`*, and the device calls it
  from `BoardVmDevice` on every failed release. `RESET_VM`'s forgetting is
  `Runtime::fault_stop_and_abandon`, which calls the hook itself and returns
  what it abandoned. The transport and wireless pins it leaves alone are
  the reserved pins above; the pin tables (`ESP32_DEVKIT_V1_DIGITAL_PINS`,
  `ARDUINO_SERIAL_LINK_DIGITAL_PINS`, the Mega's, `PICO_W_DIGITAL_PINS`)
  give them no mode, and the host tables are built from the same constants.
  Wi-Fi association is not a runtime resource yet: the runtime dispatches
  `network.wifi_associate`, but no real backend implements it (each answers
  `UnsupportedMode`), so there is nothing of it to release or abandon. The
  backend that implements it must add its release. On the Uno R4 it
  goes through every release the backend has, not only `release_gpio`
  (a backend's GPIO release covers only the pins its GPIO open drove): each
  header pin with a mode, each PWM pin, the DAC pin, every I²C, SPI, UART
  and CAN bus the variant lists and, on the WiFi, the LED matrix, carrying
  on past each failure. The hostless runners
  that exist (the Uno R4 firmware's embedded blink and ejected programs, and
  the BVM20 bench's embedded mode) call it and halt when a release fails.
- *No boot autorun, watchdog or latch.* No image autoruns a stored program
  and no port's backend can arm a watchdog (the Uno R4 backends refuse
  `watchdog.configure`), so the live boot-autorun row, the watchdog rules
  and the release-failure latch have nothing to apply to yet. They must land
  with the first port that sets `stored_programs` with autorun, or
  `watchdog`.
- *Native C ejection does not release on a fault.* The divergence from the
  interpreter is fault-only: on a halt, the ejected function and the
  interpreter leave the same pins (the ejector only accepts a program that
  closes every handle it opens before it halts, so there is nothing left
  for a release). On a fault, the interpreter releases what the run held
  and the ejected C function returns a fault status and leaves its pins as
  they are; the firmware around it must call its fault-stop hook. The
  ejector's differential test injects hook failures, compares the
  program's part of the two traces, and checks the interpreter's release on
  its own. Releasing in the ejected function is left to step 5, which
  revisits native ejection. BVM27 section 3 adds the ejector option
  `stop_points`: a native function built with it returns
  `BVM_NATIVE_STOPPED` when its stop hook says so, having released nothing,
  and the firmware around it must then call its fault-stop hook, exactly as
  after a fault. Release in the ejected function remains step 5; until then
  the interpreter and the native function are compared on the trace up to
  the stop only.
- *The Uno R4 WiFi bridge is built but not bench-checked.* The C++ that
  stops PWM and the DAC, ends `Wire` and `SPI` and returns their pins (and
  every SPI chip-select pin used) to inputs compiles against the Arduino
  Renesas core 1.5.3, and every firmware binary links, the TinyUSB
  SerialUSB server included; it has not yet run on a board. The bridge's
  pin table holds only the header (D0 to D19), and `static_assert`s check
  that every pin it configures or releases is inside it. So two things
  differ from the bus table: the WiFi's Qwiic bus (`Wire1`, D26 and D27) is
  refused at open with `UnsupportedMode`, because the core cannot
  configure a pin outside the table; and Serial1 (D22 and D23) is released
  by the same register writes that configured it, not through the table.

### What a wrong or hostile program can do

| Program | Today | BVM22 |
| --- | --- | --- |
| Calls a feature the board lacks | Refused at upload, no effect | Refused at upload, no effect |
| Overflows or underflows the stack on some path | Refused at upload | Refused at upload |
| Jumps into the middle of an instruction | Refused at upload | Refused at upload |
| Opens a constant pin or mode the board's pin table forbids | HAL error at run time | Our host refuses before upload; another host gets the HAL error at run time |
| Opens a computed bad pin | HAL error at run time | HAL error at run time |
| Calls what the chip can do but the product does not offer | Refused by the advertised list | Refused at upload by the feature bit; the code is not in the image |
| Memory safety of the board | Holds | Holds |

After any run-time fault the runtime releases everything as "Run-time faults
and release" above requires, on every run path.

`Runtime` used directly, without the device endpoint, executes without upload
validation, as `run_code` does now. Its callers are embedded images, whose
modules section 4 checks at build time. A program loaded from a storage slot
is different: section 4 requires validation on every load.

**As implemented in step 1: there is no slot load to validate.** No device
serves `RUN_STORED` (it is answered `UnsupportedMessage` and calls nothing in
the HAL), no image loads a slot at boot, and `BoardHal` has no operation that
loads a stored program back (`storage_read` reads a program's data region,
not a slot). `STORE_PROGRAM` writes only the current upload, which has
passed `PROGRAM_END`'s CRC check and validation. So "validation on every slot
load" holds vacuously, and P9 is tested in its upload half: a chunk after
`PROGRAM_END` is refused, `PROGRAM_BEGIN` unloads the previous program, only
the validated upload runs or is stored, and `RUN_STORED` with any payload
executes nothing (`board-vm-device/tests/program_loading.rs`). That is
step 1's code; under BVM27 `PROGRAM_BEGIN` unloads nothing and the previous
program stays loaded and runnable until a commit replaces it. The first port
that sets `stored_programs` with a slot read must validate the slot's bytes
against the current `FEATURES` before the first instruction, and P9's slot
half and its boot and `RUN_STORED` controls land with it.

## 3. The host

### Host tables

Each board id has one host table, a constant in the board's descriptor crate
(`board-vm-esp32`, `board-vm-pico`, `board-vm-uno-r4`, …), which already
builds for the host and the target and already holds the pin table the HAL
checks. `board-vm-targets` reads those constants; its hand-written capability
name lists are deleted.

| Contents | Used by |
| --- | --- |
| Pins: number, header label, notes, accepted GPIO modes, ADC, PWM, DAC, touch, interrupt, reserved, boot-strap; `PIN_COUNT` | Host admission and typed pins. The firmware compiles in the GPIO modes, the ADC, PWM and DAC flags, the reserved flags, the bus list and `PIN_COUNT` for the HAL's own check and the release bitmap; labels and notes are referenced only by the host |
| Buses: controllers and the pins each can route to; parameter ranges (PWM frequency, ADC resolution, DAC width, bus speeds) | Host admission; BVM18's resource plan |
| Limits: `max_program_bytes`, `max_stack_values`, `max_handles` | Host admission. The firmware's device type asserts at compile time that its size parameters equal them |
| Whether the board has a live image at all | The host offers eject only, for a board id without one |
| Feature names | The registry's names, shown in diagnostics |
| Live-control limits, from the port's `PORT_LIMITS` (BVM27 1.1): `max_program_bytes`, `atomic_replace_bytes`, the two foreground caps (`max_foreground_ms`, `max_foreground_instructions`), `stop_latency_ms`, `end_timeout_ms`, `store_timeout_ms` (each with whether it is qualified or provisional), `background_runs`, `run_time_max_chunk_bytes` (0 = no uploads during a run) | The host's local refusals (a module too large, a budget above the cap) and its timeouts (BVM27 2.8). A test names the constant item, per port, so the table and the firmware are built from one `PORT_LIMITS` |

A host table describes a board, not a firmware image. The Uno R4 WiFi bench
image and a full Uno R4 WiFi image share a board id and a host table and
differ only in their feature bits.

A test per descriptor crate checks the table against the feature bits of
every image built from it: `pwm` set needs a pin with PWM, `adc` a pin with
ADC, `dac` a pin with DAC, `i2c`, `spi`, `uart` and `can` a controller of that
kind.

### At `HELLO_ACK`

| The board reports | Host |
| --- | --- |
| A board id it has a table for, and a well-formed set | Use that table and that set for the session |
| A board id it has no table for | Refuse: `UnknownBoard`. In V1 the boards are compiled into the host |
| Bit 0 clear, or `n = 0` | Refuse a live session: `NoLiveVm`. Offer eject |
| A malformed set (section 1) | The handshake fails |

The host resolves the table and the set again after every `HELLO`, and
whenever `HELLO_ACK.board_nonce` differs from the one it resolved under: the
board may have been reset or reflashed. Neither is cached by port name.

### `admit`

`admit(table, features, module, policy)`, before any upload:

1. For every `CALL`, look up the call's bit. An id with no bit is refused.
   Refuse unless every needed bit is in the board's set, naming the call and
   the feature ("calls `i2c.open`; this board has no I²C").
2. Run the board's own `validate` with the same features and the table's
   limits.
3. Classify every call that takes a pin or a bus, below.

A sensor or driver library declares the bits it needs (an I²C sensor needs
bit 8). The host refuses to add it to a project for a board without them, so
the user hears it before writing a program. Its calls are still checked one
by one.

### Typed pins

Step 3 classifies every call that takes a pin or a bus by the same forward
analysis `native_c` ejection already uses for `gpio.open`.

| The pin and mode at a call site are | Result |
| --- | --- |
| Constants the table accepts, with a possible bus route | Proven |
| Constants the table forbids (no such pin, reserved, mode not accepted, no such controller, route not possible) | Refused, naming the pin by its header label and the modes it does accept |
| Not constants | Unknown |
| Anything the analysis could not finish: a limit reached, an opcode or flag it does not model, states that do not merge | Unknown for every call site in the module |

Only a completed analysis yields Proven. A test feeds `admit` modules that
exhaust each limit and use each unmodelled feature and requires that none is
accepted under `Interactive` or `Shipping`.

A typed frontend ([BVM15](BVM15-board-vm-portable-development-and-shipping.md),
BVM18) reaches the same answers earlier, on source, from pin types generated
from the same host table. The bytecode check is the one a frontend bug cannot
bypass.

| Policy | Unknown pin sites |
| --- | --- |
| `Interactive` (default for a live session) | Refused |
| `InteractiveDynamicPins` (a live session asks for it explicitly) | Accepted; the module is reported as "pins checked on the board" |
| `Shipping` (every eject, and every `STORE_PROGRAM`) | Refused, with no opt-in |

A stored program runs unattended at boot, so it is shipped. The host runs
`admit(.., Shipping)` again before it sends `STORE_PROGRAM` and refuses a
module that the session accepted only under `InteractiveDynamicPins`; a test
stores such a module and requires the refusal with nothing sent. A hostile
host can still store a module with computed pins. The board cannot tell, and
what bounds that program is the HAL's pin check and the fault rule of
section 2, nothing more.

Combinations (two opens of one pin, SDA and SCL on one controller) belong to
BVM18's resource plan and are checked on the host from the routes. A
boot-strap pin is accepted with a warning.

If the board refuses a module that `admit` accepted, the host reports
`BoardFeatureDisagreement`, a fault in the board or the host's tables and not
in the user's program, and ends the session.

### Protocol and clients

`HELLO_ACK` becomes (BVM01 terms; `board_name` already carries the board id):

```text
selected_version: u8
board_name: string        # the board id
runtime_name: string
feature_words: u8         # new
feature_bytes: u8[8 · feature_words]   # new
host_nonce: u32
board_nonce: u32
max_frame_payload: u16
```

The payload is `22 + |board_name| + |runtime_name|` bytes with `n = 1`: 56
bytes for `arduino-uno-r4-minima` with `board-vm-rust`, under 64 bytes for
every board id in the tree. The device type asserts at compile time that it
fits `max_frame_payload`.

`CAPS_QUERY`, `CAPS_REPORT`, `CapsReport`, `CapabilityDescriptor` and the
feature ids `0x7001`–`0x7003` are removed from BVM01 and from every codec.
Types `0x03` and `0x04` are unassigned; a board answers them like any unknown
type. What `CapsReport` carried:

| `CapsReport` field | Now |
| --- | --- |
| `board_id`, `runtime_id` | Already in `HELLO_ACK` |
| `max_program_bytes`, `max_stack_values`, `max_handles` | The host table |
| `supports_store_program` and the `0x70xx` feature descriptors | Bits 0–2 |
| Callable descriptors and their names | Bits 3–20; names on the host |

The protocol version byte stays `0x01`: no version 1 has been released, so
this *is* version 1.

| Layer | Clients | Change |
| --- | --- | --- |
| `board-vm-client`, `board-vm-host` (Rust) | The CLI and everything below | Decode the set; resolve the table; run `admit` |
| `board-vm-session` (the text-line program of BVM04h) | AWK and Lua (pure clients), Elixir through its NIF | `ok caps` becomes `board <id> runtime <id> features <names>`, names from the registry; `call <name>` is refused before assembly when its bit is clear. Clients change only where they parse `ok caps` |
| `board_vm_session::link` | The Ruby and Python SDKs | Each SDK decodes the new `HELLO_ACK` field; table lookup and `admit` are the shared Rust ones |
| `board-vm-language-core` | Bindings over its C interface | Exposes the set and the table as data |
| Own codecs | TypeScript, Go, C and C++, Java, C# | Drop the `CapsReport` codec; decode the set; take the registry and the host tables as data exported from the Rust crates |

The own-codec clients do not re-implement `admit`. An own-codec client
uploads or stores a module only after the shared Rust `admit` has accepted
it, reached through `board-vm-language-core`'s C interface or a WebAssembly
build of it. A client that has not bound it may `PING`, `STOP` and read
state, and refuses to upload or store. There is no second implementation of
the pin policy.

BVM09 gains `HELLO_ACK` fixtures every client must decode as stated: `n = 1`;
`n = 2` with bits above 63 set (accepted, extra bits unused); `n = 0`
(accepted, live session refused); `n` larger than the bytes that follow, and
bytes after `max_frame_payload` (both refused); bits 24–63, which are not
registered, set (accepted, unused); and the reserved bits 20, 22 and 23 set
(accepted: no call needs them, so they admit nothing; refusing them is a
firmware build rule, never a client's).

## 4. Eject, embedded and stored modules

| Form | Check at eject time | Bound to the board by |
| --- | --- | --- |
| Native C (`native_c`) | `admit(table, features, module, Shipping)`, with the feature set the native backend implements for that board, then `native_c`'s own admission (BVM20) | Every call it emits has its bit set. The generated C records the board-facts hash it was admitted against as integer constants, and `_Static_assert`s them equal to integer constants the port's build generates from the same descriptor crate at build time, never checked in |
| Embedded VM | `admit(table, features, module, Shipping)` with the image's `FEATURES` | The artifact records the board id, the board-facts hash, the bits the module needs, and the module's length and SHA-256. The firmware build asserts that the board id and the board-facts hash equal its own, that those bits are in its `FEATURES`, and that the embedded bytes have that length and hash |
| Stored on device | Host: `admit(.., Shipping)` before `STORE_PROGRAM` (section 3). Board: its upload validation, as for any upload | Every load from a slot, at boot or by `RUN_STORED`, autorun or not, validates the slot's bytes against the current `FEATURES` before the first instruction, since the firmware may have been replaced since they were stored. A slot that fails is not run and is reported, not erased |

The board-facts hash is SHA-256 over the board id, pin table, bus list and
limits, computed by one function in the descriptor crate for the host and
the firmware build alike. The encoding is unambiguous: it starts with a
format-version byte, the board id and every list are length-prefixed, and
every field has a fixed width and order. A unit test moves one byte across
the boundary between the board id and the pin table and requires a
different encoding. C compares it as four 64-bit
integer constants; since it covers the board id, C needs no string
comparison. It binds a proof of constant pins
to the board it was made for: an artifact admitted for another board, or for
an older pin table of the same board, does not build.

An embedded image links no validator and no protocol endpoint. The exact
bytes it embeds were checked on the host, and the build fails if they changed,
were admitted for another board, or need a feature the image lacks. The artifact's existing
`required_capabilities` list becomes its list of needed bits.

**A board too small for a live VM.** The live device type asserts at compile
time that the static RAM its buffers, stack and handle table need fits the
board's RAM budget, and that `live_vm` is set. A live image for a 2 KB board
does not build. A blank or ejected board speaks no protocol, so the user
selects it by board id, as with any flashing tool; its host table says it has
no live image, and the host offers eject and refuses a live session. There is
no stub firmware that answers for such a board.

## 5. Verification

### Properties

| # | Property | Method |
| --- | --- | --- |
| P1 | For every host table, every feature set and every module: host `admit` accepts ⇒ the board's upload validation accepts | Property test over generated feature sets and modules, against the real device with a fake HAL; plus every image in the tree |
| P2 | Over any sequence of uploads and runs of validated modules (with and without the reset flag, after a halt that left values, after a fault, after a budget pause and resume, with and without the persistent-handles flag): every run the board starts never returns `UnsupportedCapability`, `StackOverflow` or `StackUnderflow`, and every run it does not start is refused with `InvalidProgram` and changes nothing, except that a paused background run it discarded stays released and a reset-flagged `RUN` has already released everything and reset the VM (both before the check; "Run entry state") | Stateful property test over generated sequences; exhaustive for bounded code lengths and sequence lengths |
| P3 | Under `Interactive` and `Shipping`, an accepted module never gets `InvalidPin` or `UnsupportedMode` from the HAL | Property test with each port's own pin check against its host table |
| P4 | For every `u16` id: the validator accepts the call ⇔ the id has a bit and the bit is in `FEATURES` ⇔ dispatch reaches a non-default arm | Exhaustive: 65,536 ids for every image in the tree, and for generated sets |
| P5 | For every `n` in `0..=255` and every set: decode(encode(s)) = s; a payload too short or too long for `n` is refused; bits the host does not know never make a call admissible and never cause a refusal; a shorter set's missing bits are absent. `encode` always writes `n = 1`, so "every `n`" is a statement about decoding | Exhaustive over `n`, property test over contents |
| P6 | For any bytes at all: the board answers or stays silent per BVM01, executes at most the budget, closes its handles, and still answers `PING` | Fuzzing the device with raw frames, with modules mutated from ones the host refuses, and with modules that call features whose bits are clear and open pins and modes the HAL refuses, constant and computed |
| P7 | The registry is append-only and every call id has exactly one bit | Snapshot test of `(bit, name)` pairs; a test over every `CAP_*` constant |
| P8 | An image contains no HAL code for a feature whose bit is clear | Symbol check on the linked target image |
| P9 | Over any order of `PROGRAM_BEGIN`, `PROGRAM_CHUNK`, `PROGRAM_END` (including ones that fail), `RUN`, `STORE_PROGRAM`, `RUN_STORED`, boot, `STOP` and `RESET_VM`, with slots that may hold bytes written by other firmware: the bytes that execute are either the current upload, which passed validation, or a slot's bytes that passed validation against the current `FEATURES` on this load; the bytes that are stored are the current validated upload; otherwise nothing executes or is stored | Stateful property test against a model that records the validated upload and each slot's contents |
| P10 | After any event that must release (a run-time fault at any call, a foreground `BudgetExceeded`, `STOP`, `RESET_VM`, a halt without keep, a paused background run discarded by a new foreground `RUN` or by `STORE_PROGRAM`), on the device's foreground and background paths, in an embedded-VM image and in a stored program run at boot: no handle is open, the driven-pin bitmap and the matrix flag are clear, the stack is empty, and every pin the program drove or claimed (GPIO, PWM, DAC, the LED matrix, and each bus's pins) is in the safe state, and every socket (the DNS exchange's own included) is closed; then a valid module runs. After a background pause or a halt with keep, nothing was released and everything is still recorded. A run that is over has no cursor to resume (a fault, a foreground `BudgetExceeded`); a background pause keeps it. A `CleanupFailed` carries the offset where the run stopped. A `pwm.write` or `dac.write_u12` on a pin at or beyond `PIN_COUNT` is `InvalidPin` with no HAL call | Property test, run with keep set and clear, with a HAL that records the state of every pin, controller and socket, injects each `HalError` at each call, and for `pwm.write`, `dac.write_u12` and `led_matrix.frame` drives the output first and then returns the error (and, separately, fails before driving, which the release contract must answer `Ok`); it also injects an open whose undoing fails, so the port's fault-stop hook runs and the tokens it stopped are closed with `Ok`. Generated programs must include several GPIO pins, PWM and DAC either side of a byte boundary and both on one pin, the matrix, each bus kind, TCP and UDP sockets and a DNS exchange. A control HAL that refuses to release what it never drove shows the board then stays release-pending for good |
| P11 | An image does not build if `features!` names a feature its HAL does not implement or a feature with no HAL trait (`pin_interrupts`), if its set breaks a rule among bits of section 1 or has a reserved bit (`pin_interrupts`, `held_resources`, `link_loss_release`) (through the macro, and through a set made another way and caught by the device type's assertion), or if its `HELLO_ACK` does not fit its frame | Compile-fail tests, one per rule |
| P12 | For every call that takes a pin or a bus, and every pin, mode or bus the board's pin table forbids (reserved pins included): the HAL returns `InvalidPin` or `UnsupportedMode` and touches no hardware | Exhaustive over every `u16` pin and bus index, for each port, with a backend that records every register or driver access |

P1 holds by construction for the structural part, because `admit` calls the
same `validate`. The test exists to catch drift: a host-only shortcut, a
difference between 64-bit and 32-bit `usize`, a bit read differently on the
two sides.

**Amended by BVM27.** Its properties restate three of these for the new
upload, and those statements replace the alphabets above when W3 and W5
land:

- **P2** and **P10** gain uploads and commits in their alphabets: any
  `PROGRAM_BEGIN`, chunk, failed `PROGRAM_END` or `already_loaded` releases
  nothing, and immediately after any commit P10's released state holds
  (BVM27 L13, L14, L15). P10's list of events that must release gains a
  commit, a background run that reaches its budget, and `discard_first`
  dropping a program, and loses `PROGRAM_BEGIN`.
- **P9** is stated per slot: the bytes that execute are those of a slot
  whose upload was committed after passing the CRC check and validation; a
  staging upload never executes and never replaces a slot's bytes except by
  a commit; "the current upload" becomes "the program a commit loaded"
  (BVM27 L2).

Whole-program properties (P1–P3) stay with property tests and bounded
exhaustive enumeration; the generated source-bound evidence follows
[BVM11](BVM11-board-vm-ver-adoption-roadmap.md) BVM-VER-03 to -05. The
resource plan (no accepted plan opens one pin twice or routes a bus through
pins outside one controller's set) goes to a solver over a bounded number of
opens.

### Fault injection

| Fault | Expected |
| --- | --- |
| A host that skips `admit` and sends modules `admit` refuses, including calls whose bits the board lacks | The board refuses at upload or faults within budget; P6 |
| A fake board that reports a bit its validator lacks | The board refuses the upload; the host reports `BoardFeatureDisagreement` and ends the session |
| A fake board that reports fewer bits than its validator has | The host refuses what the set excludes; nothing reaches the board |
| `HELLO_ACK` with `n` beyond the payload, with trailing bytes, with `n = 0`, with `n = 2` | Refused, refused, live session refused, accepted with extra bits unused |
| An unknown board id | `UnknownBoard`; nothing uploaded |
| Every HAL method other than a close or release returning each `HalError` at each call | The run faults; before the reply everything is released (P10); the reply is the original fault; the next `RUN` works without `RESET_VM` |
| An adapter's `*.open` attaching pins and then returning an error | Port contract test with a backend that fails after attach: the pins are in the safe state and nothing is claimed |
| A release failing on the embedded path | The fault-stop hook is called: every pin with a mode is undriven, reserved pins are untouched; the image halts and starts no run |
| A release failing in a boot autorun on a live image | The hook is called as above with the transport's pins untouched; the image answers `HELLO`, refuses `RUN` until `RESET_VM`, and after a simulated reset does not autorun |
| A program arms the watchdog and halts, faults, or fails its release; then a simulated watchdog reset, repeated | No autorun after the reset and no loop; the watchdog is serviced while halted; a host's `RESET_VM` clears the condition |
| One close failing in the middle of a release with several resources open | Every other resource, including the pending DNS socket, is still released in the same pass; only the failed one stays recorded |
| Each close and release method failing during that release | The reply is `BoardFault`, "resource cleanup failed", with the original offset; the fault-stop hook has run; the resource stays recorded and the release pending; `RUN` is refused until a retry through `STOP` completes it, or `RESET_VM` completes or abandons it |
| A release that keeps failing, then `RESET_VM` | The hook runs again; the VM is reset and `RUN` works; the answer is the empty `RESET_VM` when only pin resources were held, and `BoardFault` naming the abandoned kinds when a socket was |
| A release that keeps failing, then `BOOTLOADER_REBOOT` | The hook runs and the reboot is accepted |
| A slot holding bytes the current `FEATURES` refuse, loaded at boot and by `RUN_STORED` | Not run; reported; the board still answers `HELLO` |
| `HELLO_ACK` with a new `board_nonce` in the middle of a session | The host discards its table and set and resolves again before any upload |

Each injected fault has three assertions: it is injected, it is handled, and
the session or board recovers.

### Negative controls

Each control is its own case and must make the named test fail.

| Test | Controls |
| --- | --- |
| P1 | The host's subset check removed; one bit cleared in the board's validator only |
| P2 | The validator's bit test removed; the entry-depth check removed, so a run starts on a stack left by the previous one |
| P4 | One bit cleared in the validator only; the validator's bit test removed; an arm missing for a listed feature; an arm emitted for an unlisted one |
| P3 | `admit` accepting a constant pin the table forbids |
| P5 | The host treating an unknown bit as a feature; refusing a set with `n > 1`; treating a short set's missing bits as present |
| P7 | A call id mapped to no bit, or to two; a registry bit renamed or reused |
| P8 | An arm emitted for an unlisted feature |
| P9 | A chunk accepted after `PROGRAM_END`; `program_len` kept across `PROGRAM_BEGIN`; validation skipped when a slot is loaded at boot, and by `RUN_STORED` |
| P10 | A release arm not generated for a listed feature; release skipped on a fault, on the embedded path only, on the boot path only, on a foreground `BudgetExceeded`, on a halt without keep, and when a paused background run is dropped by a new foreground `RUN` or by `STORE_PROGRAM`; release performed on a halt with keep; `pwm.write` or `dac.write_u12` recorded only after the HAL succeeds, or not recorded; a pin beyond the bitmap passed to the HAL; `led_matrix.frame` not flagged; `led_matrix_release` skipped; `release_all` stopping at the first failed close; `gpio_close` left as a no-op; a bus close that frees the slot without calling the HAL, for each of I²C, SPI, UART and CAN; a foreground `BudgetExceeded` that keeps its cursor; a `CleanupFailed` after a halt or budget stop that reports offset 0; `dac_release` skipped when the pin's PWM bit is also set; a UDP handle or the pending DNS socket not closed |
| P11 | A bit set in `features!` without its HAL trait; `pin_interrupts` named; `stored_programs` without `live_vm`; `dns` without `udp`; `watchdog` with `stored_programs` without `WATCHDOG_LATCH`; each rule removed from the device type's assertion while violated by a hand-made set |
| P12 | A port's pin or bus check removed, for each pin- or bus-taking call; the reserved flag ignored |
| Port contract and qualification | An adapter open that attaches and then errors without detaching; the fault-stop hook undriving a reserved pin, or a transport pin on a live image |
| Watchdog test | Autorun after a watchdog reset; autorun with the release-failure latch set; the latch lost across a simulated reset |
| Section 3 tests | `admit` returning Proven for a module its analysis did not finish; the host skipping `admit(.., Shipping)` before `STORE_PROGRAM` |
| Embedded and native C build assertions | A module replaced after admission; an artifact admitted for another board id; an artifact admitted for the same board id under a different pin table |
| Port qualification | A listed feature whose operations are stubs that always fail |

### Measurements

On the three BVM20 boards (ESP32 DevKit V1, Raspberry Pi Pico, Arduino Uno R4
WiFi, bench image and full image), before (step 0) and after (step 6), under
BVM20's rules: full runs only, 30 trials per cell, median, interquartile
range, minimum and maximum, evidence class device-instrumented, everything
the board sent kept.

| Measure | How |
| --- | --- |
| Flash and static RAM of the live image | Section sizes of the linked image |
| Flash of descriptor tables and names, the admission scan, the validator, and dispatch arms whose bit is clear | Symbol sizes; images built with and without each part |
| Upload latency, device and host | Cycles from `PROGRAM_END` handed to the device to its response encoded; wall clock from `PROGRAM_BEGIN` sent to `PROGRAM_END` acknowledged |
| Per-run overhead | BVM20's call region minus its effect region |
| Host admission time | Wall clock for `admit` on each module |

Modules: BVM20's three workloads, and one module at each board's
`max_program_bytes`, the validator's worst case.

Only the wire sizes are known now: 9 bytes in `HELLO_ACK` against a
`CAPS_REPORT` of 1,206 bytes for the full Uno. No flash, RAM or time saving
is claimed until it is measured.

## 6. Migration

Each step is one pull request. Old code is deleted in the step that replaces
it. Step 1 fixes current behaviour and does not depend on the feature set.
Steps 3 and 4 change the wire: between them the own-codec clients cannot talk
to a board, which is acceptable only because nothing is released.

| Step | Adds | Deletes |
| --- | --- | --- |
| 0 | Baseline measurements; the bench harness learns the upload and attribution measures | — |
| 1 | **Fixes to current code.** The run entry-depth rule. `PIN_COUNT` in each descriptor crate. Every pin- and bus-taking HAL call checks against the descriptor crate's constant (the Uno R4's GPIO modes and buses included); P12. `Runtime::release_all` on every run path, one pass over every resource, with the driven-pin bitmap (recorded before the HAL call) and the matrix flag; new HAL operations `pwm_release`, `dac_release`, `led_matrix_release`, `i2c_close`, `spi_close`, `uart_close`, `can_close`; `gpio_close` returning the pin to the safe state on the ESP32, Pico and Uno R4 ports; a failing open leaves nothing attached; release on a foreground `BudgetExceeded` and on a halt without keep; release when a paused background run is discarded; the fault-stop hook for a failed release with no host; the watchdog rules and the release-failure latch. Validation on every slot load. A chunk after `PROGRAM_END` refused. P2, P9, P10 and their negative controls. If this is too large for one pull request it splits into entry depth, release, and slot loading, in that order | The unchecked entry state; the fault path with no release; bus handles freed without touching hardware |
| 2 | `board-vm-ir/src/features.rs`: the registry, the call-to-bit map, the set type and its codec; P5, P7 | — |
| 3 | **The cut, Rust side.** *Built as [BVM22a](BVM22a-feature-slots-and-images.md) describes, in its eight steps 3.1a to 3.6, each with its own "done when"; this row is the sum of them.* Per-feature HAL traits and `features!` with its generated `FEATURES` and `dispatch`; the device type's rule assertion; `validate` tests the bit; generated dispatch and feature handlers; one validation per upload; the set in `HELLO_ACK` in `board-vm-protocol`, the device, `board-vm-client`, `board-vm-host`, `board-vm-session` and its AWK, Lua and Elixir clients, the Ruby and Python SDKs, and `board-vm-language-core`; host tables in the descriptor crates and `board-vm-targets` reading them; `admit` with policies and pin classification; the BVM09 corpus regenerated with its new fixtures; P1, P3, P4, P8, P11, P12, and P2, P9, P10 run again | `CapabilitySet`, `capabilities()`, the HAL's error-returning defaults, `admit_module`, admission per `RUN`, the runtime's repeated validation, `CapabilityDescriptor`, the 27 descriptor tables, `CAPS_QUERY` / `CAPS_REPORT`, the `0x70xx` feature ids, `board-vm-targets`' name lists |
| 4 | The own-codec clients (TypeScript, Go, C and C++, Java, C#): the new `HELLO_ACK` field against the BVM09 fixtures, the registry and host-table export, upload and store only through the shared `admit` | Their `CapsReport` codecs |
| 5 | Eject checks; the board-facts hash; the embedded and native C board, bits, length and hash assertions; the live RAM assertion and ejected-only boards | — |
| 6 | Final measurements; the specifications below are rewritten | — |

## Later

Deliberately out of V1:

- Run-time tuning: features that change while the board runs, or that a
  program can query.
- Per-pin facts from the board. In V1 they are compiled into the host.
- Adding a board to a host at run time. In V1 a new board means a new host
  build.
- Moving pin labels and notes out of the firmware's pin structs, if the
  measurements show they cost flash.

## After the first release

From the first release on, boards exist that cannot be changed in the same
pull request as the host.

- A new feature needs no new version. It takes the next free bit; an old
  host ignores it, and an old board does not set it. A set longer than 64
  bits uses `feature_words`.
- A bit's meaning never changes. A feature that goes away keeps its bit,
  marked retired.
- Any other change to the wire needs a new protocol version, negotiated in
  `HELLO`, with tests that an old host and an old board each refuse the new
  form.
- A host keeps the table of every board id it has ever supported; removing
  one is a deliberate, announced act.
- A board in the field must be able to get new firmware
  ([BVM17](BVM17-board-vm-durable-delivery.md), BVM06, BVM14) by a route that
  does not depend on the feature being changed.

## What each specification changes

| Specification | Change |
| --- | --- |
| BVM00 | "Board Descriptor": the board reports its board id and a feature bit set; pins, limits and names are host tables keyed by board id. "Capabilities": fixed per firmware image |
| BVM01 | `HelloAck` gains `feature_words` and `feature_bytes` after `runtime_name`; `0x03` / `0x04`, `CapsReport`, `CapabilityDescriptor` and the `0x70xx` feature ids are removed; "Flow Control": the `HELLO_ACK` fit is a build-time assertion |
| BVM02 | "Portable Capability IDs": every call id needs exactly one feature bit, from BVM22's table. "Validation": the last rule becomes "every call's bit is in the board's set"; validation runs once per upload |
| BVM03 | A new run starts only at the validated entry depth; "When a program ends" is replaced by BVM22's release table: a halt releases everything unless `keep_handles_after_run` or the persistent-handles flag is set, and keep then covers handles, stack, PWM and DAC outputs and the LED matrix; `Runtime::release_all`, the driven-pin bitmap sized by `PIN_COUNT` and the matrix flag, the new HAL release operations, the failing-open contract, the fault-stop hook, and the watchdog and autorun rules; validation on every slot load. "Capability Dispatch": arms generated by `features!`. "Callable capabilities and admission": replaced by this document. HAL traits: one per feature; `features!` replaces `capabilities()`; every pin- and bus-taking call checks the descriptor crate's constant |
| BVM04h | `ok caps` reports `features <names>`; `call` is checked against the bits before assembly |
| BVM06 | "The host must always use the actual board descriptor" becomes "the board's reported feature set and the host table for its board id". Target crates supply a host table and `PIN_COUNT` |
| BVM09 | The frame corpus rows for `0x03` and `0x04` are removed and `HELLO_ACK` rows gain the set; the corpus is regenerated once, in step 3, with the fixtures of section 3 |
| BVM14 | Capability mapping tests check `FEATURES` against the HAL traits; the literal oracle rows (`gpio_open(6, Input)` and the rest) are unchanged; token narrowing is checked; every close and release returns its pins to the safe state (undriven) on every port, checked in qualification; the smoke procedure expects the set in `HELLO_ACK` in place of a descriptor count |
| BVM18 | The profile map is the host table; a driver declares the feature bits it needs; "refresh its descriptor" becomes "check the board's set" |
| BVM27 | Requests to this document, applied above: feature bits 21 to 23; the `pipelining` text; the build rules for autorun and for an image-owned watchdog; the release table's upload, commit, budget and slice rows; "Run entry state"; the live-control row of the host tables; P2, P9 and P10; `stop_points` in native C |
| BVM20 | Adds the upload and attribution measures; the call region no longer includes per-run admission after step 3, so results before and after are reported separately |
