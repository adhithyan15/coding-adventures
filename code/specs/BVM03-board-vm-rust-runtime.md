# BVM03 - Board VM Rust Runtime

## Overview

The Board VM Rust runtime is the firmware-side implementation of the protocol
and bytecode interpreter. It is written as `no_std` Rust so the same core can
run on constrained microcontrollers and richer embedded platforms.

The runtime owns:

- protocol frame receive/send,
- bytecode upload buffers,
- bytecode validation,
- the interpreter loop,
- resource handle tables,
- dispatch from portable capability ids to board HAL traits,
- optional stored-program boot.

Board-specific crates provide the actual HAL implementation and flashing/eject
packaging.

## Layer Position

```
BVM01 protocol frames
        |
        v
board-vm-runtime
        |
        +--> BVM02 bytecode decoder/interpreter
        +--> handle table
        +--> capability dispatch
        |
        v
Board HAL adapter
        |
        v
Physical board peripherals
```

## Runtime Crates

| Crate | Purpose |
|---|---|
| `board-vm-protocol` | frame parser, payload encoder/decoder |
| `board-vm-ir` | bytecode module parser, decoder, validator |
| `board-vm-runtime` | VM state, run loop, capability dispatch |
| `board-vm-uno-r4` | Arduino Uno R4 / Renesas RA4M1 adapter |
| `board-vm-avr` | AVR/ATmega/ATtiny shared target support |
| `board-vm-arduino-uno-r3` | Classic Arduino Uno/Nano style ATmega328P adapter |
| `board-vm-arduino-mega-2560` | ATmega2560 adapter |
| `board-vm-mcs51` | 8051/MCS-51 shared target support |
| `board-vm-at89` | Atmel/Microchip AT89 8051-compatible adapter |
| `board-vm-rp2040` | RP2040 adapter |
| `board-vm-rp2350` | RP2350 Arm/RISC-V adapter |
| `board-vm-esp32` | ESP32 adapter |
| `board-vm-stm32-*` | STM32 family adapters |
| `board-vm-sam-*` | Atmel/Microchip SAM Arm Cortex-M adapters |
| `board-vm-mbed-*` | MBed-style board adapters |
| `board-vm-rust-backend-*` | Rust compiler/codegen support for targets without usable Rust support |

If classic AVR, ATtiny, or 8051 targets are awkward for Rust or too constrained
for the first vertical slice, the architecture still supports them. Missing Rust
compiler support is a backend task, not an exclusion criterion. The first
implemented board may be whichever hardware and Rust target are practical, but
the runtime cannot rely on assumptions that make `tiny` targets impossible.

See `BVM06-board-target-matrix.md` for target families, runtime profiles, and
backend policy.

## Memory Model

The runtime must run without heap allocation by default. Board ports choose
static buffer sizes at compile time:

```rust
pub struct RuntimeConfig {
    pub max_frame_payload: usize,
    pub max_program_bytes: usize,
    pub max_stack_values: usize,
    pub max_handles: usize,
    pub max_log_bytes: usize,
}
```

The runtime stores, in this order (`#[repr(C)]`):

```
stack_len: usize
stack: [Slot; max_stack_values]              8 bytes a slot
locals: [Slot; MAX_LOCALS]
handles: [HandleSlot; max_handles]
(cleanup flags, pending DNS exchange, the HAL)
stack_bytes: [ByteBuffer; max_stack_values]  the buffer of each Bytes slot
local_bytes: [ByteBuffer; MAX_LOCALS]
```

The frame and program buffers belong to the device layer (`board-vm-device`),
not to the runtime.

**Amended for [BVM27](BVM27-live-control.md).** The device's program buffer
becomes the **program arena**: one byte array per port, sized in that port's
`PORT_LIMITS`, that holds the loaded program, a staging upload beside it
while one is in progress, and later several programs (BVM27 1.4). The device
also holds the staging state (program id, declared length and CRC, bytes
received, the last accepted chunk), the slot table, and the **last-run
record** that `RUN_STATUS` reports (BVM27 2.3). None of it is the runtime's.
Today's device has one `program: [u8; MAX_PROGRAM_BYTES]` and no staging
state; W3 and W6b replace it.

The order is fixed because it is part of the interpreter's speed: the fields
the dispatch loop touches on every instruction come first and the 36-byte
side-table entries last. Left to the compiler, `stack_len` was placed after
the side tables, 1,512 bytes into the struct, beyond the 1,020-byte offset an
Xtensa load can encode, so every push and pop first built the field's
address; fixing the order cut a GPIO write in BVM20's `toggle` from 1,508 to
1,405 cycles on the ESP32.

A `Slot` is a `Value` without its `ByteBuffer`: the tag and a payload of at
most four bytes, eight bytes in all. A `Bytes` value keeps its tag in the slot
and its buffer in the matching side-table entry, at the same index. Storing
`[Value; N]` directly made every slot as large as `Value`'s biggest variant
(36 bytes), so every push, pop, `DUP` and `LOCAL_GET` moved 36 bytes, even for
a `bool`; on the ESP32 that cost about a third of the interpreter's time per
instruction (BVM21 profiling, 2026-12-28). `U8` and `U16` slots hold their
value zero-extended to 32 bits, so every integer slot has its payload at the
same offset and width, and reading one as a `u32` is one load whatever its
width; the value is always in range for its variant, because only `PUSH_U8`,
`PUSH_U16` and the conversion from `Value` create those slots. The
representation is internal: programs observe exactly the semantics of a
`Value` stack, which `tests/slot_model.rs` checks against an independent
`Vec<Value>` model.

The 32-bit binary operators and comparisons (`ADD_U32` … `LT_U32`) work in
place when both operands are integers: the result overwrites the lower
operand, the top slot is wiped, and the depth drops by one, which is exactly
the state "pop `b`, pop `a`, push the result" leaves. Any other case (fewer
than two slots, a non-integer operand) runs that pop, pop, push sequence
itself, so every error keeps its kind, its instruction offset and the stack
it leaves behind.

The same holds for the unary operators `NEZ_U32` and `BOOL_TO_U32`, which
rewrite the top slot where it is when it has the operand type, and for
`GPIO_WRITE`, which takes a handle under a bool with one check; any other
operands are popped one at a time (level first, then handle), as before.

The dispatch loop keeps the instruction offset and the budget meter in
locals and writes them back to the `RunCursor` once, when the slice ends; the
executed count is the number of instructions the slice decoded and ran, added
(saturating) to the cursor's count. `tests/cursor_exits.rs` pins down what a
caller observes for every ending:

| Ending | `cursor.ip` | `instructions_executed` |
| --- | --- | --- |
| `HALT`, `RETURN_TOP`, end of code | after the last instruction | includes it |
| budget exhausted at slice entry (zero budget) | unchanged | unchanged |
| budget exhausted after a backward jump | the jump's target | includes the jump |
| undecodable instruction | that instruction | excludes it |
| any other error | after the failing instruction | includes it |
| failed jump | after the jump, not its target | includes it |

