# BVM02 - Board VM Bytecode IR

## Overview

Board VM bytecode is the portable instruction format executed by the board
runtime. It is compact, deterministic, and independent of host language and
board family.

The bytecode is intentionally not a general-purpose language runtime. It is a
small stack machine with capability calls. Host SDKs can expose friendly APIs in
JS, Python, Ruby, Java, Lua, or a CLI, but all of them lower to the same
bytecode bytes.

## Layer Position

```
Host expression or REPL command
        |
        v
BVM02 bytecode module
        |
        v
BVM01 protocol upload
        |
        v
board-vm-runtime interpreter
        |
        v
board HAL capability call
```

## Design Principles

- **Small interpreter**: one-byte opcodes, simple immediates, bounded stack.
- **Portable hardware access**: hardware is reached through capability calls,
  not board registers.
- **Ahead-of-run validation**: reject malformed bytecode before execution.
- **Bounded execution**: instruction and time budgets prevent host lockout.
- **Stable bytes**: the same source operation should encode identically in every
  host SDK.

## Module Format

The protocol can upload raw instruction bytes for tiny interactive commands, but
stored programs use a bytecode module:

```
magic: 4 bytes       # ASCII "BVM1"
version: u8          # 0x01
flags: u8
max_stack: u8
reserved: u8         # must be 0
code_len: uleb128
code: bytes[code_len]
const_len: uleb128
const_pool: bytes[const_len]
```

`code_len` and `const_len` are decoded as unsigned 32-bit ULEB128 values. Before
using either value as a host index, the parser must convert it to the target's
`usize` without truncation. If the length cannot be represented, adding it to
the current offset overflows, or its range extends past the supplied module,
the parser returns `ModuleError::LengthOutOfBounds`. It must reject the
unrepresentable value before slicing, allocating, or reading a later field.

A `u32` ULEB128 value occupies at most five bytes. In byte five, only payload
bits 0 through 3 may be set and the continuation bit must be clear. Any other
fifth byte is an incomplete or unrepresentable `u32` encoding and returns
`ModuleError::TruncatedUleb`; the decoder must reject it before shifting or
folding the byte into a `u32`. Nonminimal encodings that still represent a
`u32` remain accepted for compatibility.

Length-error precedence follows the serialized order: validate the fixed
header, decode and convert `code_len`, check the code range, decode and convert
`const_len`, check the constant-pool range, then reject trailing bytes. A
truncated or overflowing ULEB retains its ULEB decoding error; it is not
reclassified as a range error. A failed conversion uses the same
`LengthOutOfBounds` error as a failed checked-add or out-of-input range.

Flags:

```
bit 0: program_may_run_forever
bit 1: program_uses_events
bit 2: program_requests_persistent_handles
bits 3..7: reserved
```

The constant pool stores immutable byte data used by byte-buffer immediates.
`PUSH_BYTES` copies a checked slice from `const_pool` into a bounded VM stack
value. The v1 portable byte-buffer maximum is 32 bytes; validators must reject
out-of-bounds slices and larger byte buffers before execution.

## Execution Model

The VM state contains:

```
ip: u32                    # instruction pointer into code
stack: Value[max_stack]    # operand stack
handles: HandleTable       # runtime-owned resources
halted: bool
last_error: Option<VmError>
```

Instructions either:

- mutate the stack,
- change `ip`,
- call a capability,
- halt.

The VM is cooperative. A capability call such as `time.sleep_ms` may yield to
the board runtime. Long-running programs must not block protocol handling
forever on boards that support background execution.

## Value Types

The VM value set is deliberately small:

| Type | Storage | Use |
|---|---|---|
| `unit` | no payload | no result |
| `bool` | 1 byte | digital levels, conditions |
| `u8` | 1 byte | small immediates, modes |
| `u16` | 2 bytes | pins, handles, milliseconds |
| `u32` | 4 bytes | counters, timestamps |
| `i16` | 2 bytes | signed sensor values |
| `handle` | 2 bytes | resources opened by capabilities |
| `bytes` | 0..32 bytes | bus transfer payloads, binary results |

The current MVP implements the listed scalar values, `handle`, and bounded
`bytes`.

## Core Opcodes

