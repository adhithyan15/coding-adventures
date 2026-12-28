# BVM22 — Static capability tables

**Status:** proposed design, 2026-12-28. No implementation yet.
**Changes:** [BVM00](BVM00-board-vm-architecture.md),
[BVM01](BVM01-board-vm-protocol.md), [BVM02](BVM02-board-vm-bytecode-ir.md),
[BVM03](BVM03-board-vm-rust-runtime.md), [BVM06](BVM06-board-target-matrix.md),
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

BVM22 replaces the description with an **identity**. The board says which
table it was built from, in 16 bytes. The host looks the table up and does the
detailed checking, with names, pins and diagnostics, before anything is sent.
The board keeps only what protects it from a host it cannot trust.

```text
            one constant per firmware image (board descriptor crate)
                              BoardTable
                 ┌────────────────┴─────────────────┐
     compiled into the image                compiled into the host
                 │                                  │
  HAL: pin table (numbers only)         board-vm-targets: registry
  runtime: dispatch arms that exist       digest -> BoardTable
  device: one validation pass           board-vm-host: admit()
          at upload                       names, typed pins, plans,
  16-byte digest in CAPS_REPORT           diagnostics, eject checks
                 │                                  │
                 └──────── digest must match ───────┘
                    unknown or different: host refuses
```

## What exists today

Checked in the code at this branch's base:

| Where | What it does | Cost |
| --- | --- | --- |
| `board-vm-device` `admit_module` | Decodes every instruction and searches the advertised descriptor list for each call id, then asks the HAL's `CapabilitySet`, then calls `validate` | A second decode pass and a list search per call |
| `board-vm-device` `handle_run` | Runs `admit_module` again before every `RUN`, and at `PROGRAM_END` and `STORE_PROGRAM` | Inside BVM20's call region on every run |
| `board-vm-ir` `validate` | Stack depth on every path, jump targets, locals, constant pool, and the capability family of every call | One pass over the code |
| `board-vm-runtime` `run_module`, `run_module_slice` | Call `validate` again; `run_admitted_module_slice` compares the HAL's `CapabilitySet` and validates again if it differs | Repeated passes |
| `board-vm-runtime` `call` | A `match` on the capability id with an arm for every capability on every board; the default arm returns `UnsupportedCapability` | Arms for peripherals the board lacks may stay in the image |
| `board-vm-runtime` `push`, `pop` and the decoder | Check every instruction as it executes; `run_code` already runs unvalidated code | Hot path; this is what makes the interpreter memory-safe |
| `CAPS_REPORT` | Every descriptor with its name; the Uno R4 WiFi's 56 entries encode to 1,206 bytes against a 256-byte payload | Names and descriptors in flash; a report that cannot be sent |
| Board descriptor crates | Each pin carries `label` and `notes` strings next to the fields the HAL checks | Strings in flash that only a host reads |
| `board-vm-targets` | Host registry; repeats each board's capabilities as hand-written name lists | A second copy that can drift |

None of `board-vm-ir`, `board-vm-runtime` or `board-vm-device` contains
`unsafe` code.

## Decisions

| # | Question | Decision |
| --- | --- | --- |
| 1 | Where tables live and what identifies them | One `BoardTable` constant per firmware image, in the board's descriptor crate. Identity is `board_id` plus a 16-byte digest of the table's canonical encoding. The host refuses an unknown or mismatched identity |
| 2 | What leaves the board | Capability names, the descriptor list, the list search, the separate admission scan, admission before every `RUN`, the runtime's repeated validation, and pin labels. **Structural validation stays**, once per upload, and tests one mask bit per call while it is there |
| 3 | Typed pins | The table lists every pin with its modes and reservations. The host proves constant pin arguments and refuses computed ones unless the caller opts in. The HAL checks every pin against its own copy and returns an error |
| 4 | Protocol | No new message and no new wire grammar. `CAPS_REPORT` carries one `table.identity` descriptor in place of the callable descriptors. A board that cannot run uploaded bytecode omits `program.ram_exec` |
| 5 | Eject | Every eject form runs the host's admission against the same table and requires proven pins. An embedded image will not build for a table other than the one its module was admitted against |
| 6 | Verification | Host acceptance implies board acceptance, tested for every table; the board is fuzzed with what the host refuses; consistency and mask arithmetic go to a solver; faults are injected on both sides |
| 7 | Migration | Ten steps, each one pull request, measurement first and last |

