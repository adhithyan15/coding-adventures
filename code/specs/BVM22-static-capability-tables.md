# BVM22 — Static capability tables

**Status:** proposed design, 2026-12-28; owner decisions recorded the same day
(see [Decisions](#decisions)). No implementation yet.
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

A board's pins and peripherals do not change while it runs. Everything a host
needs to know about them can therefore be a constant, fixed when the firmware
is built. Today the board instead *describes itself at run time*: it keeps a
table of capability names in flash, sends it on request, and searches it for
every call in every program on every upload and every run.

BVM22 replaces the description with **one bit array per firmware image**, of
fixed layout, plus a few numbers. One bit says whether a call exists; one bit
says whether a pin accepts a mode. The board answers both questions with a bit
test against that constant. It sends the array, 62 to 102 bytes on the bench
boards, and a 16-byte digest of its whole table. The host compares the array
bit for bit with its own copy and does the detailed checking, with names,
labels and diagnostics, before anything is uploaded. The board keeps only what
protects it from a host it cannot trust.

Nothing has been released, so the old mechanisms are deleted outright, in the
same steps that bring in their replacements. There is no compatibility path.

```text
            one constant per firmware image (board descriptor crate)
                              BoardTable
        bit array  +  numbers (limits, ranges)  +  host-only data
                 ┌────────────────┴─────────────────┐
     compiled into the image                compiled into the host
                 │                                  │
  validator: call bit test              board-vm-targets: registry
  HAL: pin×mode bit test                  digest -> BoardTable
  runtime: only the arms whose          board-vm-host: admit()
           bit is set                     names, labels, routes,
  TABLE_REPORT: array + digest            plans, eject checks
                 │                                  │
                 └── digest known, array identical ─┘
                       otherwise the host refuses
```

## What exists today

Checked in the code at this branch's base:

| Where | What it does | Cost |
| --- | --- | --- |
| `board-vm-device` `admit_module` | Decodes every instruction and searches the advertised descriptor list for each call id, then asks the HAL's `CapabilitySet`, then calls `validate` | A second decode pass and a list search per call |
| `board-vm-device` `handle_run` | Runs `admit_module` again before every `RUN`, and at `PROGRAM_END` and `STORE_PROGRAM` | Inside BVM20's call region on every run |
| `board-vm-device` descriptor tables | 27 hand-written `CapabilityDescriptor` tables, one per combination of peripherals | Names in flash; a new table for each new combination |
| `board-vm-ir` `validate` | Stack depth on every path, jump targets, locals, constant pool, and the capability family of every call | One pass over the code |
| `board-vm-runtime` `run_module`, `run_module_slice` | Call `validate` again; `run_admitted_module_slice` compares the HAL's `CapabilitySet` and validates again if it differs | Repeated passes |
| `board-vm-runtime` `call` | A `match` on the capability id with an arm for every capability on every board; the default arm returns `UnsupportedCapability` | Arms for peripherals the board lacks may stay in the image |
| `board-vm-runtime` `push`, `pop` and the decoder | Check every instruction as it executes; `run_code` already runs unvalidated code | Hot path; this is what makes the interpreter memory-safe |
| `CAPS_REPORT` | Every descriptor with its name; the Uno R4 WiFi's 56 entries encode to 1,206 bytes against a 256-byte payload | A report that cannot be sent |
| Board descriptor crates | One struct per pin: a number, several `bool`s, and `label` and `notes` strings. Each HAL finds a pin by searching the list, then matches on the mode | Strings in flash that only a host reads; lookup code repeated in every HAL |
| `board-vm-targets` | Host registry; repeats each board's capabilities as hand-written name lists | A second copy that can drift |

None of `board-vm-ir`, `board-vm-runtime` or `board-vm-device` contains
`unsafe` code.

## Decisions

| # | Question | Decision |
| --- | --- | --- |
| 1 | Where tables live and what identifies them | One `BoardTable` constant per firmware image, in the board's descriptor crate: a bit array, numbers, and host-only data. Identity is `board_id` plus a 16-byte digest of the whole table. The host refuses an unknown digest and refuses an array that differs from its copy by one bit |
| 2 | What leaves the board | Capability names, descriptor tables, the list search, the separate admission scan, admission before every `RUN`, the runtime's repeated validation, per-pin structs and per-HAL mode matching, and pin labels. **Structural validation stays**, once per upload, and tests the call bit while it is there |
| 3 | Typed pins | One bit per pin and mode. The host proves constant pin arguments and refuses computed ones unless a live session opts in. The HAL tests the same bit and returns an error |
| 4 | Protocol | `TABLE_QUERY` / `TABLE_REPORT`, carrying the array and the digest, replace `CAPS_QUERY` / `CAPS_REPORT`, which are deleted with `CapabilityDescriptor`. No compatibility path |
| 5 | Eject | Every eject form runs the host's admission against the same table and requires proven pins. An embedded image will not build for a table other than the one its module was admitted against |
| 6 | Verification | Host acceptance implies board acceptance, tested for every table; every bit test is checked exhaustively; the board is fuzzed with what the host refuses; layout arithmetic goes to a solver; faults are injected on both sides |
| 7 | Migration | Eight steps, each one pull request, measurement first and last; old code is deleted in the step that replaces it |

**Owner decisions, 2026-12-28:**

1. The board keeps one structural validation pass per upload and tests the
   call bit there.
2. Nothing is shipped, so there is no compatibility mechanism of any kind:
   no legacy host path, no transition period, no board that sends both
   forms. Hosts and boards change together. A host and a board that disagree
   refuse each other; that is a safety property, not a migration aid. From
   the first release on, an upgrade path is required
   ([After the first release](#after-the-first-release)).
3. Computed pins are refused by default. A live session may opt in
   explicitly; shipping never may.
4. An ejected-only board is identified by the host registry alone. There is
   no identity stub firmware.

## 1. The table, the bit array and the identity

### One source

`BoardTable` is a constant in the board's descriptor crate (`board-vm-esp32`,
`board-vm-pico`, `board-vm-uno-r4`, …). These crates are `no_std` and already
build for both the target and the host. The firmware uses the constant
directly; the host registry depends on the same crates and reads the same
constant. There is no generated copy between the source and the board, so the
array the board enforces is the array that is hashed and compared.

The types, the layout, the canonical encoding and the digest live in a new
`no_std` crate, `board-vm-table`. `board-vm-targets` remains the host registry
and derives its entries from the tables; its hand-written capability name
lists are deleted, as are `board-vm-device`'s 27 descriptor tables. Capability
names come from one id-to-name map for BVM02's ids, compiled only into hosts.

A table belongs to a *firmware image*, not to a circuit board. The Uno R4 WiFi
bench image and a full Uno R4 WiFi image share pins and differ in what they
offer, so they are two tables under one `board_id`.

| Part | Contents | On the board | In the digest |
| --- | --- | --- | --- |
| Bit array | Calls, features, execution, buses, pins × modes, pin flags | Yes | Yes |
| Numbers | `layout_version`, `table_version`, `max_program_bytes`, `max_stack_values`, `max_handles`, `max_frame_payload`, `ram_budget_bytes`, `wide_calls`, and parameter ranges (PWM frequency, ADC resolution, DAC width, bus speeds) | Only those the firmware uses | Yes |
| Host-only data | `board_id`, `runtime_id`, pin labels and notes, bus routes (which pins each controller can use) | `board_id` and `runtime_id` only, for `HELLO_ACK` | Yes |

Each part is a separate constant, so firmware does not link what it never
refers to. The device type's size parameters (program bytes, stack, handles,
frame payload) are asserted at compile time to equal the table's numbers, so
an image cannot run with limits other than the ones it is hashed with.

### Layout, version 1

Bit `n` of the array is bit `n mod 8` (least significant first) of byte
`n div 8`. Every bit not named below is zero.

```text
 byte   0                16      18          22        22 + 2r
        ├── calls ────────┼─ feat ─┼── buses ──┼── pin rows ──┤
 bits     128               16        32         16 per row
```

| Block | First bit | Bits | Meaning of a set bit |
| --- | ---: | ---: | --- |
| Calls | 0 | 128 | Bit `n`: `CALL` id `n` has an arm in this image |
| Features | 128 | 16 | Bit 0: execution is `Live` (clear: `EjectedOnly`). Bit `k`, 1–15: protocol feature `0x7000 + k` (`0x7001 program.ram_exec`, `0x7002 program.store`, `0x7003 transport.pipelining`). `0x7000` is not a feature id, so its position is free |
| Buses | 144 | 32 | Bit `8·kind + index`: that controller exists. Kinds in order: I²C, SPI, UART, CAN; index 0–7 |
| Pin rows | 176 | 16 each | Row `p` describes pin number `p`, the value `gpio.open` takes. There are `r` rows, `r` = highest pin number + 1 |

Within a pin row:

| Bit | Name | Tested by |
| ---: | --- | --- |
| 0 | input | `gpio.open` with `Input` |
| 1 | output | `gpio.open` with `Output` |
| 2 | input, pull-up | `gpio.open` with `InputPullup` |
| 3 | input, pull-down | `gpio.open` with `InputPulldown` |
| 4 | ADC | `adc.read` |
| 5 | PWM | `pwm.write` |
| 6 | DAC | `dac.write_u12` |
| 7 | touch | reserved for the touch capability |
| 8 | interrupt | reserved for events |
| 9 | `reserved` flag | never openable; no mode bit may be set with it |
| 10 | `boot_strap` flag | openable; the host warns |
| 11–15 | — | zero |

The nine modes are exactly the attributes today's pin tables record across
the ESP32, Pico, Uno R4 and Arduino descriptor crates and `board-vm-targets`.
Bits 0–3 are the four `GpioMode` values themselves, so a row holds "pull-up
input is accepted", not "has a pull-up" to be combined with "input" in code.
A row that is all zero means the pin does not exist. Bus membership of a pin
is not a mode: it depends on which other pins are chosen, so it stays in the
host-only routes.

**Why 128 call bits.** The 54 ids with constants in `board-vm-ir` run from
`0x01` to `0x51`, 82 positions. 128 is the next power of two: it leaves 46
free positions, costs 16 bytes on every board, and makes the first bit of
every later block a constant. 256 bits would cover the whole `CALL_U8`
operand and spend 16 more bytes of zeros on every image for ids that the
dense rule below says will not be used.

**Why 16 bits per pin.** Eleven are used. A 16-bit row makes the bit index
`176 + 16·pin + mode`, a shift and an add, and leaves five positions for a
later layout version.

### Sizes, from the pin tables in the code

The array is `22 + 2r` bytes. A `TABLE_REPORT` payload (section 4) is the
array plus 18 bytes, or 19 once the array reaches 128 bytes.

| Image | Pin table | Highest pin | Rows | Array | `TABLE_REPORT` payload |
| --- | --- | ---: | ---: | ---: | ---: |
| ESP32 DevKit V1 | `ESP32_DEVKIT_V1_DIGITAL_PINS`, 30 entries | 39 | 40 | 102 bytes | 120 bytes |
| Raspberry Pi Pico | `PICO_DIGITAL_PINS`, 29 entries | 28 | 29 | 80 bytes | 98 bytes |
| Uno R4 WiFi, bench image | `UNO_R4_DIGITAL_PINS`, 20 entries | 19 | 20 | 62 bytes | 80 bytes |
| Uno R4 WiFi, full image | the same | 19 | 20 | 62 bytes | 80 bytes |
| Largest pin table in the tree (Due, GIGA R1: 76 entries) | | 75 | 76 | 174 bytes | 193 bytes |

The two Uno arrays have the same length and differ in their call, feature and
bus bits. The full Uno image's `CAPS_REPORT` is 1,206 bytes today. A 256-byte
payload holds an array of up to 107 pin rows.

Three facts about the existing tables that the port authors must carry over
exactly:

- **ESP32.** Pins 6, 7, 8 and 11 are listed with no mode (flash pins) and
  become rows with only `reserved`; pins 9, 10 and the other gaps are not
  listed and stay all-zero rows. `gpio_open(6, Input)` stays
  `UnsupportedMode` and `gpio_open(9, Input)` stays `InvalidPin`.
- **Pico.** All 29 pins accept all four GPIO modes and PWM; 26–28 add ADC.
- **Uno R4.** The table records PWM, ADC, DAC and interrupt only; which GPIO
  modes a pin accepts is decided inside the backend today. The port must
  state bits 0–3 for each pin, and must leave a bit clear where the chip
  cannot provide the mode (BVM20: a port refuses a mode its hardware cannot
  provide).

### Dense call ids

A new portable call id is the lowest number above every assigned id. Going by
the constants in `board-vm-ir` that is `0x52`; BVM02 also lists
`0x71 program.log_u16`, which has no constant yet and must be reconciled when
this rule is adopted. Existing ids keep their numbers; the gaps among them
stay zero.

An id that cannot be below 128 (a vendor id at or above `0x8000`, or the
129th portable call) goes in `wide_calls`, a sorted list of `u16` among the
table's numbers, empty on every current board. The validator tests the bit
for an id below 128 and searches `wide_calls` otherwise; with an empty
constant list that search compiles to "refuse".

Nothing grows the array by accident:

- a test in `board-vm-ir` requires every `CAP_*` constant to be below 128 or
  named in a checked-in list of wide ids, and requires the "next free id"
  constant to equal the highest assigned id plus one;
- the block widths are constants of `layout_version` 1; a test pins the pair,
  so changing a width without a new layout version fails;
- the layout version is in the digest and in `TABLE_REPORT`, and a host
  refuses a layout it does not implement.

### Identity

The canonical encoding follows BVM01's encoding rules (little-endian integers,
ULEB128 lengths, UTF-8 strings). It starts with `"BVMT"` and the layout
version, then writes the bit array, the numbers and the host-only data in a
fixed order with every list sorted. The digest is the first 16 bytes of
SHA-256 over those bytes, computed with the repository's own SHA-256.

The board does not hash anything. The digest is a constant checked in beside
the table. A test in the descriptor crate recomputes it and fails if they
differ, so a table edited without its digest does not pass its own package
build.

The digest and the array are integrity checks against accident: stale
firmware, a wrong image, a registry from another commit. They are not
authentication. A board that lies about either only harms itself, as section
2 shows.

### What the host does with a report

| The board reports | Host |
| --- | --- |
| A digest in the registry under the `board_id` of its `HELLO_ACK`, and an array identical to the registry's | Use that table |
| A digest not in the registry | Refuse: `UnknownBoardTable`. Offer nothing, upload nothing |
| A known digest under a different `board_id`, or a `max_frame_payload` in `HELLO_ACK` that differs from the table's | Refuse: `BoardTableMismatch` |
| A known digest with an array that differs in length or in any bit | Refuse: `BoardTableBitsMismatch`, naming the first differing bit and what it means ("call `0x23 i2c.open`", "pin 34, output") |
| A layout version the host does not implement | Refuse: `UnsupportedTableLayout` |
| `UnsupportedMessage` in answer to `TABLE_QUERY`, or any malformed report | Refuse. There is no other way to learn what a board offers |

The host never picks the nearest table, the newest table, or a table by
`board_id` alone, and it never works from a reported array without a registry
entry: the array has no labels, routes or ranges.

A developer bringing up a board that is not yet in a released host passes its
table explicitly (`--board-table <file>`, the canonical encoding). The host
hashes the file and applies the same checks. That is the only way to add a
table at run time, and it keeps the client layers free of board names: they
see tables through the registry interface only.

## 2. What leaves the board, and what stays

### The trust model

Bytecode arrives over a wire from any program that can open the port.

| Party | Trusted for | Not trusted for |
| --- | --- | --- |
| Board firmware (runtime, device, HAL, its table) | Memory safety, bounded execution, refusing what it does not offer, never driving a pin outside its table | — |
| Our host library | Good diagnostics, catching mistakes before upload | Nothing the board's safety rests on |
| Any other host, buggy or hostile | Nothing | Everything; it may send any bytes |
| The wire | Nothing beyond CRC-checked framing | Order, delivery, content |
| The registry | Matching a digest to the table that produced it | Being current; an unknown digest is refused |
| The board's reported array and digest | Integrity against accident | Authentication |

One consequence decides most of this section. A hostile host needs no invalid
program: every pin the board offers is already its to toggle with a valid one.
Upload-time checks therefore defend against *mistakes*, and against a wrong
program causing effects before it stops. Memory safety is defended elsewhere,
by the interpreter checking each instruction as it executes, and that does
not move.

### Leaves the board

All of these are deleted, not kept behind a switch.

| Removed | Why it can go |
| --- | --- |
| Capability names, `CapabilityDescriptor` and every descriptor table | Names are for people; a bit says the same thing |
| `CAPS_QUERY` handling and the `CAPS_REPORT` encoder | Replaced by `TABLE_REPORT`, which copies a constant |
| The advertised-list search in `admit_module` | The call bits *are* what the product offers. "Advertised" and "supported" were two lists because one was a run-time value; with one constant there is nothing to intersect |
| `admit_module`'s own decode pass | `validate` already decodes every instruction |
| Admission before every `RUN` | It existed because the HAL's abilities could change after upload. A constant cannot. Program bytes are immutable between `PROGRAM_END` and the next `PROGRAM_BEGIN`, so one validation covers every run |
| `validate` inside `run_module`, `run_module_slice` and the re-validation in `run_admitted_module_slice` | The device validates once; the runtime executes |
| `BoardHal::capabilities()` and `CapabilitySet` | Replaced by an associated constant, `BoardHal::TABLE` |
| Per-pin structs, the per-HAL pin search, each HAL's `supports_mode` match and its `normalize_*_pin` and `normalize_*_bus` functions | One shared bit test; see below |
| Pin labels and notes | Host-only constant |
| Dispatch arms for capabilities the image does not offer | See below |

### Stays on the board

| Kept | Why |
| --- | --- |
| The interpreter's own checks on every instruction (decode bounds, stack bounds, types, handles, budget) | Memory safety and bounded execution must not depend on a check made elsewhere |
| The dispatch default arm | Free, and it makes "fails by construction" literal |
| The pin × mode bit test in the HAL | A computed pin cannot be checked anywhere else |
| Structural validation, one pass at `PROGRAM_END` and `STORE_PROGRAM` | See below |

**Dispatch by construction.** Each arm of `call` is guarded by a constant:
`CAP_I2C_OPEN if H::TABLE.has_call(CAP_I2C_OPEN) => …`. The guard is known
when the firmware is compiled, so an arm whose bit is clear is removed along
with the HAL code only it reached, and an arm whose bit is set costs nothing
extra at run time. A program that calls I²C on a board without I²C reaches
the default arm because no I²C code exists in the image. The hot loop gains
no check.

**The HAL's pin check is one bit test.** `board-vm-table` provides one
function for every HAL:

```text
pin_allows(pin: u16, mode) =
    pin < rows  and  bit (176 + 16·pin + mode) is set
```

| Outcome | Rule |
| --- | --- |
| `Ok` | The bit is set |
| `InvalidPin` | `pin >= rows`, or the row is all zero |
| `UnsupportedMode` | The row is not zero and the bit is clear (this includes `reserved` pins) |

The same shape serves buses: `bus_exists(kind, index)` is bit
`144 + 8·kind + index`. A token coming back from the runtime is narrowed with
a checked conversion before the test; one that does not fit is `InvalidPin`
(BVM14 records that three adapters narrow with `as u16` today).

What the HAL must still do itself:

| Check | Why it is not a bit |
| --- | --- |
| Map the pin number to the chip's port and pad | A lookup, not a permission |
| Parameter ranges: PWM duty and frequency, DAC value width, ADC resolution, bus speed, buffer lengths | Numbers, compared against the table's ranges |
| Run-time state: pin already open, controller busy, handle of the wrong kind | Changes while the program runs; `ResourceBusy` and the handle table |
| Hardware faults | `BoardFault` |

The HAL must not substitute another pin or mode for one it refuses.

### Structural validation stays

The validator stays in every live image and runs once per upload. It is not a
per-board build option.

1. **It cannot be separated from the call check for free.** To track stack
   depth the validator must know how many values each `CALL` pops and pushes,
   so it reads every call id regardless. Testing one bit at that point costs a
   few instructions and no RAM.
2. **It is what stops a wrong program before its first hardware effect.**
   Without it, a program with a stack error on one path, or a call the board
   lacks, runs until it reaches the fault. The interpreter stops it safely,
   but by then pins have been driven.
3. **Its cost is one pass, once.** What made admission expensive was the
   repetition (per run, and twice per upload) and the names. Both go.
4. **A build option doubles what must be verified.** Every property in
   section 6 would need to hold with and without it.
5. **It keeps a later speed-up possible.** A module the board itself has
   validated cannot overflow or underflow the stack, so the interpreter could
   skip its run-time `push` and `pop` depth checks for such modules. That is a
   separate change with its own measurements and its own argument that every
   array access stays in bounds. It is not part of BVM22, and it would be
   impossible if validation lived only on the host.

A board with too little memory for a live VM carries no validator: it is
ejected-only (section 4).

### What a wrong or hostile program can do

| Program | Today | BVM22 |
| --- | --- | --- |
| Calls a capability the board lacks | Refused at upload, no effect | Refused at upload, no effect |
| Overflows or underflows the stack on some path | Refused at upload | Refused at upload |
| Jumps into the middle of an instruction | Refused at upload | Refused at upload |
| Opens a constant pin or mode the array forbids | HAL error at run time | Our host refuses before upload; another host gets the HAL error at run time |
| Opens a computed bad pin | HAL error at run time | HAL error at run time |
| Calls what the chip can do but the product does not offer | Refused by the advertised list | Refused at upload; the code is not in the image |
| Memory safety of the board | Holds | Holds |

After a run-time fault the device closes every open handle, as it does today,
and reports `Faulted` with the bytecode offset.

`Runtime` used directly, without the device endpoint, executes without upload
validation, as `run_code` does now. Its callers are embedded images, whose
modules section 5 checks at build time.

## 3. Typed pins

### On the host

The host's `admit(table, module, policy)` runs the board's own `validate`
with the table's bits and limits first, then classifies every call that takes
a pin or a bus by the same forward analysis `native_c` ejection already uses
for `gpio.open`.

| The pin and mode at a call site are | Result |
| --- | --- |
| Constants whose bit is set, with a possible bus route | Proven |
| Constants the table forbids (no such pin, reserved, mode bit clear, no such controller, route not possible) | Refused, naming the pin by its header label and the modes it does accept |
| Not constants | Unknown |

A typed frontend ([BVM15](BVM15-board-vm-portable-development-and-shipping.md),
BVM18) reaches the same answers earlier, on source, from pin types generated
from the same table. The bytecode check is the one a frontend bug cannot
bypass.

| Policy | Unknown pin sites |
| --- | --- |
| `Interactive` (default for a live session) | Refused |
| `InteractiveDynamicPins` (a live session asks for it explicitly) | Accepted; the module is reported as "pins checked on the board" |
| `Shipping` (every eject) | Refused, with no opt-in |

Combinations (two opens of one pin, SDA and SCL on one controller) belong to
BVM18's resource plan and are checked on the host from the routes. A
`boot_strap` pin is accepted with a warning.

### On the board

Every call that takes a pin or a bus index makes the bit test of section 2
before touching hardware. A refusal ends the run `Faulted` with `InvalidPin`
or `UnsupportedMode`; nothing is undefined.

## 4. Protocol

### `TABLE_QUERY` and `TABLE_REPORT` replace `CAPS_QUERY` and `CAPS_REPORT`

| Type | Name | Direction | Payload |
| ---: | --- | --- | --- |
| `0x03` | `TABLE_QUERY` | host -> board | empty |
| `0x04` | `TABLE_REPORT` | board -> host | `TableReport` |

```
layout_version: u8
digest: u8[16]
bits: byte_array        # the bit array, uleb128 length then bytes
```

`CAPS_QUERY`, `CAPS_REPORT`, `CapsReport` and `CapabilityDescriptor` are
removed from BVM01 and from every codec; the two type numbers are reused.
What `CapsReport` carried is covered as follows:

| `CapsReport` field | Now |
| --- | --- |
| `board_id`, `runtime_id` | Already in `HELLO_ACK` |
| `max_program_bytes`, `max_stack_values`, `max_handles` | The table's numbers, found through the digest |
| `supports_store_program` and the `0x70xx` feature descriptors | Feature bits |
| Callable descriptors and their names | Call bits; names on the host |

The protocol version byte stays `0x01`: no version 1 has been released, so
this *is* version 1.

The device type asserts at compile time that the encoded `TABLE_REPORT` fits
`max_frame_payload`, so a board that cannot report its table does not build.

**The board reports the array, not only the digest.**

- It costs the board nothing new: the array is already in flash for the bit
  tests, and the handler copies it into a frame.
- A digest only says which table the firmware *claims*. The array is the
  constant the board actually tests against, so comparing it catches a board
  running one table while claiming another, before anything is uploaded
  instead of as a surprise refusal at upload.
- The host can say which bit differs.
- It fits one frame on every board in the tree (at most 193 bytes).

The digest stays because the array does not cover the numbers or the
host-only data, and because it is the registry key.

### Host clients

All of these change in the steps of section 7, with the boards.

| Layer | Clients | Change |
| --- | --- | --- |
| `board-vm-client`, `board-vm-host` (Rust) | The CLI and everything below | Send `TABLE_QUERY`, resolve through the registry, run `admit` |
| `board-vm-session` (the text-line program of BVM04h) | AWK and Lua (pure clients), Elixir through its NIF | The session resolves the table itself. `ok caps` becomes `board runtime table=<digest>`, the limits, and capabilities listed from the call bits with host-side names; `call <name>` is refused before assembly when its bit is clear. Clients change only where they parse `ok caps` |
| `board_vm_session::link` | The Ruby and Python SDKs, which build frames themselves and use the link for the exchange | Each SDK sends `TABLE_QUERY` and decodes `TABLE_REPORT`; the registry lookup and `admit` are the shared Rust ones, reached through the same native extension |
| `board-vm-language-core` | Bindings over its C interface | Resolves the table and exposes it as data |
| Own codecs | TypeScript, Go, C and C++, Java, C# | Drop the `CapsReport` codec, add `TableReport`; take the registry as data exported from `board-vm-targets` in the canonical encoding |

No client receives board-specific code. Each sees a table through the
registry interface.

### Errors

No new protocol error codes. A refused upload stays `InvalidBytecode`
(`0x0201`) with the offset of the refused instruction. If the board refuses a
module that the host's `admit` accepted, the host reports
`BoardTableDisagreement`, a fault in the board or the registry and not in the
user's program, and ends the session.

### A board too small for a live VM

A table whose execution bit is clear has no live image.

- **By construction.** The live device type asserts at compile time that the
  static RAM its buffers, stack and handle table need fits the table's
  `ram_budget_bytes`, and that the execution bit is set. A live image for a
  2 KB board does not build.
- **To the host.** A blank or ejected board speaks no protocol, so the user
  selects it by `board_id`, as with any flashing tool. The registry's
  execution bit says `EjectedOnly`; the host offers eject and refuses to open
  a live session. There is no stub firmware that answers for such a board.

## 5. Eject and embedded modules

| Form | Check at eject time | Bound to the table by |
| --- | --- | --- |
| Native C (`native_c`) | `admit(table, module, Shipping)`, then `native_c`'s own admission (BVM20) | Every call it emits must have its bit set; the generated C is built for that board |
| Embedded VM | `admit(table, module, Shipping)` | The artifact records the digest it was admitted against; the firmware asserts at compile time that it equals its own table's digest |
| Stored on device | The board's upload validation, as for any upload | A stored program is validated again at boot before it runs, since the firmware may have been replaced since it was stored |

An embedded image links no validator and no protocol endpoint. Its module was
checked on the host against the exact table the image is built from, and the
build fails otherwise. The artifact's existing `required_capabilities` list
is checked against the call bits.

## 6. Verification

### Properties

| # | Property | Method |
| --- | --- | --- |
| P1 | For every table and every module: host `admit` accepts ⇒ the board's upload validation accepts | Property test over generated tables and modules, against the real device with a fake HAL; plus every registry table |
| P2 | A module the board's validation accepts never returns `UnsupportedCapability`, `StackOverflow` or `StackUnderflow` when run | Property test; exhaustive for bounded code lengths |
| P3 | Under `Interactive` and `Shipping`, an accepted module never gets `InvalidPin` or `UnsupportedMode` from the HAL | Property test with a HAL that tests the same array |
| P4 | For every `u16` id: the validator accepts the call ⇔ the dispatch reaches a non-default arm ⇔ the call bit is set or the id is in `wide_calls` | Exhaustive: 65,536 ids for every registry table |
| P5 | For every pin `0..=65535` and every mode: `pin_allows` returns exactly what the table's source rows say, with the right one of `InvalidPin` and `UnsupportedMode`; likewise every bus kind and index | Exhaustive for every registry table, against an oracle written from the row definitions without the shared function |
| P6 | For any bytes at all: the board answers or stays silent per BVM01, executes at most the budget, closes its handles, and still answers `PING` | Fuzzing the device with raw frames, with modules mutated from ones the host refuses, and with modules that open pins, modes and buses whose bits are clear, constant and computed |
| P7 | Equal tables have equal encodings; different tables have different encodings; decode(encode(t)) = t | Property test; the encoding has no optional or reorderable part |
| P8 | The checked-in digest of every table equals the digest of its encoding | Unit test per descriptor crate, part of its package build |
| P9 | An image contains no HAL code for a call whose bit is clear | Symbol check on the linked target image |
| P10 | The host accepts a `TABLE_REPORT` ⇔ digest, `board_id` and every array bit agree with one registry entry | Property test: flip each bit of each registry array in turn; every flip is refused with that bit named |

P1 holds by construction for the structural part, because `admit` calls the
same `validate`. The test exists to catch drift: a host-only shortcut, a
difference between 64-bit and 32-bit `usize`, an array read differently on
the two sides.

### Solver use, where it is tractable

| Target | Encoding |
| --- | --- |
| Layout arithmetic: for every id below 128, every bus kind and index, and every pin and mode, the bit index is inside its own block, inside the array, never shifted out of range, and no two different questions share a bit | Bit-vector, with the pin number and the row count symbolic over all of `u16` |
| Table consistency: a `reserved` row has no mode bit; pull-up and pull-down imply input; every bus route names pins that exist; a bus's call bits are set only if such a controller exists; unnamed bits are zero; limits are within the runtime's | The array and numbers as constraints; the solver searches for a table the checker accepts that breaks a rule |
| The resource plan: no accepted plan opens one pin twice or routes a bus through pins outside one controller's set | Bounded number of opens |

Whole-program properties (P1–P3) stay with property tests and bounded
exhaustive enumeration; the generated source-bound evidence follows
[BVM11](BVM11-board-vm-ver-adoption-roadmap.md) BVM-VER-03 to -05.

### Fault injection

| Fault | Expected |
| --- | --- |
| A host that skips `admit` and sends modules `admit` refuses | The board refuses at upload or faults within budget; P6 |
| A board built from table B reporting table A's digest and B's array | The host refuses with `BoardTableBitsMismatch` before any upload |
| A board reporting A's digest and A's array while testing against B, B stricter | The board refuses the upload; the host reports `BoardTableDisagreement` and ends the session |
| The same, B looser | The host refuses what A forbids; nothing reaches the board |
| `TABLE_REPORT` truncated, with a wrong length, an unknown layout version, or a digest filed under another `board_id`; or `UnsupportedMessage` in its place | The host refuses with the error of section 1 |
| A registry file altered after export | Its digest no longer matches; refused |
| Every HAL method returning each `HalError` at each call | The run faults, handles are closed or kept for retry per BVM14, and the board recovers on `RESET_VM` |

Each injected fault has three assertions: it is injected, it is handled, and
the session or board recovers.

### Negative controls

Each must make a named test fail:

- one array bit flipped on the board side only, for a call bit (P1, P4), a
  pin-mode bit (P3, P5) and a bus bit (P5), with the reported array left
  correct;
- the same flips with the reported array following the board (P10);
- a dispatch guard removed (P4, P9);
- the validator's call-bit test removed (P2);
- `pin_allows` off by one row or one mode (P5);
- a call id at or above 128 added without a `wide_calls` entry (the dense-id
  test);
- a block width changed under the same layout version (the layout test);
- a digest left stale after a table edit (P8);
- the host choosing a table by `board_id` when the digest is unknown (the
  identity tests).

### Measurements

On the three BVM20 boards (ESP32 DevKit V1, Raspberry Pi Pico, Arduino Uno R4
WiFi, bench image and full image), before (step 0) and after (step 7), under
BVM20's rules: full runs only, 30 trials per cell, median, interquartile
range, minimum and maximum, evidence class device-instrumented, everything
the board sent kept.

| Measure | How |
| --- | --- |
| Flash and static RAM of the live image | Section sizes of the linked image |
| Flash attributed to: descriptor tables and names, per-pin structs and labels, per-HAL pin and bus checks, the admission scan, the validator, dispatch arms whose bit is clear | Symbol sizes; the difference between images built with and without each part |
| Bytes of the bit array, against the bytes of the descriptor tables and pin tables it replaces | From the linked images; the array sizes are those of section 1 |
| `TABLE_REPORT` payload bytes, against today's `CAPS_REPORT` (1,206 bytes for the full Uno, which cannot be sent) | From the wire and from the encoder |
| Upload latency on the device | Cycles from the `PROGRAM_END` frame being handed to the device to its response being encoded |
| Upload latency on the host | Wall clock from `PROGRAM_BEGIN` sent to `PROGRAM_END` acknowledged |
| Per-run overhead | BVM20's call region minus its effect region |
| Cost of one pin check | Cycles in `gpio.open` from entry to the backend call, before and after |
| Host admission time | Wall clock for `admit` on each module |

Modules: BVM20's three workloads, and one module at each board's
`max_program_bytes`, the validator's worst case.

Only the array and report sizes above are known now; they are computed from
the layout and the pin tables. No flash, RAM or time saving is claimed until
it is measured.

## 7. Migration

Each step is one pull request. Old code is deleted in the step that replaces
it. Steps 4 and 5 change the wire: between them the own-codec clients cannot
talk to a board, which is acceptable only because nothing is released.

| Step | Adds | Deletes |
| --- | --- | --- |
| 0 | Baseline measurements; the bench harness learns the upload, pin-check and attribution measures | — |
| 1 | `board-vm-table`: layout version 1, bit tests, canonical encoding, digest; the dense-id and layout tests; P5 and P7 on generated tables; the layout solver proof | — |
| 2 | A `BoardTable` and digest in each descriptor crate, the Uno's GPIO mode bits stated; HALs test `pin_allows` and `bus_exists`; `board-vm-targets` derives from the tables; P5 and P8 on real tables; the consistency solver check | Per-pin structs in firmware, per-HAL pin and bus checks, `board-vm-targets`' name lists |
| 3 | Host `admit` with policies and pin classification; P1 and P3 | — |
| 4 | **The cut, Rust side.** `validate` tests the call bit; `BoardHal::TABLE`; constant-guarded dispatch; one validation per upload; `TABLE_QUERY` / `TABLE_REPORT` in `board-vm-protocol`, the device, `board-vm-client`, `board-vm-host`, `board-vm-session` and its AWK, Lua and Elixir clients, the Ruby and Python SDKs over `board_vm_session::link`, and `board-vm-language-core`; the BVM09 corpus regenerated; P2, P4, P9, P10; the compile-time fit and limit assertions | `CapabilitySet`, `capabilities()`, `admit_module`, admission per `RUN`, the runtime's repeated validation, `CapabilityDescriptor`, the 27 descriptor tables, `CAPS_QUERY` / `CAPS_REPORT` |
| 5 | The own-codec clients (TypeScript, Go, C and C++, Java, C#): `TableReport` and the registry export | Their `CapsReport` codecs |
| 6 | Eject checks against the table; the embedded digest assertion; the live RAM assertion and `EjectedOnly` | — |
| 7 | Final measurements; the specifications below are rewritten | — |

## After the first release

From the first release on, boards exist that cannot be changed in the same
pull request as the host. A change to the table layout, to the meaning of any
bit, to `TABLE_REPORT`, or to anything else on the wire then needs an upgrade
path. This section states the minimum; it does not design one.

| Requirement | What already provides it | What a change must add |
| --- | --- | --- |
| Old and new are distinguishable | `layout_version` in `TABLE_REPORT` and in the digest; the protocol version negotiated in `HELLO` | A new number for every incompatible change. No bit is ever given a second meaning under an existing layout version |
| Refusal, never misreading | A host refuses a layout or protocol version it does not implement; a board refuses a version it was not offered | Tests that an old host and an old board each refuse the new form, kept as fixtures from the release they shipped in |
| Released tables stay known | The registry is keyed by digest | The registry keeps the table of every released image; removing one is a deliberate, announced act |
| A host can serve more than one release | — | For each supported older layout, the decoder and `admit` for it, or an explicit statement that the board must be updated first |
| A board in the field can get new firmware | [BVM17](BVM17-board-vm-durable-delivery.md) durable delivery and each target's upload route (BVM06, BVM14) | The update must not depend on the protocol feature being changed, and a failed update must leave a board that still answers `HELLO` and `TABLE_QUERY` |
| The user is told what to do | The refusal errors of section 1 | Each refusal names the board's version, the host's, and whether the fix is new firmware or a new host |

## What each specification changes

| Specification | Change |
| --- | --- |
| BVM00 | "Board Descriptor": the board reports a bit array and a digest; limits, names and details are resolved on the host. "Capabilities": fixed per firmware image |
| BVM01 | `0x03` / `0x04` become `TABLE_QUERY` / `TABLE_REPORT`; `CapsReport` and `CapabilityDescriptor` are removed; "Flow Control": the fit is a build-time assertion; host handling of reports |
| BVM02 | "Portable Capability IDs": the dense-id rule and `wide_calls`. "Validation": the last rule becomes "every call id has its bit set"; validation runs once per upload |
| BVM03 | "Capability Dispatch": constant-guarded arms. "Callable capabilities and admission": replaced by this document; one array, checked at `PROGRAM_END` and `STORE_PROGRAM`. HAL traits: `TABLE` replaces `capabilities()`; pin and bus checks are the shared bit tests |
| BVM04h | `ok caps` reports `table=<digest>` and takes names from the host; `call` is checked against the call bits before assembly |
| BVM06 | "The host must always use the actual board descriptor" becomes "the table whose digest and array the board reports". Target crates supply a `BoardTable`; `EjectedOnly` joins the eject policy |
| BVM09 | The frame corpus rows for `0x03` and `0x04` are replaced; the corpus is regenerated once, in step 4 |
| BVM14 | Capability mapping tests pin the array; the literal oracle rows (`gpio_open(6, Input)` and the rest) hold unchanged through the bit test; token narrowing is checked; the smoke procedure expects `TABLE_REPORT` in place of a descriptor count |
| BVM18 | The profile map is the table's pin rows, bus bits and ranges plus host-only labels and routes; "refresh its descriptor" becomes "verify its table" |
| BVM20 | Adds the upload, pin-check and attribution measures; the call region no longer includes per-run admission after step 4, so results before and after are reported separately |