| Opcode | Mnemonic | Operands | Stack Effect |
|---:|---|---|---|
| `0x00` | `HALT` | none | stop execution |
| `0x01` | `NOP` | none | no change |
| `0x10` | `PUSH_FALSE` | none | `-> bool` |
| `0x11` | `PUSH_TRUE` | none | `-> bool` |
| `0x12` | `PUSH_U8` | `u8` | `-> u8` |
| `0x13` | `PUSH_U16` | `u16_le` | `-> u16` |
| `0x14` | `PUSH_U32` | `u32_le` | `-> u32` |
| `0x15` | `PUSH_I16` | `i16_le` | `-> i16` |
| `0x16` | `PUSH_BYTES` | `offset: u16_le, len: u8` | `-> bytes` |
| `0x20` | `DUP` | none | `a -> a a` |
| `0x21` | `DROP` | none | `a ->` |
| `0x22` | `SWAP` | none | `a b -> b a` |
| `0x23` | `OVER` | none | `a b -> a b a` |
| `0x30` | `JUMP_S8` | `i8` | branch relative to next ip |
| `0x31` | `JUMP_IF_FALSE_S8` | `i8` | `bool ->` |
| `0x32` | `JUMP_IF_TRUE_S8` | `i8` | `bool ->` |
| `0x40` | `CALL_U8` | `capability_id: u8` | capability-defined |
| `0x41` | `CALL_U16` | `capability_id: u16_le` | capability-defined |
| `0x50` | `RETURN_TOP` | none | return top stack value to host, then halt |

Control only ever moves to a lower code offset through one of the three
jumps, taken, with a negative offset. `CALL` runs a board capability and
continues at the next instruction; there are no bytecode subroutines, indirect
jumps or handlers. Any instruction that could move control backwards in some
other way must be added to the runtime's budget check points (BVM03,
"Instruction Budget"), which rely on this. The runtime also checks its budget
when a capability call that may have waited returns, so a new capability is
a check point unless BVM03 lists it as one that returns at once.

### Locals and unsigned integer operations

These instructions let a module keep loop state in named slots and compute
with bounded unsigned integers. Without them a counted loop has to juggle every
live value with `DUP`, `SWAP` and `OVER`, which makes programs large, hard to
read, and hard to lower into the plain variables a native compiler optimizes
well.

| Opcode | Mnemonic | Operands | Stack Effect |
|---:|---|---|---|
| `0x24` | `LOCAL_GET` | `index: u8` | `-> a` (copy of local `index`) |
| `0x25` | `LOCAL_SET` | `index: u8` | `a ->` (store into local `index`) |
| `0x60` | `ADD_U32` | none | `a b -> u32` (`a + b`, wrapping) |
| `0x61` | `SUB_U32` | none | `a b -> u32` (`a - b`, wrapping) |
| `0x62` | `MUL_U32` | none | `a b -> u32` (`a * b`, wrapping) |
| `0x63` | `AND_U32` | none | `a b -> u32` |
| `0x64` | `OR_U32` | none | `a b -> u32` |
| `0x65` | `XOR_U32` | none | `a b -> u32` |
| `0x66` | `SHL_U32` | none | `a b -> u32` (`a << (b & 31)`) |
| `0x67` | `SHR_U32` | none | `a b -> u32` (logical `a >> (b & 31)`) |
| `0x68` | `EQ_U32` | none | `a b -> bool` (`a == b`) |
| `0x69` | `LT_U32` | none | `a b -> bool` (unsigned `a < b`) |
| `0x6A` | `NEZ_U32` | none | `a -> bool` (`a != 0`) |
| `0x6B` | `BOOL_TO_U32` | none | `bool -> u32` (`false` is 0, `true` is 1) |

Integer operands accept `u8`, `u16` and `u32` values, zero-extended to 32 bits.
Any other operand type is a `TypeMismatch` fault. The result of every integer
operation is a `u32`, so a value that a capability expects as `u16` (a delay,
for example) must come from a `PUSH_U16` or a local holding one.

A run owns `MAX_LOCALS = 8` local slots. Every slot is reset to `unit` when a
run starts from instruction 0; a background run keeps its locals across slices.
`LOCAL_GET` of a slot that was never set pushes `unit`, and the typed operation
that consumes it faults. The validator rejects an `index` of 8 or more as
`LocalOutOfRange(ip)` before execution. A board whose firmware predates these
opcodes rejects modules that use them as an unknown opcode, so the extension
fails closed on older devices.