## 1. The table and its identity

### One source

`BoardTable` is a constant in the board's descriptor crate (`board-vm-esp32`,
`board-vm-pico`, `board-vm-uno-r4`, …). These crates are `no_std` and already
build for both the target and the host. The firmware uses the constant
directly: the HAL checks pins against it and the runtime's dispatch is compiled
from it. The host registry depends on the same crates and reads the same
constant. There is no generated copy between the source and the board, so the
table the board enforces is the table that is hashed.

The types, the canonical encoding and the digest live in a new `no_std` crate,
`board-vm-table`. `board-vm-targets` remains the host registry and derives its
entries from the tables; its hand-written capability name lists are deleted.
Capability names come from one id-to-name map for BVM02's ids, compiled only
into hosts.

A table belongs to a *firmware image*, not to a circuit board. The Uno R4 WiFi
bench image and a full Uno R4 WiFi image share pins and differ in what they
offer, so they are two tables with two digests under one `board_id`.

```text
BoardTable
  board_id, runtime_id      strings, as in HELLO_ACK
  table_version: u16        a label for people; identity is the digest
  execution                 Live | EjectedOnly
  limits                    max_program_bytes, max_stack_values, max_handles,
                            max_frame_payload, supports_store_program,
                            ram_budget_bytes
  call_mask                 256 bits: bit n set means CALL id n has an arm
  wide_calls                sorted ids >= 0x100 (empty on every current board)
  features                  sorted protocol feature ids (0x7000..0x7FFF)
  pins                      sorted by number: number, modes, flags
  buses                     I2C, SPI, UART, CAN routes: controller and pins
  pin_labels                host only: number -> header label, notes
```

`pins` and `pin_labels` are separate constants so that firmware, which never
refers to the labels, does not link them.

### Identity

The canonical encoding follows BVM01's encoding rules (little-endian integers,
ULEB128 lengths, UTF-8 strings), starts with `"BVMT"` and a format byte, and
writes every field above in the order shown with every list sorted. The digest
is the first 16 bytes of SHA-256 over those bytes, computed with the
repository's own SHA-256.

The board does not hash anything. The digest is a constant checked in beside
the table. A test in the descriptor crate recomputes it and fails if they
differ, so a table edited without its digest does not pass its own package
build.

The digest is an integrity check against accident: stale firmware, a wrong
image, a registry from another commit. It is not authentication. A board that
lies about its digest only harms itself, as section 2 shows.

### What the host does with an identity

| The board reports | Host |
| --- | --- |
| A digest in the registry, with the same `board_id` and the same limits as the `CAPS_REPORT` header | Use that table |
| A digest not in the registry | Refuse: `UnknownBoardTable`. Offer nothing, upload nothing |
| A known digest under a different `board_id`, or header limits that differ from the table | Refuse: `BoardTableMismatch` |
| No identity descriptor, or more than one, or one that is not 32 lowercase hex digits | Refuse, unless the legacy path of section 4 applies |

The host never picks the nearest table, the newest table, or a table by
`board_id` alone.

A developer bringing up a board that is not yet in a released host passes its
table explicitly (`--board-table <file>`, the canonical encoding). The host
hashes the file and still requires the digest the board reports to match. That
is the only way to add a table at run time, and it keeps the client layers free
of board names: they see tables through the registry interface only.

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
| The board's reported identity | Integrity against accident | Authentication |

One consequence decides most of this section. A hostile host needs no invalid
program: every pin the board offers is already its to toggle with a valid one.
Upload-time checks therefore defend against *mistakes*, and against a wrong
program causing effects before it stops. Memory safety is defended elsewhere,
by the interpreter checking each instruction as it executes, and that never
moves.

### Leaves the board

| Removed | Why it can go |
| --- | --- |
| Capability names and the `CapabilityDescriptor` list | Names are for people; a 256-bit mask says the same thing in 32 bytes |
| The advertised-list search in `admit_module` | The mask *is* what the product offers. "Advertised" and "supported" were two lists because one was a run-time value; with one constant there is nothing to intersect |
| `admit_module`'s own decode pass | `validate` already decodes every instruction |
| Admission before every `RUN` | It existed because the HAL's abilities could change after upload. A constant cannot. Program bytes are immutable between `PROGRAM_END` and the next `PROGRAM_BEGIN`, so one validation covers every run |
| `validate` inside `run_module`, `run_module_slice` and the re-validation in `run_admitted_module_slice` | The device validates once; the runtime executes |
| `BoardHal::capabilities()` and `CapabilitySet` | Replaced by an associated constant, `BoardHal::CALLABLE` |
| Pin labels and notes | Host-only constant |
| Dispatch arms for capabilities the image does not offer | See below |