The budget is checked only at check points, not before every instruction; see
[Instruction Budget](#instruction-budget) for the rule and the bound it gives.

With the cargo feature `hot-path-in-ram`, which a board crate enables, the
dispatch loop and the GPIO/time capability dispatch are placed in RAM on
chips that fetch flash through a cache (`.iram1.*` on Xtensa, `.data.*` on
Arm), and both are kept out of line, since a section belongs to a function
and an inlined copy runs from wherever its caller is. On the RP2040 the code
is copied from flash with `.data` at boot, and the linker reaches it through
Thumb long-branch thunks. From cached flash the loop's speed depends on which other code and
read-only data share its cache sets, which changes with anything else linked
into the image: on the ESP32 (32 KB two-way cache, 32-byte lines) identical
interpreter code measured 2,485 and 3,052 cycles per `toggle` write in two
images. The feature is off by default.

**Forced inlining is for release builds only.** The decoder, the value-slot
and stack helpers and the signature lookups are
`cfg_attr(not(debug_assertions), inline(always))`. `inline(always)` is obeyed
even without optimisation, where it copies a function into every caller and
shares nothing back: on the Uno R4 it grew the debug
`uno-r4-wifi-uart-server` from 170,584 to 250,724 bytes of flash in one commit,
past the sketch's 245,760. Release images are byte for byte what they were. A
new forced inline takes the same condition, and a change to inlining is
checked with a debug firmware link as well as a release measurement.

The cargo feature `meter-in-memory`, also off by default and also chosen by a
board crate, changes how the budget meter is compiled and nothing a program
or a caller can observe. It exists because the same source measured in
opposite directions on two CPUs; see
[Two compilations of one meter](#two-compilations-of-one-meter).

Side-table hygiene: a side-table entry is part of the VM's state only while
its slot is `Bytes`. When a `Bytes` slot is popped (taken, dropped, or
rejected as the wrong type) or a local holding bytes is overwritten, its
entry is wiped, so a program's bytes do not stay in the VM's memory after the
VM is done with them. A fresh run clears every local and its entry.

`run_module` and `run_module_slice` validate the complete instruction stream,
including branch targets landing on instruction boundaries, before execution.
`run_code` and `run_code_slice` accept raw byte slices and do not perform that
full validation scan. When an executed branch computes a target beyond the
slice, or its arithmetic underflows or overflows, raw-slice execution must
return `RuntimeErrorKind::InvalidBytecode`. A target equal to the slice length
remains valid and ends execution. Raw-slice execution does not prevalidate
untaken branch targets and does not promise to reject a target inside an
operand; callers that need those checks use the module APIs.

Boards with a heap may opt into dynamic buffers later, but tests must cover the
fixed-buffer path.

### Build-time placement

These buffers must never pass through a stack. `Runtime::new`,
`BoardVmDevice::new`, `DeviceStreamEndpoint::new` and each board crate's
descriptor function are `const fn`, so firmware declares the device as a
`static` that the image lays out:

```rust
static mut DEVICE: Device = BoardVmDevice::new(BOARD_DESCRIPTOR, Hal);
```

and sets the per-boot nonce at start with `set_board_nonce`, which changes
the nonce and no other descriptor field. Building the device at boot instead
(`STATE = Some(BoardVmDevice::new(..))`) makes the whole device a stack
temporary: on the ESP32 Arduino core that overflowed the 8 KB loop-task stack
and the board crash-looped, and the Uno R4 WiFi's main stack is 1 KB, where
the overflow would corrupt memory with no trap. A board's main-stack size is
therefore a property the port must know, alongside its RAM and flash.
`board-vm-device/tests/const_construction.rs` fails to compile if a
constructor stops being `const`.

## HAL Traits

The runtime should depend on narrow traits rather than a specific embedded HAL.

```rust
pub trait Transport {
    fn read_byte(&mut self) -> nb::Result<u8, TransportError>;
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), TransportError>;
}

pub trait Gpio {
    fn open(&mut self, pin: PinId, mode: GpioMode) -> VmResult<HandleToken>;
    fn write(&mut self, token: HandleToken, level: Level) -> VmResult<()>;
    fn read(&mut self, token: HandleToken) -> VmResult<Level>;
    fn close(&mut self, token: HandleToken) -> VmResult<()>;
}

pub trait Clock {
    fn now_ms(&self) -> u32;
    fn sleep_ms(&mut self, ms: u16) -> VmResult<()>;
}

pub trait ProgramStore {
    fn is_available(&self) -> bool;
    fn write_slot(&mut self, slot: u8, module: &[u8]) -> VmResult<()>;
    fn read_slot(&mut self, slot: u8, out: &mut [u8]) -> VmResult<usize>;
    fn boot_slot(&self) -> Option<u8>;
}
```

The current no-heap Rust HAL exposes this first tranche as
`BoardHal::store_program(program_id, slot, boot_policy, module)`. Board adapters
may lower that protocol-level request into their existing bounded storage writes,
while leaving language frontends as thin builders for the `STORE_PROGRAM` frame.
The same storage metadata surface exposes `BoardHal::storage_size(region)`, so
bytecode can ask for a region's advertised capacity without duplicating
EEPROM/data-flash constants in language SDKs.

The first network tranches keep the same no-heap shape: `network.tcp.open` and
`network.udp.open` accept an interface id, an IPv4 address encoded as a `u32`,
and a remote port, then return a portable socket handle. `network.tcp.write`,
`network.tcp.read`, `network.tcp.close`, `network.udp.write`,
`network.udp.read`, `network.udp.available`, and `network.udp.close` operate
on those handles and delegate to narrow `BoardHal::network_tcp_*` and
`BoardHal::network_udp_*` hooks. Host SDKs build bytecode for these calls;
board ports decide when a concrete backend can actually drive a WiFi or
Ethernet module.
`network.tcp.connected` is the first socket-control follow-up: it accepts an
existing TCP handle and returns a boolean connection status without consuming
that handle. `network.tcp.available` extends the same bounded control shape for
read readiness: it accepts an existing TCP handle and returns whether the
backend has at least one byte ready to read without consuming the handle.
`network.udp.available` mirrors that bounded control shape for UDP: it accepts
an existing UDP handle and returns whether the backend has a packet or byte
ready to read without consuming the handle.
`network.udp.write_bytes` and `network.udp.read_bytes` add bounded UDP payload
I/O over that same persistent handle shape. The write operation accepts a UDP
handle plus a `ByteBuffer` and returns unit after delegating to
`BoardHal::network_udp_write_bytes`; the read operation accepts a UDP handle
plus a requested byte count and returns a `ByteBuffer` from
`BoardHal::network_udp_read_bytes`. These operations are the transport-side
counterpart to the DNS query/response message payload tranches, without moving
DNS policy or message parsing into language frontends.

WiFi association control uses the same bounded data path as storage and bus
transfers. `network.wifi.associate` accepts an interface id, SSID bytes, and
passphrase bytes, then returns a backend-defined status byte. `network.wifi.status`
returns that status byte without changing the association, while
`network.wifi.disconnect` drops the association for the selected interface.
The first tranche intentionally keeps credentials in `ByteBuffer` operands so
language frontends stay thin over Rust-owned bytecode assembly and board ports
can later decide whether to swap in a credential-store handle.

DNS resolution is the first hostname-oriented network tranche. `network.dns.resolve`
accepts an interface id plus hostname bytes and returns an IPv4 address encoded
as a `u32`. The VM keeps the operation transport-neutral and delegates the
actual resolver policy to the board adapter through `BoardHal::network_dns_resolve`,
so frontends can keep emitting bounded bytecode while board ports decide whether
to use WiFi firmware DNS helpers, a later DNS message stack, or cached entries.
`network.dns.set_server` is the first DNS client-policy follow-up: it accepts
an interface id plus a resolver IPv4 address encoded as a `u32`, then delegates
to `BoardHal::network_dns_set_server` without changing the `network.dns.resolve`
operand shape. Board ports may map it to firmware resolver configuration,
ignore it when the active link owns resolver policy, or cache it for a later
bounded DNS message stack.
`network.dns.query` is the first bounded DNS message-payload tranche: it accepts
a DNS transaction id plus hostname bytes and returns a standard recursive
A-record query message in a `ByteBuffer`. It is implemented in the Rust runtime
instead of a board adapter hook so frontends and board ports can share the same
wire payload before later tranches add UDP transport and response parsing.
`network.dns.response_ipv4` is the matching bounded response-payload tranche:
it accepts the expected transaction id plus DNS response bytes, validates the
response envelope, skips question records, and returns the first IPv4 A-answer
as a `u32`. It remains a Rust-runtime operation so UDP transport can be layered
later without duplicating DNS message parsing across language frontends or board
ports.
`network.dns.exchange_udp` is the first bounded DNS-over-UDP transport tranche:
it accepts an interface id, resolver IPv4 address, transaction id, hostname
bytes, and requested response length, builds the standard A-record query in the
Rust runtime, opens UDP port 53 through the board adapter, writes the query,
reads a bounded response `ByteBuffer`, and closes the UDP handle. Response
parsing remains separate through `network.dns.response_ipv4` so resolver
policy, retry/backoff, and larger multi-packet DNS behavior can land as later
thin host/runtime layers instead of being duplicated in language frontends.
`network.dns.exchange_udp_retry` is the first retry-policy follow-up for that
same bounded transport path. It adds a total attempt count and millisecond
backoff operand, retries transient UDP exchange failures inside the Rust
runtime, sleeps between failed attempts through the board HAL, and still returns
raw DNS response bytes for the separate parser.
`network.dns.exchange_udp_fallback` adds the resolver-fallback policy layer for
the same bounded DNS-over-UDP exchange. It accepts primary and fallback resolver
IPv4 operands, applies the bounded retry/backoff loop to each resolver, falls
through only after transient primary transport failures, and still returns raw
DNS response bytes for `network.dns.response_ipv4`.

Both are the only capabilities that loop and sleep inside one call, so both
are bounded by their arguments before anything is opened ("Instruction
Budget", "The wall-time bound"). With `exchanges = attempts * resolvers`
(one resolver, or two with fallback):

| Refused with `InvalidBytecode`, no socket opened, nothing slept, when |
| --- |
| `attempts = 0` |
| `exchanges > 8` (`MAX_DNS_EXCHANGES_PER_CALL`) |
| `(exchanges - 1) * backoff_ms > 65,535` (`MAX_CALL_SLEEP_MS`) |

The sleeps counted are the most the call could make (one between any two
exchanges, including the one between the primary and the fallback
resolver), so the answer depends only on the arguments. For the fallback
capability the whole call is counted, not each resolver's share.

The rule and its two constants are defined once, in `board-vm-ir`
(`dns_call_wait_is_bounded`), which both sides of the wire already depend
on. The runtime applies it when the call executes. `board-vm-host`'s
program writers for these two capabilities apply the same function when
they write the program and return `HostError::ProgramTooLarge`, so a host
built from this repository does not emit a call that the board would
refuse. A test in each crate compares its behaviour with the rule written
out in 64-bit arithmetic for every argument.

`HandleToken` is private to the board adapter. The portable VM only sees compact
`Handle` ids.

## Capability Dispatch

The interpreter dispatches `CALL_U8` and `CALL_U16` through a capability table.

```
CALL_U8 0x01 -> gpio.open
CALL_U8 0x02 -> gpio.write
CALL_U8 0x10 -> time.sleep_ms
CALL_U8 0x3a -> network.tcp.open
CALL_U8 0x3e -> network.udp.open
CALL_U8 0x42 -> network.wifi.associate
CALL_U8 0x45 -> network.dns.resolve
CALL_U8 0x46 -> network.tcp.connected
CALL_U8 0x47 -> network.udp.available
CALL_U8 0x48 -> network.dns.set_server
CALL_U8 0x49 -> network.tcp.available
CALL_U8 0x4a -> network.dns.query
CALL_U8 0x4b -> network.dns.response_ipv4
CALL_U8 0x4c -> network.udp.write_bytes
CALL_U8 0x4d -> network.udp.read_bytes
CALL_U8 0x4e -> network.dns.exchange_udp
CALL_U8 0x4f -> network.dns.exchange_udp_retry
CALL_U8 0x50 -> network.dns.exchange_udp_fallback
```

Each handler:

1. Checks stack types and count.
2. Pops arguments.
3. Resolves portable handles to board tokens.
4. Calls the HAL trait.
5. Pushes the result, if any.
6. Converts HAL errors into portable VM errors.

Board ports may omit handlers for unsupported capabilities. The descriptor must
match the registered handlers.

### Callable capabilities and admission

> Proposed change: see [BVM22](BVM22-static-capability-tables.md), which replaces the reported capability list with a 64-bit feature set in `HELLO_ACK` and host tables keyed by board id.

A capability id is **callable** on a board only if the board's HAL has the
call's feature: `validate` is given `BoardHal::FEATURES`, a constant of the
image (the `dns.exchange_udp*` calls need `udp` as well as `dns`). Since
[BVM22a](BVM22a-feature-slots-and-images.md) step 3.1c there is no second,
"advertised" list to intersect with: the `DeviceDescriptor`'s capability list,
which `CAPS_REPORT` carries, must list the calls the set has and no others,
and each board crate tests that it does. Two tables list fewer (the loopback
simulator omits `time.now_ms`; a qualification station omits the `dns` calls
its model does not implement).

The device MUST refuse a module unless every capability id named by every
`CALL_U8` and `CALL_U16` instruction in its code is callable, including calls
that no execution would reach.

The check is made once per upload, at `PROGRAM_END`. What a board can run
cannot change afterwards, and the device keeps a nonzero program length only
while the validated bytes are in its buffer, so `STORE_PROGRAM`, `RUN` and
background slices do not repeat it. The runtime's `run_module` and
`run_module_slice`, which a board may call with no device in front, validate
on every call. A refusal happens before the program makes any HAL call. The
device answers it with `InvalidBytecode` (`0x0201`), the code v1 devices
already use for an unsupported capability, with the message `capability not
callable on this board` and `bytecode_offset` naming the first refused call.
The check fails closed: if the module cannot be parsed or its code cannot be
decoded to the end, the calls are unknown and the module is refused with
`InvalidBytecode`.

## Handle Table

The handle table maps portable handles to board resources:

```rust
pub struct HandleSlot {
    pub generation: u8,
    pub kind: HandleKind,
    pub token: HandleToken,
    pub open: bool,
}

pub struct Handle {
    pub index: u8,
    pub generation: u8,
}
```

Generation counters reject stale handles after slot reuse, but an eight-bit
generation is not globally unique across unbounded reuses. Handle values are
copyable on the VM operand stack and into locals (`LOCAL_SET`), so a
successful typed close must revoke every remaining active-stack alias and every
local alias of that exact `(index, generation)` before the slot can be reused.
Revocation replaces each matching value with the reserved invalid generation
`0`; newly allocated handles always begin at a nonzero generation. (Locals were
added after this rule was first written, and until 2026-12-28 only the stack
was revoked: a handle kept in a local could match a new, unrelated handle
after 255 reopens of its slot. `tests/slot_model.rs` holds the regression
test.) The close operation's own popped value is already absent
from the active stack. Unrelated values and handles must remain unchanged.

A failed typed HAL close leaves the handle slot and all remaining aliases
unchanged, preserving the runtime's ownership and retry behavior. Alias
revocation is bounded by the configured operand-stack capacity plus
`MAX_LOCALS` and happens only after the HAL close succeeds. This protects
copies retained inside the active VM stack and the locals; it does not enlarge the generation counter or promise global
uniqueness for values retained outside the runtime.

The public runtime oracle must execute real bytecode through `Runtime::run_code`
across 256 allocations traversing all 255 nonzero handle generations, with
generation 1 repeated: retain a generation-1 alias, close and reopen the same
slot through generation 255, then allocate generation 1 again. The stale alias
must return `HandleNotFound` before a HAL close side effect; an independent HAL
event ledger must record each close attempt before any lookup/failure, show 256
successful opens and exactly 255 close attempts, and leave the new
generation-1 resource live. A follow-up public close through that surviving
handle must release token 256 exactly once. A separate injected HAL-close
failure must leave the remaining stack alias and unrelated live resource
usable for a later public retry. The private finite alias-mask oracle also
checks a same-index/different-generation handle, a different-index handle,
scalars, and an exact alias outside `stack_len`; only exact aliases within the
active stack prefix are tombstoned. Do not use private-state tests as the only
runtime evidence. These finite tests do not establish behavior after arbitrary
external copies or eliminate the documented 8-bit wrap limit.

Because the generation field is eight bits, numeric handle values do not have
global identity across unbounded slot reuse, especially for copies retained
outside the active runtime. The close rule above revokes active VM-stack aliases
on each successful typed close; it does not make generation values globally
unique. `RESET_VM` clears the VM stack and advances generations once for the
cleanup attempt.

When a program ends:

- Interactive runs close non-persistent handles unless `keep_handles_after_run`
  was requested.
- Stored programs keep handles until they halt, fault, or are stopped.
- `RESET_VM` closes all handles.

A **live device does not load** a module flagged
`FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES` ([BVM27](BVM27-live-control.md)
1.9). Such a module needs an entry depth of 1; a commit releases everything
and empties the stack, so on a live device it could only be refused at every
`RUN`. The board refuses it at `PROGRAM_END` with `InvalidProgram`, and the
host's admission refuses it before upload. The flag stays meaningful to a
`Runtime` used directly.

`RESET_VM` is fallible. It clears interpreter execution state and attempts to
close every runtime-owned GPIO, TCP, and UDP resource. A successful HAL close
releases that resource and invalidates its portable handle. If a close returns
an error, the runtime retains that token and kind for a later reset retry, but
does not permit bytecode execution while any close is still pending. Reset
continues attempting other closable resources after the first error and reports
the first failure. A failed reset must not be acknowledged as STOPPED, start a
new run, or request a bootloader reboot. A later reset may retry retained
resources; successful closes are never repeated.

The short-lived UDP socket used by `network.dns.exchange_udp` is also runtime
owned until its close succeeds. If DNS I/O and socket close both fail, the I/O
error is reported first while the socket remains in cleanup custody; retry and
fallback attempts stop until a successful reset releases it.

The `BoardHal` close contract is that `Ok(())` means the resource is released
and `Err(_)` means the resource remains owned by the HAL and can be retried.
GPIO and TCP/UDP socket handles have matching close operations. The current
I2C, SPI, UART, and CAN open hooks return bus identifiers but have no matching
close hooks; those identifiers are borrowed bus references in this tranche,
not resources whose release is guaranteed by RESET_VM. This boundary must be
revisited if an adapter makes one of those opens acquire owned state.

Portable handles and advertised handle counts use `u8` fields. Runtime tables
therefore admit at most 255 simultaneously open handles (indices 0 through
254); larger compile-time arrays do not extend the usable table and must not
cause token acquisition without a representable handle. Board descriptors
advertise the same effective capacity.

## Main Loop

The firmware main loop is transport-driven, and it is the same loop on every
port ([BVM27](BVM27-live-control.md) 2.1):

```
firmware loop:
  loop:
    endpoint.poll(&mut device)        # the only entry point
    port housekeeping (LED matrix refresh, watchdog service)

endpoint.poll:
  1. read the bytes that are ready, stopping at the first frame delimiter
     and after at most wire_bytes bytes; if a frame is complete:
       decode it and validate its CRC
       admit only a nonzero-ID host request before dispatch
       dispatch it and write its response
  2. if a run exists, run one slice;
     if the run ended and a RUN request is waiting for it, write its report
```

**Step 2 happens in every poll, whatever step 1 returned**: no byte, a
frame, a malformed frame, a read error or a failed write. `poll` returns
what happened for the firmware to count or show; it never returns before the
slice. A foreground `RUN` creates the run and returns to the loop, so the
board reads its transport between slices of a foreground run exactly as it
does for a background one, and `STOP` is served in both.

A board whose `PORT_LIMITS.background_runs` is false does not advertise the
`background_runs` feature (BVM22 bit 21) and answers a `RUN` with the
`background_run` flag with `UnsupportedCapability`. While a foreground run
is in flight every request except the control requests is answered `Busy`
(BVM01). The board request admission check rejects zero request IDs,
response-direction flags, and known board-to-host message tags before
command dispatch, with no response frame and no protocol or VM state
changes.

The generic `DeviceStreamEndpoint` owns a fixed-capacity wire buffer and
retains an incomplete zero-terminated COBS frame between calls. It reads
only through the transport's `try_read_byte()`, which does not wait; there
is no blocking read. `poll` returns with nothing dispatched when no byte is
ready or when the available bytes end before a frame delimiter, preserving
partial bytes for the next poll. It dispatches at most one complete frame
per call, so a continuously ready transport cannot starve the run or the
firmware loop.

`serve_one`, `serve_available`, `poll_background`, the transport's
`read_byte` and the blocking default body of `try_read_byte` are **removed**
(they exist in `board-vm-device` at the time of this amendment; BVM27's W6a
deletes them). A firmware loop cannot serve without also driving runs, and
cannot block in a read.

The transport contract covers both directions (BVM27 2.3, checked on
hardware by BVM14):

| | Rule |
| --- | --- |
| Read | `try_read_byte` does not wait. An error is "no byte" for this poll |
| Write | `write_all` and `flush` return within the port's `write_deadline_ms`, written or not. Past the deadline the rest of the response is dropped and counted, and the loop goes on. If part of the frame was written, the endpoint writes one `0x00` delimiter before its next response |
| Disconnect | Reads and writes fail at once; runs continue |
| Flood | Bytes without end are read a bounded number per poll; runs continue; memory is fixed |
| Unread bytes | The transport holds `rx_buffer_bytes` and then does what the port's `rx_overflow` says |

The receive buffer is bounded by its compile-time capacity, including the
terminating zero. A frame that cannot fit returns `IncomingWireFrameTooLarge`
and is discarded through its next zero delimiter before a later frame can be
accepted. A zero-capacity wire buffer rejects input without indexing it.

## Instruction Budget

Every run has an instruction budget, so that no program can keep the board
from its host for ever. The budget is enforced at **check points**, not before
every instruction.

### Why not every instruction

Comparing and decrementing a counter before each instruction is the obvious
design, and the runtime used it. Measured on the ESP32 DevKit V1 (embedded
build, median CPU cycles between two pin writes of the `toggle` loop) it cost
about 46 of 1,380 cycles per lap. A loop is the only thing that can run for
ever, so the check only has to happen where a loop closes.

### Check points

BVM02 has exactly one way to move to a lower code offset: a taken `JUMP_S8`,
`JUMP_IF_FALSE_S8` or `JUMP_IF_TRUE_S8` with a negative offset. There are no
bytecode subroutines (`CALL` invokes a board capability and returns to the
next instruction), no indirect jumps and no exception handlers. A slice has
three kinds of check point:

1. **Slice entry**, before the first instruction.
2. **Immediately after a taken jump whose offset is negative.** The jump has
   executed: its condition is popped, the instruction is counted and the
   instruction offset is its target.
3. **Immediately after a capability call that may have waited returns
   successfully.** The call has executed and is counted; the instruction
   offset is the instruction after it.

Check points 1 and 2 bound how many instructions a slice executes. Check
point 3 bounds how long it can take. Without it a program that never jumps
backward is one uninterrupted slice, and its calls can wait: `PUSH_U16 65535`
followed by `DUP; CALL time.sleep_ms` repeated sleeps for 65.5 seconds every
three bytes, about 49 hours in an 8 KB program. A device that runs its
background work between two looks at the transport would not answer `STOP`,
`RESET_VM` or `PING` in that time.

A capability **returns at once** when it only reads or writes a register.
There are five, and they are what a tight loop is made of:

| Capability | Why it cannot wait |
| --- | --- |
| `gpio.open`, `gpio.write`, `gpio.read`, `gpio.close` | pin registers |
| `time.now_ms` | reads a counter |

**Every other capability may wait** and is a check point: `time.sleep_ms`;
the converters and buses (`pwm`, `adc`, `dac`, `i2c`, `spi`, `uart`, `can`,
the LED matrix); the clock, watchdog and storage calls; and every `network.*`
call. Some of these are quick on some boards. The rule lists the calls that
never wait rather than the ones that do, so that a capability added later is
a check point until it is shown to belong in the table: an unclassified
capability costs one comparison, never the bound.

A call that fails ends the slice with its error, as before; it is not a
check point.

**The wall quantum ([BVM27](BVM27-live-control.md) 2.2).** A slice is given
two limits by its caller: an instruction limit and a wall-time limit. Check
point 3 also ends a slice whose wall limit has passed: after a waiting call
returns, the slice ends if the instructions it has executed are at least
its instruction limit, **or** `now_ms - slice_start >= wall_ms`. That is one
clock read, one subtraction and one comparison per waiting call; check
point 2 is unchanged and a pin loop pays nothing per lap.

Slice entry does two things, in this order: it first **continues an owed
sleep** (below, "The wall-time bound"), ending the slice at once if the
sleep is still not complete; then it tests a zero instruction limit.

The test is the sign of the offset, not the target. Offset `-1` targets the
jump's own operand byte, which is ahead of where the jump started, but it is
treated as backward like every other negative offset: one comparison against
zero, erring on the side of checking. A conditional jump that is not taken is
not a check point, whatever its offset.

At a check point the slice stops with `BudgetExceeded` when both hold:

- the instructions this slice has executed are at least its budget, and
- code remains (the instruction offset is below the code length).

At slice entry nothing has executed, so only a zero budget stops there: a zero
budget still executes no instructions. A slice that starts at or past the end
of its code is `Halted`, as before.

### The bound

Let `L` be the length of the code in bytes and `b` the slice budget. Then the
number of instructions `E` the slice executes satisfies:

| budget | bound |
| --- | --- |
| `b = 0` | `E = 0` |
| `b >= 1` | `E <= b - 1 + L` |

Proof. Call the instructions executed between two consecutive check points a
*block*. Check point 3 only ever ends a block early, so it is enough to
consider check points 1 and 2. Inside a block no taken jump has a negative offset, so each
instruction continues at a higher offset than its own: a fall-through goes to
`next_ip`, and a taken jump with offset `>= 0` goes to `next_ip` or beyond.
The instructions of a block therefore start at strictly increasing offsets,
all below `L`, so a block has at most `L` instructions. The last check point
that did not stop the slice saw fewer than `b` instructions executed, at most
`b - 1`; at most one block of at most `L` instructions follows it. ∎

A block that ends in a backward jump is shorter than `L` by at least one
(the jump is two bytes), so a slice that ends in `BudgetExceeded` has executed
at most `b + L - 2`. The table's bound is the one that holds for every ending.

### The wall-time bound

Let `b >= 1`. A slice makes **at most one waiting call after its budget is
reached**: the first call that may wait and returns with at least `b`
instructions executed ends the slice, unless it was the program's last
instruction, in which case the program has ended. With `b = 1` the budget is
reached by the first instruction, so the slice makes at most one waiting
call in all.

So the time a budget-1 slice takes is at most the time of `L` instructions
of pure dispatch plus the longest single capability call. What one call can
take is the second half of the bound, and it has two parts.

**Amended for [BVM27](BVM27-live-control.md) 2.2: a sleep yields.** The
65.535 s term below is what one capability call may sleep **in total**; it
is no longer what one slice may take. `time.sleep_ms(d)` with
`d <= poll_interval_ms` is one HAL sleep. A longer sleep is an **owed
sleep**, kept in the run cursor (the clock when the call began, `d`, the
call's offset): each slice sleeps at most one `poll_interval_ms` of it and
ends, and the next slice continues it, until the board's clock says `d` has
passed. So for a slice that ends in `time.sleep_ms`, the sleeping part of
the bound becomes `poll_interval_ms`. BVM27 2.5 states the stop bound for
each port, with `W` the longest waiting call of that port; this document's
table below remains the audit of what one capability call may do.

BVM27 makes `time.sleep_ms` yield and nothing else. The backoff sleeps
inside the two DNS retry calls are **not** split: such a call can still
hold a slice for up to 65.535 s plus its reads, and that time is part of
`W` for a port that advertises those calls. A port cannot be qualified for
a `stop_latency_ms` smaller than its `W`, so a port that offers the DNS
retry calls must either state that latency or have the backoff made to
yield first. This is an open item against BVM27, not a settled design.

Because an owed sleep completes only when the clock says so, a clock that
does not move would hold a run for ever. A run therefore faults with
`ClockStuck` (reported as `BoardFault`, "board clock is not advancing", and
released as any fault) when, while the clock reading does not change, it
either requests more than `2 * poll_interval_ms` of sleep from the HAL, in
sleeps of any length, or executes more than the port's
`STUCK_CLOCK_INSTRUCTIONS` instructions. The second test needs no sleep: no
program executes more than the port's `peak_instructions_per_second`, so
that many instructions without a tick mean the clock has stopped. The
cursor words, the wrapping instruction counter the test reads and
`read_clock()`, the one path to the clock, are specified in BVM27 2.2.

**What the runtime bounds: sleeping.** No capability call sleeps for more
than 65.535 seconds in total (`MAX_CALL_SLEEP_MS`). `time.sleep_ms` takes a
`u16`. The two DNS capabilities that retry are the only other calls that
sleep, and the only calls that loop on arguments from the program; they are
refused before they start unless their total backoff fits the same 65.535
seconds and they make at most 8 exchanges (see "Runtime Core"). Before that
rule one call could ask for 255 attempts 65.535 seconds apart: 4.6 hours,
9.3 with a fallback resolver, on any network where the resolver does not
answer.

**What the board bounds: everything else.** Every other capability is
exactly one call into the board's HAL, with no loop, no sleep and no timeout
argument from the program. How long that one HAL call may block is the
board's to decide and to state. The runtime's audit of its own dispatcher:

| Capability | HAL calls per capability call | What the HAL may wait for |
| --- | --- | --- |
| `gpio.*`, `time.now_ms` | 1 | nothing: registers (not check points) |
| `time.sleep_ms` | 1 | the sleep: at most 65.535 s |
| `pwm.write`, `adc.read`, `dac.write_u12`, `led_matrix.frame` | 1 | a conversion or a register write |
| `i2c.open`, `spi.open`, `uart.open`, `can.open` | 1 | bus setup |
| `i2c.write_u8`, `i2c.write`, `i2c.read_u8`, `i2c.read`, `i2c.transfer` | 1, at most 32 bytes each way | the bus: clock stretching, a missing device's timeout |
| `spi.transfer` | 1, at most 32 bytes each way | the transfer (clocked by the board) |
| `uart.write`, `uart.read`, `can.write`, `can.read` | 1, one byte | a byte arriving, or room to send one |
| `rtc.now`, `rtc.set`, `watchdog.configure`, `watchdog.kick` | 1 | a register (the watchdog's `timeout_ms` configures hardware; nothing waits for it) |
| `storage.write`, `storage.read`, `storage.size` | 1, at most 32 bytes | a flash page erase and write |
| `network.tcp.open`, `network.udp.open` | 1 | a connect |
| `network.tcp.write`, `network.tcp.read`, `network.udp.write`, `network.udp.read` | 1, one byte | the socket |
| `network.udp.write_bytes`, `network.udp.read_bytes` | 1, at most 32 bytes | the socket |
| `network.tcp.connected`, `network.tcp.available`, `network.udp.available`, `network.wifi.status` | 1 | a status query |
| `network.tcp.close`, `network.udp.close`, `network.wifi.disconnect` | 1 | a close |
| `network.wifi.associate` | 1 | joining a network |
| `network.dns.resolve`, `network.dns.set_server` | 1 | the board's own resolver |
| `network.dns.query`, `network.dns.response_ipv4` | 0 | nothing: they encode and parse in the runtime |
| `network.dns.exchange_udp` | 4 (open, write, read, close) | one connect, one read |
| `network.dns.exchange_udp_retry`, `..._fallback` | at most 32 (8 exchanges of 4) and 7 sleeps | 8 reads, plus at most 65.535 s of backoff |

So, with `T` the longest any single HAL call of a board may block:

```text
one capability call  <=  65.535 s  +  32 * T
one budget-1 slice   <=  L instructions of dispatch  +  65.535 s  +  32 * T
```

`T` is not the runtime's to promise: `BoardHal` has no timeout parameter,
and a HAL that blocks for ever in a read makes every bound here infinite. A
board port states its `T` (its longest I2C, UART, socket, connect, Wi-Fi
join and flash wait); a HAL without one must be given one before the board
is used where it has to answer its host. The Uno R4 port's `T` is finite:
nominally at least 100 ms, at most about 3 s. Its longest wait is a UART
read, counted in status polls whose cost is estimated from the
disassembly, and the real ceiling is a hardware measurement, BVM27's W13
(BVM22, "A wait a program causes is bounded"). The runtime cannot shorten a
single call: a program that sleeps 65 seconds in one call keeps the board
for 65 seconds, and a host that needs a shorter answer time must refuse
such programs at admission or bound the sleep in the HAL.

Consequences a caller can rely on:

- **Termination.** Every slice ends within `b - 1 + L` instructions. A
  program that loops for ever passes a backward jump on every lap, so it
  always ends in `BudgetExceeded`, having executed at least `b` instructions.
- **`BudgetExceeded` means the budget was reached.** It is never reported
  with fewer than `b` executed instructions, and it is the same status and
  the same protocol mapping as before.
- **Determinism.** Where a slice stops depends only on the code, the two
  limits, the starting cursor and what the board returns, its clock
  included. Stated for the **run**, which is what a host observes: two runs
  of the same program with the same budgets on the same inputs execute the
  same instructions and end the same way, however the run was cut into
  slices, and their HAL traces are equal **modulo sleep splitting** (one
  `sleep_ms(d)` and the quanta that add up to it are the same event). This
  is BVM27's property L5.
- **Straight-line code that only computes is not interrupted.** A program,
  or the rest of one, with no backward jump left to take and no waiting call
  left to make runs to its end even if that is more than `b` instructions,
  and reports `Halted` with its exact count. This is the one behaviour that
  differs from the per-instruction check, which stopped such a program at
  exactly `b`. Such a stretch is at most `L` instructions of pure dispatch.
- **A fuel limit is rounded up to a check point.** A caller that grants a
  run `b` instructions has granted up to `b - 1 + L`. An admission policy
  that needs a hard ceiling `c` must grant `b = c - L + 1` (and refuse when
  that is not positive), or state its limit as rounded.
- **Slices ([BVM27](BVM27-live-control.md) 2.2).** Every run, foreground or
  background, is executed in slices. The device gives each slice
  `min(slice_instructions, instructions left in the run's budget)` and
  `min(poll_interval_ms, time left in the run's budget)`; a slice yields
  within `b - 1 + L` instructions of its instruction limit `b`, and after
  at most one waiting call or one sleep quantum once a limit is reached.
  `slice_instructions` and `poll_interval_ms` are per port, in
  `PORT_LIMITS`: the first is the smallest power of two that keeps the cost
  of leaving and entering the interpreter at or under 5% of a slice of an
  arithmetic loop, as measured on each board (2,048 on the ESP32, 1,024 on
  the Pico and the Uno R4; BVM27 2.5). This replaces the device's
  budget-1 background slice (`DEFAULT_BACKGROUND_INSTRUCTION_SLICE = 1` and
  the clamp in `poll_background`, both removed by W6a): with sleeps yielding
  and the wall quantum at check point 3, a larger instruction limit no
  longer runs a second lap's sleep between two looks at the transport, so
  latency no longer has to be bought with a one-lap slice.

### The count stays exact

`RunCursor.instructions_executed` and the report field are the exact number
of instructions decoded and executed, cumulative across slices. Checking less
often does not make the count approximate: the meter adds one for every
decoded instruction (one register add, no branch) and charges the budget a
block at a time at the check points.

The count cannot be derived from instruction offsets instead. Instructions
are one to five bytes long, so the number of instructions between two offsets
is only known by decoding them again; and a table from offset to instruction
index needs memory in proportion to the program, which a board with no heap
and a 1 KB stack does not have.

Each slice starts with an independent budget; it is never derived from the
cumulative cursor total. That holds for the runtime. The **device** chooses
each slice's limit from what is left of the run's budget (BVM27 2.2), which
it tracks itself, so the run as a whole is limited while every slice's
bound above still holds. This keeps a caller-seeded or long-lived cursor from
changing the amount of work allowed in the current slice. The cumulative
count saturates at `u32::MAX` rather than wrapping or panicking; saturation
does not replenish or reduce the current slice's budget, and the bound above
holds when the cumulative count is already `u32::MAX`. The block counter is a
`usize` holding at most `L`, so it cannot overflow either.

### Two compilations of one meter

The meter has two equivalent formulations, selected by the cargo feature
`meter-in-memory`. They compute the same counts and stop at the same
instructions; the tests run under both.

| | default | `meter-in-memory` |
| --- | --- | --- |
| instruction is counted | after it decodes | before it decodes, and uncounted if it does not decode |
| end-of-slice accounting | inlined | one out-of-line call, so the meter lives in memory |

The feature exists because the code generator, not the algorithm, decides
what this loop costs, and it decided differently per CPU. Exploratory
measurements at the commit that introduced the meter (embedded build,
median CPU cycles per gap, `toggle` / `mix`):

| Formulation | ESP32 (Xtensa LX6) | Pico (Cortex-M0+) | Uno R4 (Cortex-M4) |
| --- | --- | --- | --- |
| per-instruction check (before) | 1,380 / 1,471 | 1,349 / 1,415 | 1,318 / 1,426 |
| default | 1,414 / 1,494 | 1,346 / 1,406 | 1,282 / 1,368 |
| `meter-in-memory` | 1,319 / 1,372 | 1,429 / 1,485 | 1,302 / 1,380 |

On the Xtensa the default formulation is slower than the code it replaces,
although it does strictly less work per instruction; on the Cortex-M0+ the
in-memory one costs a load and a store per instruction. So the benchmark
firmware (`code/fixtures/board-vm/esp32-bench/firmware`) enables the feature
for the ESP32 and not for the Arm boards. These numbers belong to
one compiler version and one image layout: a board port must measure both
before choosing, and re-measure when the interpreter changes.

The table is exploratory: its cells came from uncommitted trees while the
meter was being written. The configuration that shipped was then measured
from clean checkouts, before (the per-instruction check) and after, in one
session, five trials per cell, every trial matching the oracle:

| Board | Meter | Before | After | Loop bytes before / after |
| --- | --- | --- | --- | --- |
| ESP32 | `meter-in-memory` | 1,380 / 1,471 | 1,319 / 1,372 | 3,724 / 4,134 |
| Pico | default | 1,349 / 1,415 | 1,344 / 1,405 | 3,796 / 3,644 |
| Uno R4 WiFi | default | 1,318 / 1,426 | 1,282 / 1,368 | 3,364 / 3,552 |

Neither ESP32 image had a cache-set conflict between the loop's parts, so
its change is not a layout accident of the kind the benchmark has seen
before. MicroPython v1.29.0 bytecode on the same ESP32 measures 1,262 on
`toggle` and 3,285 on `mix`: this change closes about half of the `toggle`
gap and does not close it.

Both tables were measured before the check point after a waiting call
existed. That check adds one test to the loop after each `CALL` (two per lap
of `toggle`), not to every instruction, but it changes the loop's machine
code, and this section's own rule applies: the tables describe commit
`374cc358ce` and must be measured again before they are quoted for a later
runtime.

Stored programs that are intended to run forever must either:

- run as background tasks with periodic yields, or
- be compiled into a firmware image where the board's normal watchdog policy
  applies.

## Boot Sequence

```
reset vector
  -> board HAL init
  -> transport init
  -> Board VM runtime init
  -> optional host grace period
  -> if stored boot program exists and no host interrupts:
       validate and run stored program
     else:
       enter command loop
```

The grace period lets a host recover a board with a bad stored program.

## Eject Packaging

There are three implementation paths.

### Stored Bytecode

If `ProgramStore` is available:

1. Host uploads a validated module.
2. Host sends `STORE_PROGRAM(slot, boot_policy)`.
3. Runtime writes bytes and boot metadata to nonvolatile storage.
4. On reset, runtime loads the slot and runs the module.

### Embedded Firmware

If runtime storage is unavailable or unsafe:

1. Host builds a board-specific firmware package.
2. The bytecode module is embedded as a static byte array.
3. Board flashing tool installs the firmware.
4. Runtime starts the embedded module at boot.

The embedded path is also useful when a project is ready to become a normal
firmware artifact.

### AOT Firmware

If a target has a native backend:

1. Host freezes a validated bytecode module as the source of truth.
2. The AOT backend lowers bytecode to target-native code, target assembly, or a
   linkable compiler artifact.
3. A conformance runner compares the lowered program's fake-HAL trace against
   the interpreter's trace for the same descriptor and runtime profile.
4. The firmware package includes the board startup code, HAL bindings, and the
   lowered program entrypoint, but may omit the interpreter loop and bytecode
   decoder.

**How an ejected image is stopped** is [BVM27](BVM27-live-control.md)
section 3. In short: stop is defined once (between two slices the stop
source said stop; the run is discarded there and everything is released),
and what differs between deployments is the stop source. The embedded
firmware runs the same slice engine through `EmbeddedRunner`, which takes
its `StopSource` as a parameter with no default; an image that cannot be
stopped passes the named type `NeverStops` and its eject report says so.
After a stop it releases through `release_all` and, if that fails, calls
the port's `fault_stop` hook. Native C emits stop points only with the
ejector option `stop_points`; a stopped native function has released
nothing, so the firmware around it must call `fault_stop`.

AOT eject must preserve bytecode semantics. If a target lacks AOT support, or
if validation cannot prove the selected module is supported by that backend,
the host must use stored bytecode or embedded-bytecode firmware instead.

## Public API

```rust
pub struct Runtime<B: BoardHal, T: Transport, const CFG: RuntimeConfig> {
    board: B,
    transport: T,
    vm: VmState<CFG>,
}

pub trait BoardHal {
    type Gpio: Gpio;
    type Clock: Clock;
    type Store: ProgramStore;

    fn descriptor(&self) -> BoardDescriptor;
    fn gpio(&mut self) -> &mut Self::Gpio;
    fn clock(&mut self) -> &mut Self::Clock;
    fn store(&mut self) -> &mut Self::Store;
}

impl<B, T, const CFG: RuntimeConfig> Runtime<B, T, CFG>
where
    B: BoardHal,
    T: Transport,
{
    pub fn poll(&mut self) -> RuntimePollResult;
    pub fn run_slice(&mut self, max_instructions: u16) -> VmResult<RunSliceReport>;
    pub fn reset_vm(&mut self) -> VmResult<()>;
}
```

The exact const-generic syntax may change during implementation if stable Rust
or embedded targets make another shape cleaner.

**Amended for [BVM27](BVM27-live-control.md).** The slice entry points
(`run_module_slice` and `run_admitted_module_slice` in today's
`board-vm-runtime`) take the two slice limits, instructions and wall
milliseconds, instead of one instruction budget. (As built by W5 they are new entry
points beside these, until W6b: [BVM27](BVM27-live-control.md) 2.2, "As
built".) `RunCursor`, which today is
`ip`, `instructions_executed` and `return_value`, also carries the owed
sleep and the three stuck-clock words. The runtime gains one wrapping `u32`
instruction counter beside the saturating count of the report, and the HAL
gains the required method `executed(counter: u32)`, which a firmware HAL
implements with an explicit empty body and a counted fake clock uses to
advance (BVM27 1.8, 2.2). Two types are added for images with no protocol
endpoint:

```rust
pub trait StopSource { fn stop_requested(&mut self) -> bool; }

EmbeddedRunner::new(runtime, module, stop_source, limits)
```

## Test Strategy

- Unit test VM execution with fake GPIO and fake clock.
- Unit test handle generation and stale handle rejection.
- Unit test capability descriptor matches registered handlers.
- Unit test foreground and background run budget behavior.
- Protocol integration test with in-memory transport.
- Recovery test: bad stored program can be bypassed during host grace period.
- Board smoke test: blink onboard LED.
- The properties of [BVM27](BVM27-live-control.md) 4.2 that are about the
  run engine: L5 (slicing independence), L6 (stop is bounded by the
  formula), L7 (a sleep lasts what was asked on a clock that advances), L8
  (a background run's trace equals the foreground trace), L10 (budgets),
  L13 to L15 (entry depth, and release at a commit and nowhere else in an
  upload), L16 and L17 (`RUN` runs once; the last-run record), L18 (no poll
  blocks), and L23 and L24 (a stopped clock is found without a sleep, and
  nothing about time depends on the saturating count).

## Deterministic Runtime Validation Scope

The runtime crate's validation suite uses deterministic inputs and independent
expected results for edge behavior at public VM boundaries. This work does not
include fuzzing and must not be described as fuzz coverage or as a proof over
all bytecode programs. The coverage percentage is line coverage for
`board-vm-runtime/src/` only; it is an implementation coverage measure, not a
claim that the runtime's input domain is exhaustive.

The package-level validation record includes these concrete domains:

- **Slice fuel and cursors:** the finite matrix of budgets `0..=5`, NOP-stream
  lengths `0..=6`, and starting cumulative totals `{0, 1, u32::MAX - 1,
  u32::MAX}`. For each case, an expected result is stated independently of the
  runtime's meter: a NOP stream has no backward jump, so a zero budget
  executes nothing (`BudgetExceeded` if any code remains) and any other budget
  executes all `code_len` instructions and halts. Check the cursor position,
  saturated cumulative count, report count, and status. Separate cases
  exercise zero-budget behavior, backward and forward jumps, a loop stopped by
  one slice's budget at the lap that reaches it, and pause / resume after the
  diagnostic total saturates.
- **The budget bound (`tests/budget_horizon.rs`):** seeded random programs,
  run on a board where every operation succeeds, against an independent
  reference interpreter that checks its budget at check points and counts
  one per instruction in the plainest way. The runtime and the reference
  must agree on the status, the exact count and the cursor of every slice of
  every program, with runs cut into slices of random budgets. Every slice of
  every test is also checked against the bound: no more than `b - 1 + L`
  instructions, and never `BudgetExceeded` below `b`. Loops that end by
  themselves and loops that never end are generated with a known layout and
  must stop at the check point (a sleep's return or a lap's end) that
  arithmetic on the layout predicts, on the first slice and on every
  resumed one; the endless ones must always end in `BudgetExceeded`. The
  random programs sleep and read the clock, so the reference's table of
  capabilities that return at once, written out by number from this
  specification, is compared with the runtime's on every call; a unit test
  compares the two tables over all 65,536 capability ids. A straight line
  of forty 65.5-second sleeps must yield after each sleep on a budget of 1.
  The rule that bounds a retrying DNS call is compared with the same rule
  in 64-bit arithmetic for every argument (256 attempt counts, one and two
  resolvers, 65,536 backoffs); through the interpreter, on a network where
  no read succeeds, a call exactly at each cap uses every attempt and sleeps
  at most 65,535 ms, and a call one over is refused with no board event at
  all. Negative controls: without the sleep cap, or without the exchange
  cap, three tests fail; with the fallback call checking each resolver's
  share instead of the whole call, two fail.
  `board-vm-host` checks its two writers against the same arithmetic over
  the same full range, and `board-vm-device/tests/dns_wait_agreement.rs`
  runs writer and runtime side by side: equal answers for every attempt
  count at every backoff near a boundary, with the runtime given the bytes
  an unchecked host would have sent whenever the host refuses. Negative
  control: a fallback writer that counts one resolver fails both. A last generator feeds
  random bytes (not valid programs) and requires no panic, the bound, and
  the same stopping points when the run is repeated. These are seeded pseudo-random tests, repeatable from the
  seed; they are not coverage-guided fuzzing.
  Negative control: with the check at the backward jump removed from the
  runtime, the counted-loop and endless-loop tests fail at their first case
  on the expected stop (the slice runs past the lap end to the next sleep),
  the reference comparison fails on the bound ("budget 16, code length 24,
  executed 41: past the bound"), and the pin-writing loop fails on its
  board watchdog (the test board panics after more calls than a budgeted
  run can make). A loop that makes no board call is invisible to that
  watchdog, so the tests that contain such loops run their body on a thread
  and fail when it is still running after two minutes (hundreds of times
  what it needs). With both watchdogs all seven tests of the file fail on
  that broken runtime and none hangs. Second control: with the check after
  a waiting call removed instead, seven tests fail across the crate (the
  three of that file whose programs sleep, the straight-line sleep test,
  and three that state where blink stops), and the bound and termination
  tests pass, as they must.
- **Instruction decoding:** independently enumerate the declared opcode-byte
  set and the reserved bytes. For each instruction form with operands, check
  every strict truncated prefix and the complete encoding; exercise signed
  jump offsets at the accepted edges and targets before, within, and beyond the
  code slice. Rejections must return a runtime error without executing a
  partial instruction. For branch target arithmetic, use public
  `board_vm_ir::validate` and `Runtime::run_module_slice` regressions over
  modules with code longer than 32 KiB: accept a backward self-branch whose
  `next_ip` is 40,000 and offset is -2, and reject a forward branch with
  `next_ip` 65,520 and offset +127 as out of bounds. The valid module must
  execute one instruction from that branch and return `BudgetExceeded` with
  its cursor at 39,998; the invalid module must be rejected by module-slice
  execution as `ValidationFailed` before execution. (The self-branch is a
  taken backward jump, so the slice's budget of one stops it there.) Use `NOP` bytes for filler
  so each specified branch location is an instruction boundary. Keep the
  encoded instruction offsets and expected targets as literal fixture values.
- **Finite branch-arithmetic oracle:** independently enumerate every unsigned
  16-bit `next_ip` value and every `i8` offset. Use an independent `i32`
  mathematical sum as the expected arithmetic result, converting to `Some(usize)`
  only when nonnegative and representable on the host; compare the production
  helper's `Option<usize>` result before separately checking the module bound.
  Include a test-only model of 16-bit signed narrowing as a negative control
  for the wide fixtures. The 40,000- and 65,520-byte code slices are wide-host
  source regressions, not valid safe slices on a 16-bit target, whose slice
  length is bounded by `isize::MAX`; they do not demonstrate acceptance of an
  invalid branch on a 16-bit target. Add a literal 32,755-byte code-section
  model ending with `[0x30, 0x7f]`: its next ip is 32,755, mathematical target
  is 32,882, and serialized module size is 32,767 bytes (8-byte fixed header,
  three-byte code-length ULEB, code, one-byte empty constant-length ULEB). The
  old signed intermediate overflows with 16-bit overflow checks; wrapping
  arithmetic rejects after producing a negative target that is clamped to 0.
  Also verify raw `run_code_slice` rejects the executed target of `[0x30, 0x7f]`
  in a two-byte slice and the `next_ip = 32,755`, `+127` legal-size model as
  `InvalidBytecode`. A raw conditional branch with a false condition and
  out-of-slice target is rejected when taken; the same branch with a true
  condition is not evaluated and may continue. These raw-slice cases check
  arithmetic and slice bounds only, not instruction-boundary validation.
  The expected behavior is rejection as out of bounds, not a wrong branch
  acceptance. State explicitly that these tests are a finite arithmetic model
  and source-level regression, not execution on native 16-bit hardware, an
  exhaustive proof for arbitrary `usize` widths, or a claim about a deployed
  board profile. Module APIs and the IR validator must agree on valid,
  end-of-code, and out-of-bounds branch targets; the raw runtime must reject
  executed underflow and out-of-slice targets while leaving full boundary
  validation to the module APIs.
- **Stack values and operands:** check empty-stack underflow, stack-capacity
  overflow, and wrong-type operands for each public value kind consumed by an
  instruction. Check byte-buffer offsets and lengths at empty, one-byte,
  maximum, and just-over-maximum boundaries against literal expected bytes or
  errors.
- **Handles and HAL refusal:** check successful handle use plus empty, stale,
  wrong-kind, and full-table cases. A minimal HAL that retains the trait's
  default refusal behavior must map unsupported capability calls to the
  documented runtime error without creating a handle or reporting success.
- **Public dispatch validation:** enumerate the 256 opcode bytes using an
  independent known-opcode list, test every strict truncated operand prefix,
  and exercise all 256 GPIO mode-byte values against the four declared modes.
  The integration cases also check module-slice resume/revalidation, handle
  generation reuse, default optional-HAL refusal mappings, and a literal
  expected DNS A-query byte sequence plus malformed hostname boundaries.
- **Historical measured result:** the pre-BVMS-00D run with repository-pinned
  Rust and `cargo-tarpaulin` 0.37.2 using the LLVM engine reported 263/280
  lines in `board-vm-ir/src/lib.rs` and 839/993 lines in
  `board-vm-runtime/src/lib.rs` (1102/1273 combined, 86.57%). This predates the
  alias-revocation source change below and is not a current-source result.
- **Current BVMS-00D qualification:** at source checkpoint
  `51953c15cef25be0947bf0465fe6e389b286557b`, retained LLVM data reports
  1283/1416 source-mapped executable lines (90.61%) in the production prefix
  of `board-vm-runtime/src/lib.rs` before its `#[cfg(test)]` module. This
  source-bounded denominator differs from the historical tarpaulin denominator;
  the percentages should not be compared as if they were the same measure. The
  95% whole-library target remains unmet. Within the changed `close_handle`
  helper, the invalid/closed/wrong-generation refusal return at lines 1545–1548
  is the missed path; successful close and active-stack alias tombstoning are
  covered. The exact profile, source hashes, filter, and missed-line list are
  retained in the BVMS-00D qualification receipt.
- **Measurement with the budget check points** (`cargo llvm-cov` 0.9.0,
  `-p board-vm-runtime`, all of `src/lib.rs`, under each compilation of the
  budget meter):

  | | default | `meter-in-memory` |
  | --- | --- | --- |
  | lines executed by at least one test | 4,290 of 4,314 (99.44%) | 4,293 of 4,314 (99.51%) |
  | of which production code, before the test module | 1,722 of 1,738 (99.08%) | 1,725 of 1,738 (99.25%) |
  | `llvm-cov`'s summary figure | 4,106 of 4,314 (95.18%) | 4,109 of 4,314 (95.25%) |

  The summary figure is lower for a reason that has nothing to do with what
  the tests run. `Runtime<H, STACK, HANDLES>` is generic, the tests use 26
  different instantiations of it, and for a generic function the summary
  counts the lines of its single best-covered instantiation, not the lines
  any instantiation ran. One function carries 168 of the 184 lines of
  difference: the capability dispatcher, 339 lines, of which the best single
  instantiation runs 171 and the instantiations together run all 339. Both
  rows are computed from the same export; recomputing "best single
  instantiation per function" from the export's per-function regions gives
  the summary's numbers exactly. The first row is the one that answers "is
  this line tested", and it is the one to compare against the 95% target.

  What no test runs, and why: the half of the meter's counting that belongs
  to the other compilation (three lines of the loop, and `uncount_instruction`
  in the default one); the success tails of `NEZ_U32`, `BOOL_TO_U32` and the
  slow path of the binary operators, which are unreachable because the fast
  path accepts exactly the operand kinds the slow path would; the refusal of
  a DNS exchange while a DNS socket is retained without cleanup being
  pending, a state the runtime never enters; two error-mapping closures of
  the backoff sleep, whose call is tested; one query-encoding overflow
  branch; and unused methods of the test board. The `close_handle` refusal
  that the BVMS-00D qualification recorded as missed is now tested.

Finite subdomains are named with their exact values and expected outcomes in
the tests. A bounded set of cases is never called “exhaustive” for the full
bytecode language. When reporting coverage, include the changed package's
`src/` numerator and denominator and do not use the virtual-workspace aggregate.

## Future Extensions

- RTOS integration for true background tasks.
- Interrupt-backed event subscriptions.
- DMA-backed serial transports for high-throughput logging.
- Persistent handle declarations for long-lived peripherals.
- Firmware image generator for popular boards.
- AOT eject pipeline for targets that can remove the VM from final firmware.
- Board self-test command for pins, timers, and storage.

## Proposed hosted-device cleanup API amendment

Status: PROPOSED for the later BVMS-63c localhost TCP service; this does not
qualify the runtime, a host server, firmware, or hardware behavior.

Add one narrow public `BoardVmDevice` helper:

```text
BoardVmDevice::stop_and_reset(&mut self) -> Result<(), RuntimeError>
```

After caller-side request validation, the helper clears the private background
cursor and delegates to the existing fallible `runtime.reset_vm()` cleanup.
The STOP and RESET_VM wire handlers must share this same internal cleanup
sequence after their existing validation, while preserving their response
mapping, request IDs, loaded module/program bytes, and all current wire
semantics. The helper must not synthesize protocol frames or introduce a
second runtime reset path.

The hosted TCP owner uses the helper for mandatory session teardown. A failure
retains the owned device and typed runtime error in cleanup quarantine for an
explicit retry; it must not be inferred successful from endpoint destruction,
reply delivery, an empty cursor, or observer state. A successful runtime reset
provides no guarantee about unrelated external hardware resources. Required
tests cover cursor clearing, loaded-program preservation, fallible resource
cleanup and retry, and unchanged STOP/RESET wire behavior; TCP ownership and
CLI lifecycle remain specified by BVMS-63c.

## Loopback Typed-Return Producer Profile

This profile is normative for the `board-vm-loopback` producer. It does not
change the BVM01 `RunReport` grammar or the return-value behavior of other
producers.

For a report produced by the loopback `Runtime::run_module` path, `return_count`
is one exactly when the run status is `halted` and the runtime result is a
non-`unit` `RETURN_TOP` value. Encode that value using the same
`RuntimeValue`-to-BVM01-`Value` mapping and report serialization rules as
`board-vm-device`. The value already present in the run report is serialized as
observed; the producer does not pop an additional stack value or transfer
resource ownership. A `unit` result and every non-`halted` status carry zero
return values, even when the VM stack still contains a value. `stack_depth`
reports the runtime stack depth after execution; it is independent of
`return_count`. `STOP` returns status `stopped` and zero values only after the runtime reset
succeeds. A failed reset must not be reported as a successful STOP.

The loopback CAPS list contains exactly seven descriptors, in this order: six
bytecode-callable descriptors, each at version 1, `gpio.open` (0x0001),
`gpio.write` (0x0002), `gpio.read` (0x0003), `gpio.close` (0x0004),
`time.sleep_ms` (0x0010), and `time.now_ms` (0x0011); followed by the
`program.ram_exec` protocol-feature descriptor (0x7001, version 1). This list
describes handlers supported by the current loopback runtime and `FakeHal`; it
is not a claim that loopback implements every BVM capability.

For this profile, `FakeHal::gpio_read` returns LOW, so `gpio.read` reports
`bool(false)`. `time.now_ms` reports the `u32` virtual millisecond counter,
initially zero and advanced by `time.sleep_ms`; it does not read wall time. The
validator and runtime support the `time.now_ms` capability, so CAPS advertises
it. The current fake GPIO adapter accepts plain input and output modes. Pull-up
and pull-down modes are refused before a GPIO-open event is recorded.

Instruction-budget exhaustion maps to `running` when the request selects the
background flag and to `budget_exceeded` otherwise. This one-shot loopback RUN
path does not retain a cursor across RUN requests; this profile promises no
background scheduling or hardware timing behavior.

The producer emits a complete successful report only when it fits the caller's
output buffers. If it does not fit, it emits the correlated error response when
that response fits; otherwise the raw-frame API returns
`LoopbackError::Protocol(ProtocolError::OutputTooSmall)`. It
does not return a partial success report. Program side effects completed before
encoding failure are not rolled back.