Opcodes `0x80..0xFF` are reserved for future compact aliases and board-vendor
extensions. Portable bytecode must not require vendor opcodes.

## Portable Capability IDs

Capability calls are typed stack calls. Each call specifies its arguments and
returns in this spec. If the stack contains the wrong types, execution fails
with `TypeMismatch`.

### GPIO

| ID | Name | Args | Returns |
|---:|---|---|---|
| `0x01` | `gpio.open` | `pin: u16/u8`, `mode: u8` | `handle` |
| `0x02` | `gpio.write` | `handle`, `level: bool` | `unit` |
| `0x03` | `gpio.read` | `handle` | `bool` |
| `0x04` | `gpio.close` | `handle` | `unit` |

GPIO modes:

| Value | Mode |
|---:|---|
| `0x00` | input |
| `0x01` | output |
| `0x02` | input_pullup |
| `0x03` | input_pulldown |

### Time

| ID | Name | Args | Returns |
|---:|---|---|---|
| `0x10` | `time.sleep_ms` | `duration_ms: u16` | `unit` |
| `0x11` | `time.now_ms` | none | `u32` |

### PWM

PWM is not required for the blink MVP, but its ids are reserved early so host
SDKs can grow without renumbering.

| ID | Name | Args | Returns |
|---:|---|---|---|
| `0x20` | `pwm.write` | `pin: u16/u8`, `duty: u16` | `unit` |

`pwm.write` is the v1 direct-control operation used by the host SDKs and UNO R4
runtime. It intentionally avoids allocating a persistent PWM handle. A later
streaming/motor-control tranche can add handle-oriented PWM operations if it
needs frequency selection, ramping, or lifetime-managed timer ownership.

### ADC

| ID | Name | Args | Returns |
|---:|---|---|---|
| `0x21` | `adc.read` | `pin: u16/u8` | `u16` |

`adc.read` returns a normalized 16-bit sample. Board adapters choose the
underlying hardware resolution and scale into the portable result range.

### DAC

| ID | Name | Args | Returns |
|---:|---|---|---|
| `0x22` | `dac.write_u12` | `pin: u16/u8`, `sample: u16` | `unit` |

`dac.write_u12` writes a 12-bit sample to a board DAC pin advertised by target
metadata. The operation is intentionally direct and stateless, mirroring
`pwm.write`; boards without a physical DAC do not advertise it.

### I2C

| ID | Name | Args | Returns |
|---:|---|---|---|
| `0x23` | `i2c.open` | `bus: u16/u8` | `handle` |
| `0x24` | `i2c.write_u8` | `handle`, `address: u16/u8`, `byte: u8` | `unit` |
| `0x25` | `i2c.read_u8` | `handle`, `address: u16/u8` | `u8` |
| `0x26` | `i2c.write` | `handle`, `address: u16/u8`, `bytes` | `unit` |
| `0x27` | `i2c.read` | `handle`, `address: u16/u8`, `length: u8` | `bytes` |
| `0x28` | `i2c.transfer` | `handle`, `address: u16/u8`, `write_bytes: bytes`, `read_length: u8` | `bytes` |
| `0x29` | `spi.open` | `bus: u16/u8` | `handle` |
| `0x2A` | `spi.transfer` | `handle`, `cs_pin: u16/u8`, `write_bytes: bytes`, `read_length: u8` | `bytes` |
| `0x2B` | `uart.open` | `bus: u16/u8` | `handle` |
| `0x2C` | `uart.write` | `handle`, `byte: u8` | `unit` |
| `0x2D` | `uart.read` | `handle` | `u8` |
| `0x31` | `can.open` | `bus: u16/u8` | `handle` |
| `0x32` | `can.write` | `handle`, `byte: u8` | `unit` |
| `0x33` | `can.read` | `handle` | `u8` |
| `0x34` | `rtc.now` | none | `u32` |
| `0x35` | `rtc.set` | `epoch_seconds: u32` | `unit` |
| `0x36` | `watchdog.configure` | `timeout_ms: u32` | `unit` |
| `0x37` | `watchdog.kick` | none | `unit` |
| `0x38` | `storage.write` | `region: u16/u8`, `offset: u16`, `bytes` | `unit` |
| `0x39` | `storage.read` | `region: u16/u8`, `offset: u16`, `length: u8` | `bytes` |
| `0x51` | `storage.size` | `region: u16/u8` | `u32` |