### Stays on the board

| Kept | Why |
| --- | --- |
| The interpreter's own checks on every instruction (decode bounds, stack bounds, types, handles, budget) | Memory safety and bounded execution must not depend on any validator, on the board or off it |
| The dispatch default arm | Free, and it makes "fails by construction" literal |
| The HAL's pin check against the numeric pin table | A computed pin cannot be checked anywhere else |
| Structural validation, one pass at `PROGRAM_END` and `STORE_PROGRAM` | See the next section |

**Dispatch by construction.** Each arm of `call` is guarded by a constant:
`CAP_I2C_OPEN if H::CALLABLE.contains(CAP_I2C_OPEN) => …`. The guard is known
when the firmware is compiled, so an arm the table does not offer is removed
along with the HAL code only it reached, and an arm the table does offer costs
nothing extra at run time. A program that calls I²C on a board without I²C
reaches the default arm because no I²C code exists in the image. The hot loop
gains no check.

### Structural validation stays, and why

The validator stays in every live image and runs once per upload. It is not a
per-board build option.

1. **It cannot be separated from the capability check for free.** To track
   stack depth the validator must know how many values each `CALL` pops and
   pushes, so it must look at every call id regardless. Testing one mask bit at
   that point costs a few instructions and no RAM. Moving that single test to
   the host saves almost nothing and gives up refusal at upload.
2. **It is what stops a wrong program before its first hardware effect.**
   Without it, a program with a stack error on one path, or a call the board
   lacks, runs until it reaches the fault. The interpreter stops it safely, but
   by then pins have been driven.
3. **Its cost is one pass, once.** What made admission expensive was the
   repetition (per run, and twice per upload) and the names. Both go.
4. **A build option doubles what must be verified.** Every property in section
   6 would need to hold with and without it.

This is revisited only if step 0's measurement shows the validator alone
exceeds 10% of a live image's flash on a qualified target. A board with too
little memory for a live VM is not such a target; it is ejected-only (section
4) and carries no validator at all.

### What a wrong or hostile program can do

| Program | Today | BVM22 | If validation also left the board (rejected) |
| --- | --- | --- | --- |
| Calls a capability the board lacks | Refused at upload, no effect | Refused at upload, no effect | Runs until that call, then `Faulted`; earlier effects happened |
| Overflows or underflows the stack on some path | Refused at upload | Refused at upload | Runs until that path, then `Faulted` |
| Jumps into the middle of an instruction | Refused at upload | Refused at upload | Executes whatever decodes there, within the board's offer, until halt, fault or budget |
| Opens a constant pin the table forbids | HAL error at run time | Our host refuses before upload; another host gets the HAL error | Same as BVM22 |
| Opens a computed bad pin | HAL error at run time | HAL error at run time | HAL error at run time |
| Calls what the chip can do but the product does not offer | Refused by the advertised list | Refused at upload; the code is not in the image | `UnsupportedCapability` at run time; the code is not in the image |
| Memory safety of the board | Holds | Holds | Holds |

After a run-time fault the device closes every open handle, as it does today,
and reports `Faulted` with the bytecode offset.

`Runtime` used directly, without the device endpoint, executes without upload
validation, as `run_code` does now. Its callers are embedded images, whose
modules section 5 checks at build time.

## 3. Typed pins

### In the table

Each pin entry holds a logical number (the value `gpio.open` takes), a set of
modes, and flags.