`i2c.open` opens a board-advertised I2C controller and returns a persistent bus
handle. The handle is the lifetime anchor for transfer operations, keeping bus
identity and pin ownership out of language frontends.

`i2c.write_u8` writes a single byte to a 7-bit device address on an already
opened bus handle. `i2c.read_u8` reads one byte from that same 7-bit address and
returns it as a scalar `u8`. These are the first concrete I2C transfer
primitives. `i2c.write` writes a bounded VM byte buffer to the device address
using the same handle model. `i2c.read` reads a bounded byte buffer of up to the
VM byte-buffer limit from the same handle/address pair. `i2c.transfer` performs
a bounded write-then-read transaction, preserving the bus handle and returning
the bounded read bytes.

### SPI

`spi.open` opens a board-advertised SPI controller and returns a persistent bus
handle. Target metadata owns the controller name and header pins such as COPI,
CIPO, SCK, and the conventional chip-select pin; language frontends pass only
the bus id. `spi.transfer` uses the returned handle and an explicit chip-select
pin to wrap one bounded transaction. The VM writes `write_bytes` while chip
select is asserted, then clocks `read_length` bytes with zero-valued dummy writes
and returns those bounded read bytes. `spi.transfer` therefore covers write-only
transactions with `read_length = 0`, read-only transactions with an empty write
buffer, and register-style write-then-read exchanges without repeating SPI bus
metadata in language frontends. Host SDKs may expose `spi.write` and `spi.read`
as convenience builders, but those must lower to `spi.transfer` rather than
claiming separate bytecode capability ids.

### UART

`uart.open` opens a board-advertised hardware UART and returns a persistent bus
handle. The bus id is resolved from Rust-owned board descriptors, keeping UNO R4
`Serial1`/`Serial2`/`Serial3` pin layout knowledge out of language frontends.
`uart.write` writes a single byte through that handle and preserves the handle
for subsequent calls. `uart.read` blocks for one byte on the same handle,
returns it as `u8`, and also preserves the handle. Host SDKs may layer stream or
buffer conveniences over these byte operations, but board discovery, descriptor
metadata, and handle-token validation remain Rust-owned.

### RTC

`rtc.now` returns the board real-time clock as Unix epoch seconds in UTC. `rtc.set`
sets the board real-time clock from a `u32` Unix epoch seconds value. These
operations are direct and stateless because the initial RTC tranche exposes the
single board-owned clock instance rather than allocating a persistent handle.
Boards without an RTC, or without firmware support for setting it, must not
advertise the corresponding capability.

### Watchdog

`watchdog.configure` arms or reconfigures the board watchdog with a timeout
budget in milliseconds. `watchdog.kick` refreshes the already-configured
watchdog. Both operations are direct calls and return `unit`; boards without a
watchdog backend must not advertise either capability.

### Storage

`storage.write` writes a bounded VM byte buffer to a board-advertised
nonvolatile storage region at a byte offset. `storage.read` reads a bounded byte
buffer from the same region/offset namespace and returns the bytes.
`storage.size` returns the advertised byte capacity for a storage region as a
`u32`. The region number and byte capacity come from target descriptor metadata,
keeping EEPROM/data-flash sizing and region identity in Rust-owned board
discovery instead of language SDKs. Runtime validation must reject unknown
regions and out-of-bounds ranges before
calling the board backend.

### LED Matrix

`led_matrix.*` capabilities model board-owned pixel displays such as the
Arduino UNO R4 WiFi 12x8 LED matrix. They are portable VM operations, but a
board only advertises them when the display is physically present and the HAL
can refresh it without conflicting with user GPIO handles.

| ID | Name | Args | Returns |
|---:|---|---|---|
| `0x30` | `led_matrix.frame` | `word0: u32`, `word1: u32`, `word2: u32` | `unit` |

The three frame words pack 96 row-major pixels. Pixel index `0` is the first
bit of `word0`, index `31` is the last bit of `word0`, index `32` starts
`word1`, and index `64` starts `word2`. Board adapters may remap this logical
frame into the physical row/column or charlieplex wiring required by the
target.

### Program

| ID | Name | Args | Returns |
|---:|---|---|---|
| `0x70` | `program.emit_event` | `event_id: u16`, `value` | `unit` |
| `0x71` | `program.log_u16` | `value: u16` | `unit` |

## Validation

Before execution, the runtime validates:

- Every opcode is known.
- Every immediate operand is fully present.
- Every jump target lands on an instruction boundary.
- Every `LOCAL_GET` and `LOCAL_SET` index is below `MAX_LOCALS`.
- Reserved flag bits are zero.
- Declared `max_stack` is within the board descriptor.
- Every instruction has one stack depth, the same on every path that reaches
  it, and no instruction underflows the stack or takes it past `max_stack`
  (see "Stack depth on every path" below).
- Capability ids are either advertised by the board or rejected.

### Stack depth on every path

Execution starts at instruction 0 with depth 0, or 1 when the program requests
persistent handles. Each instruction's `(pops, pushes)` effect is fixed by its
opcode (and, for `CALL`, its capability id). A conditional jump pops its
condition before it branches, so both of its successors start from the same
depth. Validation proves that:

- every instruction is reached with one depth, whichever path reaches it:
  through the instruction before it (unless that one is `JUMP_S8`, `HALT` or
  `RETURN_TOP`, which do not fall through), or through any jump that targets it;
- that depth is at least the instruction's pops, and after the instruction it
  is at most the declared `max_stack`.

A jump to `code_len` ends the program and joins nothing.

A validator must do this in one forward pass with fixed memory, because it runs
on boards with a 1 KB stack and no heap. A jump's target is within 128 bytes
behind or 127 bytes ahead of `next_ip`, so 256 remembered positions are enough:

- At each instruction start, the pass records the depth it reaches it with.
- A backward jump must arrive with the depth recorded at its target.
- A forward jump leaves its depth for its target. Every other forward jump to
  that target must agree with it, and so must the fall-through depth when the
  pass arrives there.
- An instruction after a `JUMP_S8`, `HALT` or `RETURN_TOP` takes the depth a
  forward jump left for it. If no forward jump reaches it, the pass keeps the
  depth it had, as an assumption. That is sound because every later jump into
  that code is checked against the depths recorded under the assumption, and
  code that nothing reaches never runs.

A program that violates any of these is rejected with
`StackDepthMismatch(target)`, `StackUnderflow(ip)` or `StackOverflow(ip)`.
The runtime still checks every push and pop. Validation is what lets a board
refuse a program before it starts, not the runtime's only defence.

**Known gap: the entry depth.** Validation assumes the program starts with
depth 0 (or 1 with persistent handles). A `RUN` without
`RUN_FLAG_RESET_VM_BEFORE_RUN` starts on whatever stack the previous run left,
and the runtime does not yet compare that with the depth the module was
admitted for. A mismatch cannot corrupt memory, because the runtime's checks
still apply, but such a run can stop with `StackOverflow` or `StackUnderflow`
that admission did not predict. Enforcing the entry depth changes what a live
session may carry from one run to the next, so it is left to its own change.

### Signed branch target arithmetic

For `JUMP_S8`, `JUMP_IF_FALSE_S8`, and `JUMP_IF_TRUE_S8`, the signed `i8`
offset is relative to the instruction pointer immediately after the complete
instruction (`next_ip`). Compute the mathematical target in the unsigned code
index domain without first narrowing or converting `next_ip` to a signed
pointer-width integer:

- For a nonnegative offset, use checked unsigned addition of its magnitude to
  `next_ip`.
- For a negative offset, use checked unsigned subtraction of its magnitude
  from `next_ip`.
- An arithmetic overflow or underflow, or a target greater than `code_len`, is
  an out-of-bounds target and must be rejected before execution.
- A target equal to `code_len` remains valid. Any other target must be the
  first byte of a decoded instruction.

The validator and runtime must use equivalent checked arithmetic and agree on
the target for every branch instruction. This rule does not impose a new global
module-size limit; board-specific buffer limits remain defined by their
profiles.

Static stack analysis may be conservative. If the validator cannot prove a
program is safe, it may reject the program even if it would happen to run.

## Blink Bytecode Example

This bytecode opens pin 13 as output, then blinks forever with 250 ms high and
250 ms low.

```
12 0D       PUSH_U8 13
12 01       PUSH_U8 1              # GPIO output
40 01       CALL_U8 gpio.open      # -> handle
20          DUP                    # loop_start
11          PUSH_TRUE
40 02       CALL_U8 gpio.write
13 FA 00    PUSH_U16 250
40 10       CALL_U8 time.sleep_ms
20          DUP
10          PUSH_FALSE
40 02       CALL_U8 gpio.write
13 FA 00    PUSH_U16 250
40 10       CALL_U8 time.sleep_ms
30 EC       JUMP_S8 -20            # back to loop_start
```