| Field | Values |
| --- | --- |
| `modes` | input, output, input with pull-up, input with pull-down, ADC, PWM, DAC, touch, interrupt |
| `flags` | `reserved`: never openable (the ESP32's flash pins 6–11). `boot_strap`: openable; the host warns |
| `buses` | For each I²C, SPI, UART or CAN controller, the pin sets it can be routed to |

A pin missing from the table does not exist.

### On the host

The host's `admit(table, module, policy)` runs the board's own `validate` with
the table's mask and limits first, then classifies every call that takes a pin
by the same forward analysis `native_c` ejection already uses for `gpio.open`.

| The pin and mode at a call site are | Result |
| --- | --- |
| Constants the table allows | Proven |
| Constants the table forbids (no such pin, reserved, mode not offered, bus route not possible) | Refused, naming the pin by its header label and the modes it does offer |
| Not constants | Unknown |

A typed frontend ([BVM15](BVM15-board-vm-portable-development-and-shipping.md),
BVM18) reaches the same answers earlier, on source, from pin types generated
from the same table. The bytecode check is the one that cannot be bypassed by a
frontend bug.

| Policy | Unknown pin sites |
| --- | --- |
| `Interactive` (default for a live session) | Refused |
| `InteractiveDynamicPins` (the caller asks for it) | Accepted; the module is reported as "pins checked on the board" |
| `Shipping` (every eject) | Refused, always |

Combinations (two opens of one pin, SDA and SCL on one controller) belong to
BVM18's resource plan and are checked on the host from `buses`.

### On the board

The HAL checks every pin argument against its numeric pin table before
touching hardware and returns `InvalidPin`, `UnsupportedMode` or
`ResourceBusy`. It must not substitute another pin or mode. Adapter tokens are
narrowed with a checked conversion; a token that does not fit is `InvalidPin`
(BVM14 records that three adapters narrow with `as u16` today). The run ends
`Faulted`; nothing is undefined.

## 4. Protocol

BVM01 keeps version 1, every message type and every payload grammar. The BVM09
frame corpus stays closed.

### The compact report

A BVM22 board answers `CAPS_QUERY` with an ordinary `CapsReport` whose
descriptors are:

| Descriptor | Flags | Name |
| --- | --- | --- |
| Each protocol feature the image has (`0x7001 program.ram_exec`, `0x7002 program.store`, …) | `protocol_feature` | As today |
| `0x7100 table.identity`, version = table format | `board_metadata` | The digest as 32 lowercase hex digits |

It contains no `bytecode_callable` descriptors. Its size no longer grows with
the board. The device type asserts at compile time that the encoded report
fits `max_frame_payload`, so a board that cannot answer `CAPS_QUERY` does not
build.

A new message type was rejected: every host codec would need a new payload
before any could use it, and an existing decoder reads this report unchanged.

### Compatibility

| Host | Board | Result |
| --- | --- | --- |
| BVM22 | BVM22 | Identity resolved through the registry |
| BVM22 | Older (callable descriptors, no identity) | Legacy path: the host uses the reported descriptors as it does today. Removed in step 10 |
| Older | BVM22 | The host sees no callable descriptors and offers no operations. It fails closed; the fix is a newer host |

The third row is the cost of this change. Sending both forms during a
transition is not possible for the board that prompted it: the Uno R4 WiFi's
callable descriptors do not fit one frame even with empty names (56 × 6 bytes
plus the header).

Host clients are updated before any board drops its descriptors: first the
shared session core that the Ruby, Python, Lua and other bindings call into
(`board-vm-language-core` on this branch), then the clients with their own
codecs (TypeScript, Go, C and C++, Java, C#). Each gets the registry as data,
exported from `board-vm-targets` in the canonical encoding, never as
board-specific code.

### Errors

No new error codes. A refused upload stays `InvalidBytecode` (`0x0201`) with
the offset of the refused instruction. If the board refuses a module that the
host's `admit` accepted, the host reports `BoardTableDisagreement`, a fault in
the board or the registry and not in the user's program, and ends the session.

### A board too small for a live VM

A table with `execution: EjectedOnly` has no live image.

- **By construction.** The live device type asserts at compile time that the
  static RAM its buffers, stack and handle table need fits the table's
  `ram_budget_bytes`. A live image for a 2 KB board does not build.
- **To the host.** A blank or ejected board speaks no protocol, so the user
  selects it by `board_id`, as with any flashing tool. The registry says
  `EjectedOnly`; the host offers eject and refuses to open a live session.
- **On the wire, if it answers at all.** An optional identity stub answers
  `HELLO` and `CAPS_QUERY` only. Its report has the identity descriptor and no
  `program.ram_exec`; `PROGRAM_BEGIN` gets `UnsupportedMessage`. Absence of
  `0x7001` already means "cannot run uploaded bytecode" in version 1.

## 5. Eject and embedded modules

| Form | Check at eject time | Bound to the table by |
| --- | --- | --- |
| Native C (`native_c`) | `admit(table, module, Shipping)`, then `native_c`'s own admission (BVM20) | The capability set it accepts must be inside the table's mask; the generated C is built for that board |
| Embedded VM | `admit(table, module, Shipping)` | The artifact records the digest it was admitted against; the firmware asserts at compile time that it equals its own table's digest |
| Stored on device | The board's upload validation, as for any upload | A stored program is validated again at boot before it runs, since the firmware may have been replaced since it was stored |

An embedded image links no validator and no protocol endpoint. Its module was
checked on the host against the exact table the image is built from, and the
build fails otherwise. The artifact's existing `required_capabilities` list is
checked to be a subset of the mask.

## 6. Verification

### Properties

| # | Property | Method |
| --- | --- | --- |
| P1 | For every table and every module: host `admit` accepts ⇒ the board's upload validation accepts | Property test over generated tables and modules, against the real device with a fake HAL; plus every registry table |
| P2 | A module the board's validation accepts never returns `UnsupportedCapability`, `StackOverflow` or `StackUnderflow` when run | Property test; exhaustive for bounded code lengths |
| P3 | Under `Interactive` and `Shipping`, an accepted module never gets `InvalidPin` or `UnsupportedMode` from the HAL | Property test with a HAL that checks the same table |
| P4 | For every `u16` id: the dispatch reaches a non-default arm ⇔ the mask contains the id | Exhaustive, 65,536 ids per registry table |
| P5 | For any bytes at all: the board answers or stays silent per BVM01, executes at most the budget, closes its handles, and still answers `PING` | Fuzzing the device with raw frames and with modules mutated from ones the host refuses |
| P6 | Equal tables have equal encodings; different tables have different encodings; decode(encode(t)) = t | Property test; the encoding has no optional or reorderable part |
| P7 | The checked-in digest of every table equals the digest of its encoding | Unit test per descriptor crate, part of its package build |
| P8 | An image contains no HAL code for a capability outside its mask | Symbol check on the linked target image |

P1 holds by construction for the structural part, because `admit` calls the
same `validate`. The test exists to catch drift: a host-only shortcut, a
difference between 64-bit and 32-bit `usize`, a table read differently on the
two sides.

### Solver use, where it is tractable

| Target | Encoding |
| --- | --- |
| Mask arithmetic: `contains` never shifts out of range and reads the right bit for every `u16` | Bit-vector |
| Table consistency: a reserved pin offers no mode; every bus route names existing pins with the needed modes; the mask holds a bus's call ids only if such a bus exists; limits are within the runtime's | The table as constraints; the solver searches for a table the checker accepts that breaks a rule |
| The resource plan: no accepted plan opens one pin twice or routes a bus through pins outside one controller's set | Bounded number of opens |

Whole-program properties (P1–P3) stay with property tests and bounded
exhaustive enumeration; the generated source-bound evidence follows
[BVM11](BVM11-board-vm-ver-adoption-roadmap.md) BVM-VER-03 to -05.

### Fault injection

| Fault | Expected |
| --- | --- |
| A host that skips `admit` and sends modules `admit` refuses | The board refuses at upload or faults within budget; P5 |
| A board reporting table A's digest while built from table B, B stricter | The board refuses the upload; the host reports `BoardTableDisagreement` and ends the session |
| The same, B looser | The host refuses what A forbids; nothing reaches the board |
| Identity descriptor missing, repeated, wrong length, upper-case, or for another `board_id` | The host refuses with the error of section 1 |
| `CAPS_REPORT` truncated, or header limits differing from the table | Refused |
| A registry file altered after export | Its digest no longer matches; refused |
| Every HAL method returning each `HalError` at each call | The run faults, handles are closed or kept for retry per BVM14, and the board recovers on `RESET_VM` |

Each injected fault has three assertions: it is injected, it is handled, and
the session or board recovers.

### Negative controls

Each must make a named test fail: one mask bit flipped in the board's copy
only (P1); a dispatch guard removed (P4, P8); the validator's mask test removed
(P2); a pin's mode changed in the HAL's copy only (P3); a digest left stale
after a table edit (P7); the host choosing a table by `board_id` when the
digest is unknown (the identity tests).

### Measurements

On the three BVM20 boards (ESP32 DevKit V1, Raspberry Pi Pico, Arduino Uno R4
WiFi), before (step 0) and after (step 10), under BVM20's rules: full runs
only, 30 trials per cell, median, interquartile range, minimum and maximum,
evidence class device-instrumented, everything the board sent kept.

| Measure | How |
| --- | --- |
| Flash and static RAM of the live image | Section sizes of the linked image |
| Flash attributed to: names and descriptors, pin labels, the admission scan, the validator, dispatch arms outside the mask | Symbol sizes; the difference between images built with and without each part |
| `CAPS_REPORT` payload bytes | From the wire |
| Upload latency on the device | Cycles from the `PROGRAM_END` frame being handed to the device to its response being encoded |
| Upload latency on the host | Wall clock from `PROGRAM_BEGIN` sent to `PROGRAM_END` acknowledged |
| Per-run overhead | BVM20's call region minus its effect region |
| Host admission time | Wall clock for `admit` on each module |

Modules: BVM20's three workloads, and one module at each board's
`max_program_bytes`, the validator's worst case.

No saving is claimed here. The spec predicts the direction only: the report
shrinks to a fixed size, per-run overhead loses a full admission, and flash
loses the names, the labels and the unreachable arms.

## 7. Migration

Each step is one pull request and leaves every board working.

| Step | Change | Behaviour |
| --- | --- | --- |
| 0 | Baseline measurements; the bench harness learns the upload and attribution measures | None |
| 1 | `board-vm-table`: types, mask, canonical encoding, digest; P4's mask half, P6; the bit-vector proof | None |
| 2 | A `BoardTable` and digest in each descriptor crate (ESP32, Pico, Uno R4 WiFi bench and full, then the rest); `board-vm-targets` derives from them; pin labels split out; P7; the table-consistency solver check | None on the wire |
| 3 | Host `admit` with policies and pin classification; P1 and P3 against the device as it is today | The host refuses more, earlier |
| 4 | `validate` takes the mask; `BoardHal::CALLABLE` replaces `capabilities()`; constant-guarded dispatch; P2, P4, P8 | Images shrink; refusals unchanged |
| 5 | Boards add the `table.identity` descriptor beside what they send now, where it fits; the session core resolves identities and refuses unknown ones; the registry export | New hosts use identity where present |
| 6 | The other host codecs (TypeScript, Go, C and C++, Java, C#) resolve identity | As step 5 |
| 7 | The device validates once per upload: no admission per `RUN`, no list search, no second decode | Per-run overhead drops |
| 8 | Boards send the compact report; the compile-time fit assertion; descriptor names leave the firmware | Older hosts fail closed |
| 9 | Eject checks against the table; the embedded digest assertion; the live RAM assertion and `EjectedOnly`; the optional identity stub | Eject refuses more, earlier |
| 10 | Final measurements; the legacy host path is removed; the specifications below are rewritten | — |

## What each specification changes

| Specification | Change |
| --- | --- |
| BVM00 | "Board Descriptor": the board reports an identity and limits; the capability list is resolved on the host. "Capabilities": fixed per firmware image |
| BVM01 | "CapsReport": the compact report and `0x7100 table.identity`; "Flow Control": the fit is a build-time assertion; host handling of identities |
| BVM02 | "Validation": the last rule becomes "every call id is in the board's mask"; validation runs once per upload |
| BVM03 | "Capability Dispatch": constant-guarded arms. "Callable capabilities and admission": replaced by this document; one list, checked at `PROGRAM_END` and `STORE_PROGRAM`. HAL traits: `CALLABLE` replaces `capabilities()` |
| BVM06 | "The host must always use the actual board descriptor" becomes "the table whose digest the board reports". Target crates supply a `BoardTable`; `EjectedOnly` joins the eject policy |
| BVM14 | Capability mapping tests pin the mask; token narrowing is checked; the smoke procedure expects the compact report in place of a descriptor count |
| BVM18 | The profile map is the `BoardTable`'s pins and buses plus host-only labels; "refresh its descriptor" becomes "verify its table identity" |
| BVM20 | Adds the upload and attribution measures; the call region no longer includes per-run admission after step 7, so results before and after are reported separately |

## Open questions

1. **Scope of "capability checks".** This design removes everything that costs
   and keeps one validation pass per upload on the board. If the intent was for
   the board to accept any bytes and fault at run time, the last column of the
   table in section 2 is what that buys and loses.
2. **Older hosts fail closed against new boards** from step 8. Nothing is
   released, so no longer transition is planned.
3. **Computed pins in a live session** are refused unless the caller opts in.
   The alternative is to accept them by default and rely on the HAL.
4. **The identity stub** for ejected-only boards is specified but optional.
   Whether to build one for the first `tiny` target is undecided.