Raw bytes:

```
12 0D 12 01 40 01 20 11 40 02 13 FA 00 40 10 20
10 40 02 13 FA 00 40 10 30 EC
```

The only board-specific detail is whether logical pin 13 maps to an actual LED.
If the board reports a different onboard LED pin, the host should substitute
that pin before upload.

## Public API

```rust
pub enum Op {
    Halt,
    Nop,
    PushFalse,
    PushTrue,
    PushU8(u8),
    PushU16(u16),
    PushU32(u32),
    PushI16(i16),
    PushBytes { offset: u16, len: u8 },
    Dup,
    Drop,
    Swap,
    Over,
    JumpS8(i8),
    JumpIfFalseS8(i8),
    JumpIfTrueS8(i8),
    CallU8(u8),
    CallU16(u16),
    ReturnTop,
}

pub struct Module<'a> {
    pub flags: u8,
    pub max_stack: u8,
    pub code: &'a [u8],
    pub const_pool: &'a [u8],
}

pub fn decode_next(code: &[u8], ip: usize) -> Result<(Op, usize), DecodeError>;
pub fn validate(module: &Module, features: FeatureSet, max_stack: u8) -> Result<(), ValidateError>;
```

## Test Strategy

- Decode every opcode and operand width.
- Reject truncated immediates.
- Reject jumps into the middle of an instruction.
- Exercise public validation and execution at wide code indices: a valid
  backward branch beyond index 32,767 and an out-of-bounds forward branch near
  index 65,535 must retain the results defined above. Use a 40,000-byte code
  slice filled with `NOP` except for `[0x30, 0xfe]` at indices 39,998..39,999;
  public validation accepts its target 39,998. Use a 65,520-byte code slice
  filled with `NOP` except for `[0x30, 0x7f]` at indices 65,518..65,519;
  public validation rejects its target 65,647 as out of bounds. These fixtures
  keep the exact encoded offsets and expected targets literal.
- Compare checked target arithmetic against an independent finite oracle for
  every `next_ip` in `0..=65,535` and every `i8` offset. Compute the expected
  arithmetic result independently as an `i32` mathematical sum, then convert
  it to `Some(usize)` only when it is nonnegative and representable by the
  host's `usize`; compare this result to the production helper before applying
  the separate `target <= code_len` check. Include a test-only model of the old
  16-bit signed narrowing expression as a negative control. These wide-index
  fixtures exercise production source on a wide host: safe Rust slices on a
  16-bit target cannot reach those indices because their length is bounded by
  `isize::MAX`, and they do not demonstrate an accepted wrong branch on such a
  target. Also model a legal 32,755-byte code section whose final branch bytes
  are `[0x30, 0x7f]` at indices 32,753..32,754. Its three-byte ULEB code
  length, eight-byte fixed header, and one-byte zero constant length make a
  32,767-byte module. The mathematical target is 32,882, so checked unsigned
  arithmetic rejects it as out of bounds. On a 16-bit signed intermediate, the
  old addition overflows with overflow checks enabled; wrapping arithmetic
  yields a negative target and rejects, but reports the clamped index 0. The
  arithmetic model is not a proof about all `usize` widths and does not claim
  execution on native 16-bit hardware.
- Reject unknown opcodes.
- Reject out-of-bounds and oversized constant-pool byte slices.
- Reject module code and constant-pool lengths that cannot be represented by
  the target index type without truncation, and preserve the length/error
  precedence above.
- Reject every fifth-byte ULEB value outside `0x00..=0x0f` as
  `ModuleError::TruncatedUleb`, without folding overflowing bits into the
  decoded length.
- Validate stack effects for straight-line programs.
- Validate stack effects across conditional branches.
- Execute blink bytecode on a fake board and assert ordered GPIO operations.
- Golden byte tests for host SDKs.

## Future Extensions

- `CALL_COMPACT_0..63` opcodes that encode common capability ids in one byte.
- Event wait instructions for pin interrupts and sensor thresholds.
- Constant pool entries for strings and byte arrays.
- Signed arithmetic and fixed-point helpers (unsigned `u32` operations and
  locals are defined above).
- Program sections for debug symbols and source maps.
