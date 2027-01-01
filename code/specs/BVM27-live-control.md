# BVM27 — Live control: uploads of any advertised size, and stopping a run

**Status:** proposed design, revision 5, 2026-12-28 (after seven review
rounds, amended to W0's measurements, and brought up to date with BVM22
step 1, which has landed on the base below). No implementation; W0's
baseline is measured ([4.5](#w0-baseline-measured-2026-12-28)). The
specification amendments of W0b are made, except for two documents that are
not on this base ([Amendments](#7-amendments)). Scope: V1.
**Issues:** #24181 (uploads), #24182 (stop).
**Base:** `4a7b0ff99d`, the integration of BVM22 step 1 with the W0 branch.
The document was written on `f79f0916ad` of `claude/bvm22-step1`, before
that step's fix round ended; where it met those fixes it already followed
them, and [Where BVM27 meets BVM22 step 1](#where-bvm27-meets-bvm22-step-1)
is checked against the code that landed.
**Changes:** [BVM01](BVM01-board-vm-protocol.md),
[BVM03](BVM03-board-vm-rust-runtime.md),
[BVM04](BVM04-board-vm-host-sdks.md),
[BVM22](BVM22-static-capability-tables.md), BVM04e / BVM04h,
[BVM09](BVM09-board-vm-protocol-conformance-corpus.md),
[BVM14](BVM14-board-port-contract-and-qualification.md) and
[BVM20](BVM20-interactive-to-native-benchmark.md); see
[Amendments](#7-amendments).

Nothing is released, so every old path named here is deleted in the step that
replaces it. There is no compatibility layer and no second wire form.

## The two defects

Both are reproduced by the tests in `board-vm-port-tests` (commit
`0c03d63ab8`, branch `claude/board-vm-stop-upload-repro`).

**Uploads.** A board advertises a program store of 8,192 bytes (ESP32, Pico)
or 4,096 (Uno R4, TCP). No serial port can receive more than 248.

```text
host                                  board
  PROGRAM_CHUNK(offset 0, whole module) ->
                                        copies the bytes, then echoes them
                                        into a 256-byte payload buffer
  n <= 248   fits
  n >= 249   the echo does not fit: BoardFault
  n >= 496   the request does not fit the board's frame: no reply at all
  n >= 505   the client cannot build the frame: local OutputTooSmall
```

The client never splits a module, the three failures look unrelated, `sim://`
accepts 504 bytes and so hides the limit, and `PROGRAM_BEGIN` clears the
loaded program, so a failed upload also loses the one that worked.

**Stop.** A host cannot reliably stop a program.

| Observed | Where |
| --- | --- |
| A foreground `RUN` executes inside the frame handler and reads no bytes, so `STOP` waits until the run ends | every port |
| `time_budget_ms` is encoded, decoded and read by nothing | every port |
| A background run gets one slice and never advances, while the board answers `running` | ESP32, Pico, Uno R4 UART server, bench live loop, loopback / `sim://` |
| The foreground instruction budget is whatever the host sends, up to 2^32 | every serial port; only the TCP server caps it |
| The client's `run` holds the client until the report arrives, so it cannot send `STOP` at all | `board-vm-client` |
| The serial client's timeout is 1 s whatever the run was asked to do | `board-vm-serial` |

## Decisions

| # | Question | Decision |
| --- | --- | --- |
| 1 | How a chunk is acknowledged | By program id, offset, length and the next offset the board expects. No echo |
| 2 | Who splits | The host, into chunks of at most the `max_chunk_bytes` the board states for this upload, never more than `max_frame_payload - 8` |
| 3 | Chunk order | In order only. A chunk starts where the last one ended, or repeats the last accepted chunk exactly |
| 4 | Integrity | CRC-32 over the whole module, declared in `PROGRAM_BEGIN`, checked at `PROGRAM_END` before validation |
| 5 | Replacing a program | An upload is written into free space of one program arena and becomes a program only when `PROGRAM_END` has validated it. Until then nothing about loaded programs, runs or resources changes. The commit itself releases everything the VM holds, as `PROGRAM_BEGIN` did |
| 6 | A board with no room for both | It answers `ProgramSpaceUnavailable`. The host may repeat `PROGRAM_BEGIN` with `discard_first`, which states that a failed upload leaves no program |
| 7 | One run engine | A foreground run and a background run are the same engine: the firmware loop looks at the transport, then runs a slice. The only difference is when `RUN` is answered |
| 8 | How `STOP` reaches a run | As an ordinary frame, read between slices by the transport's nonblocking read. A slice ends only at a check point of BVM03, or inside a sleep. The interpreter's loop gains no instruction |
| 9 | What bounds a slice | An instruction quantum (the existing meter), a wall-clock quantum tested when a waiting call returns, and sleeps that yield |
| 10 | `time_budget_ms` | Honoured: wall time of the whole run on the board's clock, checked between slices |
| 11 | Foreground budgets | Capped on every port by two port constants. A request above a cap is refused, not clamped |
| 12 | Background runs | Every V1 firmware loop drives them, because the same loop drives foreground runs. Feature bit `background_runs` says so; a board without it refuses a background `RUN` with `UnsupportedCapability` |
| 13 | Continuing a foreground run | Not possible. A foreground run that ends for any reason is over and released (BVM22). A program that must outlive one request runs in the background |
| 14 | What a host can know about a run | The board keeps a **last-run record**. `RUN_STATUS` reads it, and a `RUN` repeated with the same request id in the same session returns it instead of running again. A session is numbered by the board, one per `HELLO`; `RUN` names the session it was sent for and is refused in any other; nothing is required of the host's nonce. So `RUN` is safe to repeat, and a lost request, a lost report, a stop and a reboot are four distinguishable things |
| 15 | Writes | A transport write is bounded like a read. A response that cannot be written in time is dropped and counted; the loop never blocks |
| 16 | Ejected images | The same ways to end a run. The stop source is injected by the image instead of read from a frame; there is no default |
| 17 | Host timeouts | Computed per request from the budget the host sent and the board's table, never a fixed second for `RUN` |

## Trust model

BVM27 adds no security boundary, and nothing in it should be read as one.

- **No request is authenticated.** Whoever can write to the link has full
  control: of the program, of every output the board can drive, of stored
  programs, and of the bootloader (`BOOTLOADER_REBOOT`). A second host on
  the same link is as trusted as the first.
- **One host per session.** A session is what one `HELLO` started, and the
  protocol assumes one host uses it. `RUN` names its session
  ([2.3](#23-the-last-run-record-and-run_status)), so a host that sent its
  own `HELLO` can neither have its `RUN` executed in another host's session
  nor be handed another session's report. That is protection against
  accidents between hosts that each greet the board. It is not isolation:
  the session number is in every `RUN_STATUS` answer, so a second host that
  sends no `HELLO` can read it and act inside the first host's session, and
  the two are then indistinguishable to the board. In particular a `RUN`
  from one of them with the request id and payload of the other's is taken
  for a repeat and answered with the other's report. That is the residual
  case, and it is the same statement as the first bullet: access to the
  link is full control. Only `RUN` names a session, because only `RUN` is
  promised to run once; `STOP`, the upload requests and the rest act on
  whatever session is current.
- **CRC-32, the request id, the session number and the boot nonce detect
  accidents only.** They are not secret, not unpredictable in any sense an
  attacker must respect, and must never be used as a security value, in this
  specification or a later one. A CRC-32 collision is trivial to construct
  on purpose. So `already_loaded` is not a defence: someone with the link
  can preload a different module of the same id, length and CRC, and an
  upload made without `force` will then run theirs.
- **`STORE_PROGRAM` states what it expects.** Today it carries only an id,
  so a commit by another host between this host's `PROGRAM_END` and its
  `STORE_PROGRAM` would be what gets persisted. `STORE_PROGRAM` gains
  `total_len` and `program_crc32`, and the board refuses with
  `ProgramNotLoaded` unless the loaded program has that id, length and CRC.
  This closes the accidental race. It does not stop a deliberate one, for
  the reason above.
- **`RUN_STORED` is not yet under the session rule.** No port serves it
  (every device answers `UnsupportedMessage`), so nothing is exposed today.
  It starts a run, so before any port implements it, it must get the checks
  `RUN` has: `NoSession` before the first `HELLO` since boot, and a
  `session` field tested for `StaleSession` before anything starts. BVM01
  says the same, and W14, or whichever change first serves `RUN_STORED`,
  carries it.
- **The TCP server binds loopback only; a non-loopback bind is refused**
  (`NonLoopbackBind`, `board-vm-tcp-server`). Every local process can still
  reach it, and each has full control of the board.
- **Request floods are accepted.** A host can send bytes without end. The
  board's memory is fixed, one `poll` reads a bounded number of bytes, and
  runs keep advancing. On a UART whose receive buffer drops, a flood can
  push a `STOP` out of the buffer; the flooding party already had control.
- **Authenticated uploads** (signed modules, or a pairing secret
  established out of band) are out of scope for V1 and are an
  [owner question](#8-owner-questions) for later. Wireless transports
  (BVM16) must not ship without an answer to it.

## 1. Upload

### 1.1 Sizes, and one place they are stated

Each port crate exports one constant, `PORT_LIMITS`, and its firmware, its
host table (BVM22 section 3) and its virtual board ([1.8](#18-the-simulator-and-the-fakes))
are all built from it.

```rust
pub struct PortLimits {
    pub max_frame_payload: u16,          // P: largest payload either side sends
    pub wire_bytes: usize,               // receive buffer for one encoded frame
    pub raw_bytes: usize,                // one decoded frame
    pub rx_buffer_bytes: usize,          // what the transport holds unread
    pub rx_overflow: RxOverflow,         // Drops or Blocks: what the port's whole receive
                                         // path does when full, not what its link does
    pub write_deadline_ms: u16,          // see 2.3
    pub tx_bytes_per_second: u32,        // slowest rate the port's link is used at
    pub boot_nonce: BootNonceSource,     // see 2.3
    pub program_arena_bytes: usize,      // A: see 1.4
    pub max_program_bytes: u32,          // M: largest module accepted
    pub program_slots: usize,            // loaded programs; 1 in V1
    pub background_runs: bool,           // see 2.7
    pub slice_instructions: u32,         // q: see 2.2
    pub poll_interval_ms: u16,           // see 2.2
    pub clock_tick_ms: u16,              // largest step of now_ms; 1 on the V1 ports
    pub peak_instructions_per_second: PeakRate, // no program runs faster; measured on
                                         // one dispatch form; see 2.2 and 2.6
    pub max_foreground_instructions: u32,
    pub max_foreground_ms: u32,
    pub stop_latency_ms: Timing,         // worst case, see 2.5
    pub end_timeout_ms: Timing,          // worst case of PROGRAM_END:
                                         // validation, the release at commit, packing
    pub store_timeout_ms: Timing,        // worst case of STORE_PROGRAM
    pub vm_stack_bytes: usize,           // the VM's own stack; 0 = it runs on the port's
                                         // main or task stack. See 4.5
    pub image_watchdog_ms: u32,          // period of the watchdog the IMAGE owns and
                                         // feeds after each clean poll; 0 = none. See 4.5
}
```

```rust
pub enum Timing {
    Provisional(u32),                            // computed, not measured: unqualified
    Qualified { ms: u32, record: &'static str }, // measured in W13; names its record
    NotServed,                                   // the port does not serve the request
}
```

A timing is never a bare number, so a placeholder cannot pass for a
measurement and a zero cannot ship: 0 is refused in both variants at compile
time, `NotServed` is accepted only for `store_timeout_ms` and only on a port
without `stored_programs`, and such a port must say `NotServed`. A port with
any `Provisional` timing is **unqualified**: its host table says so, the CLI
says so once per session, and an image built for release (the `qualified`
build that BVM14 signs off) does not compile. Only a W13 commit that names
the qualification record may write `Qualified`. Hosts use a provisional
value as they would a qualified one; it is chosen to be long, not short.

`frame(n)` below is the wire length of a frame with an `n`-byte payload:
`n + 9` raw bytes, plus COBS and the delimiter.

The device and endpoint types assert at compile time:

```text
raw_bytes   >= P + 9         version, flags, type, id (2), length (<= 2), CRC (2)
wire_bytes  >= frame(P) = raw_bytes + ceil(raw_bytes / 254) + 1
every response the device can encode is at most P bytes
P >= 96                      HELLO_ACK and RUN_STATUS fit
slice_instructions > 0, poll_interval_ms > 0, tx_bytes_per_second > 0
                             each is a divisor or a loop bound
0 < clock_tick_ms <= poll_interval_ms
                             so a working clock moves within any 2 · poll ms of
                             sleep, and the stuck-clock test of 2.2 cannot
                             fire on it
peak_instructions_per_second.per_second > 0
peak_instructions_per_second.measured_on == board_vm_runtime::DISPATCH_FORM
                             a peak measured on another dispatch loop does not build
peak_instructions_per_second.cpu_hz == the port's clock constant
                             nor one measured at another clock speed
STUCK_CLOCK_INSTRUCTIONS = (2 · poll_interval_ms + clock_tick_ms)
                           · peak_instructions_per_second / 1000   (in u64, rounded down)
                         fits in a u32 and is at least slice_instructions
max_foreground_instructions = 2 · peak_instructions_per_second · max_foreground_ms / 1000
                             (in u64) fits in a u32
rx_buffer_bytes >= 2 · frame(R)   R = the largest request that is not a chunk:
                                  HELLO with a 32-byte host name, 39 bytes;
                                  so at least 100 (this also covers the 64
                                  bytes of control requests of 2.4)
write_deadline_ms >= 2 · frame(P) · 1000 / tx_bytes_per_second
                             a response that the link can carry is never dropped
arena_need(max_program_bytes) <= program_arena_bytes
POLL_BOUND_MS = max(end_timeout_ms, store_timeout_ms where served) + stop_latency_ms
                             the longest one poll may take (2.5), from the Timing
                             values, provisional or qualified
image_watchdog_ms == 0  or  image_watchdog_ms >= 2 · POLL_BOUND_MS
                             so raising a timing (W13, W15) without raising the
                             watchdog does not build
vm_stack_bytes > 0  implies  image_watchdog_ms > 0
                             an image with its own VM stack has the halt of 4.5,
                             and a halt needs a watchdog to end it
image_watchdog_ms > 0  implies  the port does not advertise BVM22 bit 13 (`watchdog`)
                             unless it names a different timer for it (4.5)
```

So a frame whose payload is at most `P` always fits, in both directions, and
"response too large for the board" cannot happen for an upload.

**Chunks while a run exists.** A slice is not reading the transport. On a
port whose receive buffer drops what does not fit (`rx_overflow = Drops`), a
chunk frame that arrives during a slice, and the host's one repeat of it,
must both fit:

```text
max_chunk_bytes, idle             = P - 8
max_chunk_bytes, a run exists     = P - 8                      if rx_overflow = Blocks,
                                                               or rx_buffer_bytes >= 2 · frame(P)
                                  = largest n with 2 · frame(n + 8) <= rx_buffer_bytes
                                                               otherwise
```

Both values are `const` per port, and both are in the host table (the
second as `run_time_max_chunk_bytes`; 0 means the port serves no uploads
while a run exists). The board picks one when `PROGRAM_BEGIN` arrives and
states it in the response; the host never guesses which applies.

On a port where the two values differ, a run that starts after an upload
began would leave that upload sized for an idle board. So there, and only
there, **a background `RUN` that actually starts discards a staging upload
that was given the idle value.** A `RUN` that is refused, or that is a
repeat of the recorded request id, discards nothing. The `RUN` proceeds. The uploader's next request is answered
`UploadDiscardedByRun` (`0x0219`), a code of its own so that it is not taken
for a lost session, and it starts again at the smaller size. Refusing the
`RUN` instead would let one abandoned upload block every background run
until something discarded it.

A port whose second value would be below 16 sets it to 0 and answers
`PROGRAM_BEGIN` with `UploadsUnavailableDuringRun` (`0x021A`) while a run
exists.

**Endpoint buffers, decided in W0.** Today's buffers are wire 1,024, raw 512
and payload 256. The assertions allow wire 271 and raw 265 with the same
payload. W0 built both and measured the difference: exactly 1,248 bytes of
static RAM on each of the three live images. **V1 takes wire 271, raw 265,
payload 256 on every port.** No frame a host may send is longer, and on the
Uno R4 the saving is about an eighth of the RAM left after static data.

#### `PORT_LIMITS` values chosen in W0

From the measurements of [4.5](#w0-baseline-measured-2026-12-28). "Not
measured" is not a pass; the field stays open until a step measures it.

| Field | ESP32 DevKit V1 | Pico | Uno R4 WiFi (UART bridge) | From |
| --- | ---: | ---: | ---: | --- |
| `max_frame_payload` / `wire_bytes` / `raw_bytes` | 256 / 271 / 265 | 256 / 271 / 265 | 256 / 271 / 265 | above |
| `rx_buffer_bytes` | 4,096 | 4,096 | 512 | receive test; see the note |
| `rx_overflow` | Drops | Drops | Drops | receive test; see the note for the Pico |
| `tx_bytes_per_second` | 89,000 | 500,000 | 11,100 | measured 89,244 / 885,622 / 11,176; the Pico's depends on the host, so it is set below the measurement |
| `write_deadline_ms` | 20 | 20 | 100 | assertion needs at least 7 / 2 / 49 |
| `slice_instructions` | 2,048 | 1,024 | 1,024 | [2.5](#25-cost-and-bounds) |
| `poll_interval_ms` | 10 | 10 | 10 | |
| `clock_tick_ms` | 1 | 1 | 1 | largest step seen, 30 windows of 100 ms |
| `max_foreground_ms` | 10,000 | 10,000 | 10,000 | a choice, not a measurement |
| `peak_instructions_per_second`: `per_second` | 6,250,000 | 4,550,000 | 2,250,000 | measured 6,193,926 / 4,549,646 / 2,229,474 (largest of 30: 6,200,127 / 4,549,646 / 2,231,706), rounded up to the next 50,000 |
| its `cpu_hz` | 240,000,000 | 125,000,000 | 48,000,000 | the clock the image ran at |
| its `measured_on` (all `Interpreter1`) | meter in memory, hot path in RAM | default meter, hot path in RAM | default meter, hot path in flash | the runtime features each bench image was built with |
| `STUCK_CLOCK_INSTRUCTIONS` (derived) | 131,250 | 95,550 | 47,250 | 21 ms at the peak rate; [2.2](#22-what-ends-a-slice) |
| `max_foreground_instructions` (derived) | 125,000,000 | 91,000,000 | 45,000,000 | [2.6](#26-budgets) |
| `max_chunk_bytes`, idle / a run exists | 248 / 248 | 248 / 248 | 248 / 237 | the formulas above; worked below for the Uno R4 |
| `vm_stack_bytes` | 0 (8,192-byte loop task) | 0 (main stack) | 4,096 | [4.5](#w0-baseline-measured-2026-12-28) |
| `image_watchdog_ms` | 0 | 0 | at least 5,400 (`2 · (2,000 + 700)`, provisional), rounded up to a period the independent watchdog offers | [4.5](#w0-baseline-measured-2026-12-28); W7 picks the period, W13 qualifies it |
| `stop_latency_ms` | `Provisional(250)` | `Provisional(300)` | `Provisional(700)` | twice the bound of [2.5](#25-cost-and-bounds) with a sleep as the only waiting call (103 / 134 / 327 ms), rounded up to 50. **Not measured**; W13 |
| `end_timeout_ms` | `Provisional(900)` | `Provisional(200)` | `Provisional(2000)` | twice W0's whole 248-byte upload (13.1 / 2.9 / 58.0 ms, which contains its `PROGRAM_END`) scaled to `max_program_bytes`, rounded up to 100. **Not measured**; W13, and W15 with translation |
| `store_timeout_ms` | `NotServed` | `NotServed` | `NotServed` | none of the three images stores programs. A port that does starts from twice its flash part's stated worst erase and program time for the sectors it writes, as `Provisional` |

The provisional `stop_latency_ms` covers an image whose only waiting call is
a sleep, which is what the bench images are. A port whose features include a
longer waiting call adds BVM03's wall-time bound for the longest of them
before it may state even a provisional value.

**Note on the receive figures.** They are those of the BVM20 bench's
transports, the only live transports run on these boards.

- ESP32: the bench calls `Serial.setRxBufferSize(4096)`. `board-vm-esp32-firmware`
  takes an injected byte stream, so a firmware's own capacity is whatever its
  driver provides, and it must state it. 4,288 bytes survived 31 of 31 tries
  and 4,608 lost 396.
- Pico: USB CDC itself blocks (the host's write of 4,096 bytes or more did
  not return until the board read again). The bench port's 4,096-byte ring
  behind it **drops** what does not fit while it is being drained: nothing
  lost up to 4,608, 2,668 lost of 8,192. `rx_overflow` describes the whole
  path from the wire to `try_read_byte`, so **the Pico is `Drops` at 4,096**,
  and every rule for a `Drops` port applies to it (the control-request
  allowance, the chunk formula, the flood row of the transport contract).
  4,096 is at least 2 · `frame(256)` = 536, so its two chunk sizes are both
  248. `board-vm-pico-firmware` takes an injected byte stream; a production
  transport is a different receive path and is **not measured**. It is
  measured in W13, and it may state `Blocks` only if that measurement shows
  it (the receive row of 4.5). Until then no Pico image states `Blocks`.
- Uno R4: 512 bytes survive, everything after is lost. Worked through with
  `frame(n)` = `n + 9` raw bytes, plus `ceil(raw / 254)`, plus 1:

  ```text
  frame(256)     = 265 + 2 + 1 = 268      2 · 268 = 536 > 512: the sizes differ
  a chunk of n   : payload n + 8, raw n + 17
  n = 237        : raw 254, frame 254 + 1 + 1 = 256      2 · 256 = 512 <= 512
  n = 238        : raw 255, frame 255 + 2 + 1 = 258      2 · 258 = 516 >  512
  ```

  So `max_chunk_bytes` is 248 idle and **237 while a run exists**, the
  shrink rule above gives exactly that, and because the two differ **the
  `UploadDiscardedByRun` rule applies to this port**: a background `RUN`
  that starts discards a staging upload that was given 248. 237 is not below
  16, so uploads during a run are served. The compile-time assertion on the
  receive buffer is about the largest request that is **not** a chunk
  (`2 · frame(39)` = 100 <= 512), not about `frame(P)`, so it holds for
  these values; the assertions deliberately do not require
  `rx_buffer_bytes >= 2 · frame(P)`, and the chunk formula is what takes up
  the difference. W1's compile-fail tests include a port with a 99-byte
  buffer (refused) and this port's 512 (accepted, 237).
- The Uno R4's SerialUSB and UART servers (`board-vm-uno-r4-firmware`) were
  not run: not measured.

### 1.2 Messages

`PROGRAM_BEGIN` request:

```text
program_id: u16
format: u8            # 0x01 = BVM bytecode module
flags: u8             # bit 0: discard_first; bit 1: restart; bit 2: force;
                      # bits 3..7 must be 0
total_len: u32
program_crc32: u32    # CRC-32 (IEEE) of the whole module
```

`PROGRAM_BEGIN` response:

```text
program_id: u16
state: u8             # 0 = receiving, 1 = already_loaded
next_offset: u32      # where the next chunk must start
max_chunk_bytes: u16  # the most bytes one chunk of this upload may carry
```

`PROGRAM_CHUNK` request (unchanged):

```text
program_id: u16
offset: u32
bytes: byte_array     # at most max_chunk_bytes
```

`PROGRAM_CHUNK` response:

```text
program_id: u16
offset: u32           # of the chunk acknowledged
len: u16              # of the chunk acknowledged
next_offset: u32      # offset + len
```

`PROGRAM_END` request (unchanged): `program_id: u16`.

`PROGRAM_END` response:

```text
program_id: u16
total_len: u32
program_crc32: u32    # computed by the board over the bytes it holds
```

The chunk header is 8 bytes (id 2, offset 4, a two-byte length), so the
largest chunk is `P - 8`: 248 bytes on every V1 port.

| Module | Chunks at 248 bytes | Bytes on the wire, about |
| ---: | ---: | ---: |
| 248 | 1 | 300 |
| 4,096 | 17 | 4,800 |
| 8,192 | 34 | 9,500 |

At 115,200 baud that is about 0.9 s for 8,192 bytes, one request in flight at
a time.

### 1.3 The board's rules

The board keeps one **staging upload**: program id, declared length and CRC,
`received_len`, and the offset and length of the last accepted chunk.

`PROGRAM_BEGIN`, in this order:

1. A foreground run is in flight: `Busy`. A release is pending (BVM22):
   `BoardFault`, "resource cleanup failed".
2. Unknown format or reserved flag bits: `InvalidFrame`.
3. `total_len` shorter than a module header: `InvalidProgram`. `total_len`
   above `max_program_bytes`: `ProgramTooLarge`.
4. A loaded program has the same id, length and CRC, and `force` is clear:
   the staging upload, whatever it holds, is discarded, and the answer is
   `already_loaded` with `next_offset = total_len`. The host sends no chunks
   and no `PROGRAM_END`.
5. The staging upload has the same id, format, length and CRC, and `restart`
   is clear: answer `receiving` with its `received_len`. This is how a host
   continues after `ChunkOutOfOrder`, and what makes a repeated
   `PROGRAM_BEGIN` harmless.
6. Otherwise the staging upload is discarded and a new one starts, if there
   is room ([1.4](#14-atomic-replace-and-its-ram)). If there is not: with
   `discard_first` clear, `ProgramSpaceUnavailable`; with it set, the program
   this upload would replace is dropped first (a run of it is stopped and
   released as for `STOP`; if the release fails the request is refused with
   `BoardFault` and nothing is dropped). `discard_first` drops nothing when
   there is room without it.

**Which program an upload replaces.** With `program_slots = 1` it is the
slot's occupant, **whatever its id**: the board holds one program, and a
successful upload of any id becomes that program. With more slots (W14) it is
the program with the same id, or nothing if a slot is free.

The two flags switch off one step each, and are independent:

| Flag | Switches off | Set by the host |
| --- | --- | --- |
| `restart` | step 5, continuing a staging upload | on the first `PROGRAM_BEGIN` of every upload, so bytes staged by an abandoned upload are never continued by accident; clear only to continue the upload it is in the middle of |
| `force` | step 4, `already_loaded` | only when the caller asks for the bytes to be sent whatever is loaded, and by every flow that ends in `STORE_PROGRAM` |

So the ordinary upload (`restart`, not `force`) of a module that is already
loaded is one exchange, on every board, and never needs `discard_first`.

`PROGRAM_BEGIN` does not stop a run, release resources or clear a program,
except in the `discard_first` case just stated.

`PROGRAM_CHUNK`, in this order:

| Condition | Answer |
| --- | --- |
| A foreground run is in flight | `Busy` |
| The staging upload was discarded by a background `RUN` (1.1) | `UploadDiscardedByRun`, once; the mark is cleared by the next `PROGRAM_BEGIN` |
| No staging upload, or another program id | `NoUploadInProgress` |
| `len == 0`, or `len > max_chunk_bytes` for this upload | `InvalidFrame` |
| `offset` and length equal the last accepted chunk, and the bytes equal what is held | the same acknowledgement again |
| `offset` and length equal the last accepted chunk, and the bytes differ | `ChunkConflict`; **the staging upload is discarded** |
| `offset != received_len` | `ChunkOutOfOrder`, with `detail = received_len`; the staging upload is unchanged |
| `offset + len > total_len`, or the sum overflows | `ChunkOutOfRange` |
| otherwise | copy, `received_len += len`, acknowledge |

A chunk that arrives late from an earlier, abandoned upload (a delayed
duplicate, or a second host) is either out of order, or a repeat of the last
chunk with other bytes. The first changes nothing. The second discards the
staging upload rather than leave bytes of two uploads mixed in it; the CRC
at `PROGRAM_END` would catch the mix, but only after the whole upload.

Today's device accepts a chunk at any offset and tracks only the highest end
it has seen, so a module with a hole reaches the CRC check. In-order chunks
remove holes by construction.

`PROGRAM_END`, in this order:

| Condition | Answer |
| --- | --- |
| A foreground run is in flight | `Busy` |
| A release is pending | `BoardFault`, "resource cleanup failed" |
| The staging upload was discarded by a background `RUN` (1.1) | `UploadDiscardedByRun`, once; the mark is cleared by the next `PROGRAM_BEGIN` |
| No staging upload for this id, but a loaded program with this id | the acknowledgement for that program (a repeated `PROGRAM_END` is harmless) |
| No staging upload for this id | `NoUploadInProgress` |
| `received_len != total_len` | `UploadIncomplete`, `detail = received_len`; the staging upload stays, so the host can continue |
| CRC differs | `ProgramCrcMismatch`; the staging upload is discarded |
| Validation fails (BVM02, and the feature bit of every call after BVM22 step 3) | `InvalidBytecode` with the offset; the staging upload is discarded |
| The module is flagged `FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES` | `InvalidProgram`, "persistent handles are not supported on a live device"; the staging upload is discarded ([1.9](#19-what-a-commit-releases)) |
| The release that precedes the commit fails ([1.4](#14-atomic-replace-and-its-ram)) | `BoardFault`, "resource cleanup failed". A run in progress is dropped (BVM22), **the staging upload is discarded**, the old program stays loaded, and the release stays pending. A repeated `PROGRAM_END` therefore meets the pending release and commits nothing |
| otherwise | commit ([1.4](#14-atomic-replace-and-its-ram)), acknowledge |

What discards the staging upload, in one place:

| Event | Staging upload |
| --- | --- |
| `HELLO`, `RESET_VM`, a board reset | discarded |
| `PROGRAM_BEGIN` that does not continue it (including `already_loaded`) | discarded |
| A background `RUN`, on a port whose chunk size shrinks while a run exists, when the staging upload has the idle size | discarded, and marked for `UploadDiscardedByRun` |
| `ChunkConflict`, `ProgramCrcMismatch`, a validation failure, a failed release at `PROGRAM_END` | discarded |
| `STOP`, any other `RUN` (with or without `reset_vm_before_run`), `RUN_STATUS`, `PING`, `ChunkOutOfOrder`, `ChunkOutOfRange`, `UploadIncomplete` | kept: an upload is not a resource of the VM |

### 1.4 Atomic replace, and its RAM

Programs live in one arena.

```text
arena: [u8; A]

| loaded program(s), packed from offset 0 |  staging upload  |   free   |
0                                         used               used + received_len
```

- The staging upload is written directly after the loaded programs, in bytes
  no loaded program refers to.
- **Commit** is two steps in a fixed order. First, everything the VM holds
  is released ([1.9](#19-what-a-commit-releases)); if that fails the commit
  is refused. Then one assignment to the slot table: the slot now names the
  staged bytes. Before the assignment, every failure leaves the table as it
  was. After it, the bytes the slot named before are free, and the arena is
  packed again (one `copy_within` of at most `A` bytes).
- A run in progress keeps its place by code offset, not by address, and
  packing happens in the frame handler, between slices, so a program of
  another slot may move while it is paused.

Room is decided at `PROGRAM_BEGIN`, so no chunk is sent for an upload that
cannot be committed:

```text
need = arena_need(total_len)      # total_len today; see 1.7 for BVM25
free = A - sum of loaded programs' arena bytes

total_len > M     ProgramTooLarge
need <= free      receiving (and a free slot, when program_slots > 1)
otherwise         ProgramSpaceUnavailable (detail = free);
                  with discard_first, the program this upload replaces is
                  dropped and the test is made again
```

**Two advertised numbers.** A host table carries both, and they are
different things:

| Number | Meaning | Definition |
| --- | --- | --- |
| `max_program_bytes` (`M`) | the longest module the board ever accepts | a port constant with `arena_need(M) <= A` |
| `atomic_replace_bytes` | the longest module that replaces **any** loaded program without `discard_first` | the largest `n <= M` with `arena_need(n) + arena_need(M) <= A`; 0 if there is none |

A module longer than `atomic_replace_bytes` may still be replaced atomically
when what is loaded happens to be small; the board decides from the real
free space, and the number is only what the host can promise in advance.

RAM, with `S` = `program_slots`:

| Item | Bytes |
| --- | ---: |
| Staging state (id, flags, length, CRC, received length, last chunk) | 24 |
| Slot table (id, offset, source length, image length, CRC) | 16 · S |
| Last-run record, with the request it compares repeats against, and its session number ([2.3](#23-the-last-run-record-and-run_status)) | 88 |
| Run state (owed sleep, stuck-clock accounting with its wrapping instruction counter, budgets, the waiting request). 88 is what W5 built, on `thumbv6m`, for the cursor and the runtime; W6b's budgets and waiting request come on top | 88 |
| The arena | `A` (already there as `[u8; MAX_PROGRAM_BYTES]`) |

There is no second program buffer. What a port chooses is `A`, and `A` is
**not fixed by this document**: it depends on `arena_need`, which BVM25
defines. The proposal is stated in terms of it:

| Board | Static RAM of the live bench image today | `A` today | `M` | Proposed `A` | `atomic_replace_bytes` |
| --- | ---: | ---: | ---: | --- | ---: |
| ESP32 DevKit V1 | 41,180 | 8,192 | 8,192 | `2 · arena_need(8,192)`; 16,384 with today's identity | 8,192 |
| Raspberry Pi Pico | 29,260 | 8,192 | 8,192 | `2 · arena_need(8,192)`; 16,384 today | 8,192 |
| Arduino Uno R4 WiFi (32 KB RAM, 1 KB main stack, the VM on its own stack) | 22,852 | 4,096 | largest `n` with `arena_need(n) <= 4,096`; 4,096 today | 4,096 (+0) | 0 |
| TCP virtual board | host | 4,096 | as the board it models | | |

The TCP server is a virtual board ([1.8](#18-the-simulator-and-the-fakes)): every `PORT_LIMITS` field it has, `peak_instructions_per_second` and the clock included, is that of the board it models, not a property of the host it runs on.

The static RAM column is each board's own toolchain report for the BVM20
live image as W0 built it (commit `c2c857daab`); those are the only full live
images that run on these boards. The
Uno R4 image has 9,916 bytes between its static RAM and the end of memory
for the main stack and the core's heap, so it keeps one arena's worth.

What V1 adds to and takes from those figures. Only the first two rows are
measurements:

| Static RAM, bytes | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| Live image as measured (the Uno R4's includes the bench's 2,048-byte VM stack) | 41,180 | 29,260 | 22,852 |
| With wire 271 and raw 265 (measured: 1,248 less) | 39,932 | 28,012 | 21,604 |
| The VM stack at 4,096 instead of 2,048 ([4.5](#w0-baseline-measured-2026-12-28)) | | | +2,048 |
| Staging, one slot, the record and the run state (the table above: 216, as of W5), less what they replace, which W0 did not size separately | +216 | +216 | +216 |
| A second arena's worth, if W15 adopts it | +8,192 | +8,192 | +0 |
| Expected as of W5, by arithmetic; W6b's budgets and waiting request are not in it | 48,340 | 36,420 | 23,868, plus a guard if one is needed |
| A guard region below the VM stack, only if the stack cannot be placed lowest in RAM ([4.5](#w0-baseline-measured-2026-12-28)) | | | +0, or the largest frame rounded up (W7) |
| Left of the Uno R4's 32,768 for its 1 KB main stack and the core's heap | | | 8,900 as of W5, less the guard |

W13 records the real figures, for each Uno R4 image (the UART bridge server
and the SerialUSB server, whose static RAM W0 did not measure), and the
**heap high-water mark** of the core's allocator after the whole
qualification table has run. The pass line is numeric:

```text
static RAM + main stack (1,024 unless W7 grows it) + heap high-water + 1,024 (never used) <= 32,768
```

With the 23,868 bytes expected as of W5 of static RAM that allows a heap high-water
of 6,852, less any guard and any growth of the main stack. An image that does not report its heap high-water does not pass. If BVM25's
image is larger than its source, the Uno R4's `M` falls below 4,096 and the
larger boards' `A` rises; both are decided in W15, with measurements.

**What the fast form adds ([BVM25](BVM25-fast-form-for-the-live-interpreter.md)
5.4, measured 2026-12-29).** No board enables it yet, so these come from a
probe, not from a shipped image: the bench firmware built for each port
without and with the fast form, as link-time-optimised static libraries
(`code/fixtures/board-vm/esp32-bench/fast_size.py`), and subtracted. The same
script holds each port to the budget in the last rows and fails when a figure
is over it or cannot be taken.

The script also watches the hot paths, in two ways. Relative rules compare the
build without the fast form to the build with it (the stack interpreter's RAM
loop reaches the same things as often; `call` gains only named targets): they
guard "the fast feature must not slow the stack interpreter", and a change made
to both builds passes them. A committed baseline per port
(`hot_path_<port>.txt`, for the ports that run loops from RAM) lists what
`board_vm_run` and `board_vm_call` reach in the fast build and how often, and
any difference fails: it guards hot-path changes in general. It is rewritten
only with `--update-baseline`, so such a change is a reviewed diff. Neither
check sees a path grow slower without reaching anything new.

| Bytes | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| Fast-image cache (lent by the board) | 8,192 | 8,192 | 2,048 |
| `FastForm`, its 256-byte frame included | 320 | 320 | 320 |
| Translation and check workspace | 1,204 | 1,204 | 1,204 |
| Growth of the image's own `.data` and `.bss` (runtime 52, cursor 4; on the Pico also the fast loop, placed in SRAM) | 56 | 2,456 | 56 |
| **Run-state RAM added** | **9,772** | **12,172** | **3,628** |
| Instruction RAM added (the fast loop in IRAM, less what the interpreter's code shrank) | 2,837 | 0 | 0 |
| Static data RAM, the table above plus the run state | 58,112 | 48,592 | 27,496 |
| Flash added (code, literals, read-only data) | 34,809 | 30,031 | 30,103 |
| Budget: run-state RAM / instruction RAM / flash | 9,900 / 3,072 / 38,500 | 12,300 / 0 / 33,000 | 3,700 / 0 / 33,000 |

**The Uno R4 takes no fast form for now** (BVM25, "The Uno R4: no fast form for
now"). With it, 32,768 - 27,496 = **5,272** bytes would be left for the
1,024-byte main stack and the core's heap, down from 8,900, and the heap
high-water the pass line above allows would fall from 6,852 to **3,224**, less
any guard and any growth of the main stack. Needed first: stack and heap
high-water marks on the board for both images (paint the stack; read the heap
top after a full session), the translator's deepest stack chain, the Uno's
cycles per instruction fast against stack, and the share of the corpus that
fits a 512-word cache. The 1,204-byte workspace is used only while translating
and is the cheapest RAM to recover.

**What these figures are not.**

- The loop is compiled against the bench's `BenchHal`, not against each port's
  HAL, so a shipped image's loop will differ.
- The two Arduino images link without link-time optimisation, so their flash
  figures will differ too.
- Stack use is **not measured**. These are static estimates from the built
  Thumb code (`stack_depth.py`), in bytes:

  | Chain from | Uno R4 | Pico |
  | --- | ---: | ---: |
  | Translation | 1,064 | 1,160 |
  | A fast slice | 1,584 | 1,920 |
  | A timed fast slice | 1,448 | 1,840 |
  | The stack interpreter's slice, same build | 1,376 | 1,544 |

  Each figure is the **deepest over every static path** of direct calls, not
  the depth of any run: the fast-slice chain goes through the interpreter
  fallback, `call_extended` and the DNS helpers, which the bench's programs
  never reach. It is also a **lower bound** on such a path, because the C
  hooks and interrupts count as zero; and it **includes the probe wrapper's
  own frame**, which a board's caller replaces with its own. The fast slice's
  figure was 2,648 bytes on the Uno R4 until `rebuild` stopped holding 32
  tagged values on the stack. BVM25 5.5 measures all of it on the boards.

**What a board too small for two copies does.** It says so, at
`PROGRAM_BEGIN`, with `ProgramSpaceUnavailable` and the free byte count. It
never drops a program on its own. The host then chooses:

| Host policy | Behaviour |
| --- | --- |
| `Atomic` | The upload fails with the typed error `ReplaceNeedsDiscard { free, need }`. The loaded program is untouched |
| `AtomicOrDiscard` | The host repeats `PROGRAM_BEGIN` with `discard_first`. The upload report says `replaced: Discarded`. If the upload then fails, the board has no program, and the error says so |

Proposed defaults: `AtomicOrDiscard` for an interactive session, `Atomic`
for any flow that ends in `STORE_PROGRAM`.

A consequence on a board whose `atomic_replace_bytes` is 0 (the Uno R4): a
store flow uploads with `force` and `Atomic`, `force` rules out
`already_loaded`, and nothing fits beside a loaded program of full size, so
the upload ends in `ReplaceNeedsDiscard` whenever anything large is loaded.
Storing on such a board therefore needs the caller to ask for the discard
explicitly. That is intended: the alternative is to trust a CRC-32 match as
identity, and no stronger digest is added to avoid it.

### 1.5 Typed errors at every size boundary

New error codes (BVM01), all in the program group:

| Code | Name | `detail` |
| ---: | --- | --- |
| `0x0210` | `ProgramTooLarge` | `max_program_bytes` |
| `0x0211` | `ProgramSpaceUnavailable` | arena bytes free now |
| `0x0212` | `NoUploadInProgress` | — |
| `0x0213` | `ChunkOutOfOrder` | the offset the board expects |
| `0x0214` | `ChunkOutOfRange` | `total_len` |
| `0x0215` | `ChunkConflict` | the chunk's offset |
| `0x0216` | `UploadIncomplete` | `received_len` |
| `0x0217` | `ProgramCrcMismatch` | the CRC the board computed |
| `0x0218` | `ProgramNotLoaded` | the id that is loaded, or `0xFFFF` if none |
| `0x0219` | `UploadDiscardedByRun` | — |
| `0x021A` | `UploadsUnavailableDuringRun` | — |

`detail` is the `ErrorPayload` field BVM01 calls `bytecode_offset`. The field
keeps its position and width and is renamed `detail`; for run-time and
validation errors it is still the bytecode offset.

`RUN` and `STORE_PROGRAM` naming a program id that is not loaded are refused
with `ProgramNotLoaded`. Today's device refuses a `RUN` whose id differs from
the loaded one with the untyped `InvalidProgram` (`handle_run`,
`run.program_id != self.program_id`); the refusal stays and gets its own
code.

Every boundary, and who reports it:

| Boundary | Host, before sending | Board, if a host sends it anyway |
| --- | --- | --- |
| Module longer than `max_program_bytes` | `ModuleTooLarge { len, max }` from the host table | `ProgramTooLarge` |
| Module fits an empty board but not beside what is loaded | — (the host may not know what is loaded) | `ProgramSpaceUnavailable` |
| Chunk above this upload's `max_chunk_bytes` | Cannot be built: the splitter takes it from the `PROGRAM_BEGIN` response | `InvalidFrame` |
| Any payload above `P` | `PayloadExceedsBoardLimit { len, max }` | `PayloadTooLarge` if the frame fits the board's wire buffer. A frame longer than the wire buffer is discarded to its delimiter with no reply, because it cannot be CRC-checked and its request id is not trusted |
| `max_frame_payload` in `HELLO_ACK` below 96, or above what the client's own buffers hold | `BoardFrameLimitUnusable { board, client }` at the handshake | — |
| A response longer than `P` | `ResponseTooLarge` (a board fault; the session ends) | Cannot be encoded: compile-time assertion |
| Chunk past the declared length | Cannot be built | `ChunkOutOfRange` |
| Fewer bytes than declared at `PROGRAM_END` | Cannot happen in the splitter | `UploadIncomplete` |
| Module shorter than a module header | `InvalidModule` | `InvalidProgram` at `PROGRAM_BEGIN` |

The client's `OutputTooSmall` for a module that is merely long is deleted: a
client with allocation sizes its buffers from `HELLO_ACK`; a fixed-buffer
client chunks by the smaller of its own payload capacity and the board's, and
refuses the handshake if it cannot hold a `P`-byte response.

### 1.6 The host

```text
upload(program_id, module, policy):
  refuse locally if len > table.max_program_bytes
  BEGIN(restart)
    ProgramSpaceUnavailable and policy allows  -> BEGIN(restart | discard_first)
    already_loaded                             -> done, nothing sent
  require ack.next_offset <= len, and while receiving
          1 <= ack.max_chunk_bytes <= P - 8
  offset = ack.next_offset; n = min(ack.max_chunk_bytes, client capacity)
  while offset < len:
    CHUNK(offset, module[offset .. offset + min(n, len - offset)])
    require the ack names this id, offset and length,
            and ack.next_offset == offset + bytes sent; offset = ack.next_offset
  END; check the ack's length and CRC against the module
```

The host does no arithmetic on a value from the board before checking it.
Each `require` above that fails is a protocol error: the upload stops and
the session is not reused. Without them a board (or a corrupted response)
that returned `next_offset` beyond the module, or a zero chunk size, would
make the splitter slice out of range or loop for ever.

Rules for what goes wrong:

| Event | Host |
| --- | --- |
| No reply within the request's deadline ([2.8](#28-host-timeouts)) | Send the same request again with a new request id, at most three times in all; then `LinkLost` |
| A response arrives for a request id this upload has already given up on | Dropped. The session keeps the ids it superseded during this upload; a response for any other unknown id is a protocol error |
| `ChunkOutOfOrder` | Send `PROGRAM_BEGIN` again without `restart`; continue from the `next_offset` it returns. Twice in one upload is a protocol error |
| `ChunkConflict` | The staging upload is gone. Start the upload again from `BEGIN(restart)`, once; a second conflict is a protocol error |
| `Busy` | Only a foreground run in flight causes it, and that run belongs to another session (this one would be waiting for it). Not retried. The upload fails with `BoardBusy`; the staging upload is as it was |
| `UploadDiscardedByRun` | A background run started and discarded the staging upload. Start again from `BEGIN(restart)`, once, at the chunk size that response states |
| `UploadsUnavailableDuringRun` | The upload fails with that typed error; the caller stops the run or waits |
| `NoUploadInProgress` after a chunk was acknowledged | The board lost the staging upload (`HELLO` from another host, a reset). Confirm with `RUN_STATUS` (boot nonce), then start again once |

BVM04e's rule that every upload error is fatal is replaced by this table.
`UploadReport` gains `chunks`, `retries`, `replaced: Fresh | Atomic |
Discarded | AlreadyLoaded`.

### 1.7 Composition

**Several loaded programs: the program cache** (BVM26 review B1 (b),
pending owner approval). BVM26 proposes it as "(b) A RAM program cache.
Several program slots keyed by program id: upload once, then `RUN` by id,
one exchange per operation", and says that because it overlaps this
document's atomic replace it is specified here. This is that
specification. The design above is that cache with `program_slots = 1`.
Raising the constant is W14:

- An upload replaces the program with the same id, or takes a free slot.
- `RUN` selects a slot by `program_id`; an unknown id is `ProgramNotLoaded`.
- `already_loaded` is the "upload once, run again" path: one exchange.
- `PROGRAM_BEGIN` never chooses a victim among other ids. The host frees
  room with a new message `PROGRAM_DROP { program_id }` (type `0x18`),
  answered with the arena bytes free. A full slot table is
  `ProgramSpaceUnavailable` like a full arena.
- `atomic_replace_bytes` is then a statement about one slot with the others
  empty; the board's answer at `PROGRAM_BEGIN` remains the truth.
- **"A commit releases everything the VM holds" (1.9) must be restated
  when W14 is designed.** With one slot it can only release the replaced
  program's run and what earlier runs kept. With several, it would end a
  run of a program in another slot that the upload does not touch.

**The key is the id; the CRC only detects disagreement.** A CRC-32 match is
not proof that two modules are the same. So `already_loaded`, and a `RUN` by
id of a program this host did not upload in this session, can in principle
run bytes that differ from the host's module with the same length and CRC
(an accidental chance of 2^-32 per comparison). A host that cannot accept
that sets `force`, which always uploads. `STORE_PROGRAM` always stores the
board's validated bytes, and a flow that ends in it uploads with `force`.

What BVM26 needs from the cache, and where each part is:

| BVM26 needs | Here |
| --- | --- |
| Upload once, then `RUN` by id, one exchange per operation | With one slot, today: `already_loaded` at `PROGRAM_BEGIN` makes a repeated upload one exchange, and a `RUN` of the loaded id needs no upload at all. With several slots (W14): the same for every id that is loaded |
| A changed value without the pin passing through undriven | Not the cache's to give. A module with a different constant is a different program; its commit releases everything (1.9). Only session-held resources, BVM26's (a), keep an output across it |
| To know a slot is gone after a silent reset | `NoSession` to the `RUN`, and the boot nonce in `RUN_STATUS` (2.3); `ProgramNotLoaded` for an id that is not loaded. BVM26 maps both to `board_reset` |
| What a slot is keyed by | **The key is the id** (next paragraph), as BVM26 now says too. The CRC, with the length, is compared at `PROGRAM_BEGIN` to answer `already_loaded` and at `STORE_PROGRAM`; a `RUN` carries no CRC. Two modules with one id are never loaded together |

Session-held resources (B1 (a), feature bit 22) are not designed here.

**Translate at upload** (BVM25, in progress; not available to read when this
was written). The contract BVM27 needs from it:

1. `arena_need(total_len)`, a `const fn` bounding the arena bytes a module of
   that length needs for its source and its translated image together. The
   board reserves that at `PROGRAM_BEGIN`, so translation cannot run out of
   room after the chunks were sent. `max_program_bytes` and
   `atomic_replace_bytes` are derived from it ([1.4](#14-atomic-replace-and-its-ram)).
2. Translation happens inside `PROGRAM_END`, after the CRC and validation,
   into the reserved bytes after the source. A translation failure is a
   validation failure: the staging upload is discarded, loaded programs are
   untouched.
3. The image is position independent within the arena (offsets, not
   addresses), because packing moves it.
4. A slot records the source length and the image length. The source is kept
   when the board has `stored_programs` (BVM22 P9: what is stored is the
   validated upload) and may be dropped otherwise.
5. Errors and run reports name source bytecode offsets.
6. `end_timeout_ms` is qualified with translation included, beside the
   validation, the release at commit and the packing it already covers.
7. The virtual board runs the same translator, so its arena fills as the
   board's does.
8. BVM25 and W5 edit the same dispatch loop; they are sequenced, not
   parallel ([6](#6-work-breakdown)).
9. **A minimum cost per counted instruction, or a new peak.** The
   stuck-clock test of [2.2](#22-what-ends-a-slice) and the instruction cap
   of 2.6 both rest on one fact about the engine: `n` counted instructions
   take at least `n / peak_instructions_per_second` seconds. W0's peak was
   measured on today's interpreter, where every counted instruction is
   fetched and dispatched. A translator can break the fact in two ways, and
   both must be answered explicitly:

   - **Elided instructions.** If the translated image drops a `Nop` (or
     any instruction it can prove has no effect) but the meter still
     charges for it, as BVM03's budget semantics require, a counted
     instruction costs nothing. A module of `Nop`s then counts without
     bound in no time, and no peak exists.
   - **Superinstructions.** If `k` source instructions become one dispatch
     charged as `k`, the counted rate rises by up to `k` on code made of
     such runs, far past a rate measured on unfused code.

   So BVM25 must do one of:

   - state, per port, `min_cycles_per_counted_instruction`, a bound that
     holds over every admissible module (one that is all `Nop`s and one
     that is fused end to end included), from which the peak is
     `cpu_hz / min_cycles`, rounded up; or
   - where a counted instruction can be free, have the stuck-clock test
     count **dispatches** instead of charged instructions (the budget and
     the report keep counting charged instructions), and state the peak
     dispatches per second; or
   - re-derive the peak by measurement on the translated engine, over a
     program set that it argues contains the fastest.

   BVM25 takes the first, by bounding what a dispatched word may charge
   ([BVM25, "What a dispatched word may
   charge"](BVM25-fast-form-for-the-live-interpreter.md#what-a-dispatched-word-may-charge)).

   Whichever it does, it adds a `Dispatch` variant, and every port's
   `peak_instructions_per_second.measured_on` must be changed to it by a
   commit that carries the new figure (below). W15 does this.

### 1.8 The simulator and the fakes

A fake that is more generous than a board hides exactly the defects above. So
there is no fake board with limits of its own.

- A **virtual board** is the real `BoardVmDevice` and `DeviceStreamEndpoint`,
  instantiated from one port's `PORT_LIMITS`, over a fake wire and a fake
  HAL. `board-vm-loopback`'s own dispatcher and its
  `DEFAULT_MAX_FRAME_PAYLOAD` are deleted; loopback becomes a virtual board.
- `sim://<board-id>` selects the profile of that board. `sim://` with no
  board id is refused: there is no generic profile.
- The **fake wire** models what the port's transport does with bytes the
  firmware has not read: it holds `rx_buffer_bytes` and then drops or blocks
  the writer, per `rx_overflow`. Its write side can stall, to exercise the
  write deadline. It can delay, drop, duplicate and corrupt bytes, and cut
  the link, from a seeded plan. This is the fault-injecting link of the
  unmerged branch `claude/board-vm-transport-faults`; W9a depends on it.
- The **fake clock is a counted clock**, injected and shared by the board's
  `now_ms`, the wire and the host's timeouts. Its time is

  ```text
  fake time = instructions executed / rate  +  the durations of the HAL calls so far
              (+ what the test assigns to housekeeping and to each write)
  ```

  A clock that advanced only on HAL calls would stand still through a
  compute loop, and the stuck-clock test of [2.2](#22-what-ends-a-slice)
  would rightly call it stopped after `STUCK_CLOCK_INSTRUCTIONS`
  instructions: 47,250 on the Uno R4's profile. So instructions take time on
  the fake as they do on a board. The clock capability gains one
  **required** method, `executed(counter: u32)`. It has no default body: a
  firmware clock writes an explicit empty one (`fn executed(&mut self, _: u32) {}`),
  as a port writes `NeverStops` for `StopSource`, so that leaving it out is
  a compile error and not a silently stopped fake. An empty body compiles
  to nothing.

  The engine calls it with the runtime's **wrapping instruction counter**
  ([2.2](#22-what-ends-a-slice)), plus what the current block has executed so
  far when the read is not at a check point, immediately before **every** read of the
  clock, whoever asked for it. The runtime reads the clock through one
  function, `read_clock()`, which is `executed(counter)` and then `now_ms`,
  and nothing else in the runtime or the device calls `now_ms`:

  | Clock read | Why it matters |
  | --- | --- |
  | slice entry; check point 3; after a HAL sleep | the stuck-clock test and the slice's wall limit |
  | **the `time.now_ms` capability, when the program calls it** | the value the program sees must include the instructions it has executed up to that call, or a program that times its own loop reads a clock that stood still |
  | **the read that ends a run**, for `elapsed_ms` and the time budget | the same, for the report |

  The counter is a `u32` that wraps, and it is not the count in the run
  report, which saturates. The counted clock keeps the last counter value it
  was given and advances by the wrapping difference, accumulated in 64
  bits, so it is right across the wrap and for runs of any length. Two
  consecutive calls are never 2^32 instructions apart: there is one at
  every slice entry.

  `rate` defaults to the profile's
  `peak_instructions_per_second`, the fastest any program runs there, and a
  test may set any other rate or a per-instruction duration. With the
  default, one millisecond is `peak / 1000` instructions, a twenty-first of
  the limit.
- **Slicing does not change what a program reads.** Because `executed` is
  called at every read with the exact counter, fake time at any read is a
  function of the instructions executed and the HAL calls made so far, not
  of where slices ended. With the durations a test assigns to a poll turn
  (housekeeping, writes) set to zero, every `time.now_ms` a program reads,
  its `elapsed_ms` and the end of every sleep are identical however the
  run is sliced, and L5 holds on the counted clock in full, time-reading
  programs included. With non-zero turn durations a sliced run sees more
  time pass than an unsliced one, as it does on a board, and L5 is claimed
  only for what does not depend on the clock's value.
- **There is no other fake clock.** A fake that advances only on HAL calls,
  or only when a test steps it, is not offered to the engine. A test that
  wants a stopped or stalling clock says so with the counted clock's
  `stop()`, `stall(ms)` and `resume()`, which is how the stuck-clock rows
  of [4.3](#43-fault-injection) are injected.
- **The TCP server uses the same counted clock**, at the rate of the board
  it models. Host wall time would be wrong in the other direction: a host
  runs the interpreter tens of times faster than the Uno R4's peak, so
  with the Uno R4's limit a compute loop would be accused within its first
  host millisecond. On the TCP server a sleep both advances the counted
  clock and sleeps the host thread, so a blinking program is paced as on a
  board; a compute loop runs at host speed while its `elapsed_ms` and its
  time budget are those of the modelled board. The host's own deadlines
  stay on the host's clock and are only ever met early.
  **Transport write deadlines on the TCP server are on host time**:
  `write_deadline_ms` there bounds a real socket write that a real peer is
  not reading, and the counted clock does not advance while the server is
  blocked in one. So is the pacing of `poll` when no run exists. Everything
  a program or a run report can see is counted time; everything about the
  socket is host time.
  The counted clock's `now_ms` is a `u32` of milliseconds like a board's,
  and because a compute loop advances it at host speed it wraps after hours
  of computing (a day or so at 40 times the modelled rate), not after 49
  days. Every comparison of clock readings in the engine is a wrapping
  subtraction or an inequality of two readings (owed sleeps, the time
  budget, the stuck-clock test), so the wrap changes no decision.
  `elapsed_ms` in a report is that wrapping difference: on a background run
  with no time limit that outlasts 2^32 ms of board time it has wrapped, on
  the TCP server and on a board alike, and the documentation of the field
  says so.
- Clients that link the shared Rust client test against this virtual board
  through `board-vm-language-core`. Own-codec clients (TypeScript, Go, C and
  C++, Java, C#) cannot link it, so BVM09 gains **fault scripts**: a
  language-neutral list of "expect these request bytes; then answer these
  bytes, or nothing, or these bytes twice, after this delay", recorded from
  the virtual board under each row of [4.3](#43-fault-injection). Each
  client runs them against a scripted peer written in its own language.
  Transcripts of successful sessions alone are not enough.
- One test per port asserts that the virtual board and the firmware are
  built from the same `PORT_LIMITS` item, and that a module of
  `max_program_bytes` uploads, runs and is replaced on that profile.

Documentation that names `sim://` without a board, updated in W9b: the
`board-vm-cli` README and help text, the `board-vm-session` README and
BVM04h's examples, the Elixir, Ruby, Python, Lua and AWK package READMEs,
BVM15's walkthrough, and the browser demo's default URL. W9b greps for
`sim://` and lists what it changed.

### 1.9 What a commit releases

`PROGRAM_BEGIN` used to release everything, at the start of an upload. That
release moves to the **commit**:

| Moment | Release |
| --- | --- |
| `PROGRAM_BEGIN`, `PROGRAM_CHUNK`, a `PROGRAM_END` that fails | Nothing. A failed or abandoned upload disturbs no program, no run, no handle and no output |
| `already_loaded` | Nothing: nothing is replaced |
| A `PROGRAM_END` that commits | Everything, through `Runtime::release_all`, before the slot is assigned: a run in progress is discarded, and whatever an earlier run kept (handles, PWM and DAC outputs, the LED matrix, the operand stack) is released. If the release fails the commit is refused |

So a successful replace still releases, as BVM22 requires, and a new program
starts with nothing open, nothing driven and an empty stack. It inherits
nothing.

This is deliberately not the "host-held outputs" of BVM26 review B1 (a). An
output that stays driven across a change of program, with no program that
owns it, is safe only with the precondition BVM26 attaches to it (release on
link loss for actuators that can do harm, bit 23). BVM27 does not grant it by
accident. Keeping resources across a commit is exactly B1 (a), it is the
owner's decision there, and when it is made it changes one row of the table
above.

What still works without it: a program that is `already_loaded` is run
again with keep as often as the host likes, with no upload and no release
in between.

**Flagged modules.** A module flagged
`FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES` needs an entry depth of 1. After a
commit the stack is empty, so, as BVM22 step 1 found, it can never start on
a live device. Rather than load a program that can only be refused at every
`RUN`, the board refuses it at `PROGRAM_END` (`InvalidProgram`), and the
host's `admit` refuses it before upload under both policies. The flag stays
meaningful to a `Runtime` used directly.

## 2. Stop

### 2.1 One run engine

```text
firmware loop, every port:

  loop:
    endpoint.poll(&mut device)        # the only entry point
    port housekeeping (LED matrix refresh, watchdog service)

endpoint.poll:
  1. read the bytes that are ready, stopping at the first frame delimiter and
     after at most wire_bytes bytes; if a frame is complete, dispatch it and
     write its response
  2. if a run exists, run one slice;
     if the run ended and a RUN request is waiting for it, write its report
```

**Step 2 happens in every poll, whatever step 1 returned**: no byte, a
frame, a malformed frame, a read error (the Uno R4's CDC returns
`NotConnected` from `try_read_byte` when the cable is pulled,
`board-vm-uno-r4-usb-cdc`), or a failed write. `poll` returns what happened
for the firmware to count or show; it never returns before the slice.

`RUN` creates the run and returns to the loop. `serve_one`, `serve_available`,
`poll_background`, `read_byte` and the blocking default of `try_read_byte`
are deleted: a firmware loop cannot serve without also driving runs, and
cannot block in a read. The transport contract is in
[2.3](#23-the-last-run-record-and-run_status) and BVM14.

| | Foreground | Background (`background_run` flag) |
| --- | --- | --- |
| `RUN` is answered | when the run ends | after the first slice, with `running` or the final status |
| Requests served meanwhile | the control requests below; anything else gets `Busy` | all |
| Budgets | required and capped ([2.6](#26-budgets)) | optional |
| Ends with budget | over; released; `budget_exceeded` | over; released; recorded; nothing is sent (no request is waiting) |
| Survives the host going away | no: a new `HELLO` ends it, and its time budget ends it | yes |
| A new `RUN` while it exists | `Busy` | the old run is discarded and released first (BVM22) |

**Control requests** are `STOP`, `RESET_VM`, `PING`, `HELLO`, `RUN_STATUS`
and `BOOTLOADER_REBOOT`. They are served while a foreground run is in
flight. `Busy` is a new error code, `0x0006`: the request was well formed and
the board will not serve it until the foreground run in flight has ended.

### 2.2 What ends a slice

A slice is given two limits by the device:

```text
instructions = min(slice_instructions, instructions left in the run's budget)
wall_ms      = min(poll_interval_ms,   time left in the run's budget)
```

At slice entry, in this order:

1. **A sleep is owed** (below): continue it. If it is still not complete the
   slice ends here, whatever the two limits are. If it completes, go on to
   check point 3's test, as if the call had just returned.
2. `instructions == 0`: the slice ends (BVM03: a zero budget executes
   nothing).

Then it ends, pausing the run, at the first of:

| Check point (BVM03) | Slice ends when | Work added to today's loop |
| --- | --- | --- |
| 1. Slice entry | as above | one clock read per slice |
| 2. After a taken backward jump | instructions executed in the slice >= `instructions` | **none**: this is the meter's existing comparison, with the quantum as its budget |
| 3. After a waiting call returns | as 2, or `now_ms - slice_start >= wall_ms` | one clock read, one subtraction, one comparison per waiting call |

The five calls that return at once (`gpio.open/write/read/close`,
`time.now_ms`) are still not check points, so a pin loop pays nothing per
lap.

**Sleeps yield.** `time.sleep_ms(d)` with `d <= poll_interval_ms` is one HAL
sleep, as today. A longer sleep is an **owed sleep**, kept in the run cursor:

```text
owed sleep: start_ms (the clock when the call began), duration d,
            the call's offset

each quantum:   elapsed = read_clock().wrapping_sub(start_ms)   # read_clock: below
                if elapsed >= d: the sleep is complete         # tested first
                hal_sleep(min(poll_interval_ms, d - elapsed))  # below
```

`elapsed >= d` is tested before `d - elapsed` is computed, so the
subtraction cannot underflow when the clock jumped past the end of the
sleep; the implementation also writes it as a saturating subtraction.

**A clock that is not advancing ends the run.** The accounting belongs to
the run, not to one sleep call, so that many short sleeps are caught as
surely as one long one. The run cursor keeps two words here and a third
below. All three are set when the run starts, to
`(read_clock(), 0, exact())`: the clock reading, no sleep requested, and
the instruction counter as it stands at that moment:

```text
stuck_at_ms   the clock reading at which the sum below was last reset
stuck_ms      milliseconds of sleep requested from the HAL since then (saturating)

hal_sleep(q):                  # every HAL sleep: a short sleep, or one quantum
    hal.sleep_ms(q)
    before = stuck_at_ms
    t = read_clock()           # below: the only path to the clock. It is the read
                               # check point 3 makes anyway, and it resets the
                               # accounting if the clock moved
    if t == before:       stuck_ms = stuck_ms.saturating_add(q)
                          if stuck_ms > 2 * poll_interval_ms:
                              the run faults: ClockStuck
```

- The sum is of **requested** milliseconds, across sleep calls, since the
  clock last moved. `sleep_ms(0)` adds nothing, so a loop of zero sleeps
  never trips it (on a stopped clock it is ended by the instruction test
  below, as a loop with no sleep is). A sleep shorter than the clock's tick adds its
  few milliseconds and the sum is reset at the next tick; because
  `clock_tick_ms <= poll_interval_ms`, a working clock moves long before
  `2 · poll_interval_ms` of honoured sleep has been requested.
- On a clock that never moves, the run faults at the HAL sleep that takes
  the sum past `2 · poll_interval_ms`, whatever mix of sleeps got it there:
  the third quantum of one long sleep, or the 21st `sleep_ms(1)` of a loop
  with a 10 ms poll interval, or the third `sleep_ms(10)`. It is reported as
  `BoardFault`, "board clock is not advancing", and everything is released
  as for any fault (BVM22).
- **No sleep longer than `poll_interval_ms` completes on a stopped clock.**
  An owed sleep completes only when the clock says `d` has passed; until
  then its quanta go on, and the third of them without a tick is the fault.
  Stated without slices, so that a runtime that makes one HAL call per
  sleep (the embedded runner, and the reference of L5) faults at the same
  call: a run faults at the first sleep call in which the sum passes
  `2 · poll_interval_ms`, or whose own `d` is greater than
  `poll_interval_ms` and has been requested in full without the clock
  moving.
- The clock moving at all resets the sum. A HAL whose sleep returns early,
  or a slow clock, therefore cannot end an owed sleep before `d` has passed
  on the clock; it only makes more quanta. A HAL whose sleep returns at once
  **and** whose clock does not move while more than `2 · poll_interval_ms`
  is requested is the same fault: the board cannot tell it from a stopped
  clock, and either way it cannot keep time.
- Letting a sleep "complete" on a stopped clock instead would leave a
  foreground run's time cap open: with no clock, the only limits left count
  instructions, and a program that mostly sleeps reaches them very slowly.
  A board whose clock has stopped is broken, and says so.
- **A clock that jumps backwards** never holds a sleep for ever: a jump to
  before the sleep's start makes `elapsed` a number near 2^32, which ends the
  sleep at the next read; a smaller jump lengthens the sleep by what was
  lost. Either counts as the clock moving.
- A sleep of at most `poll_interval_ms` is one HAL sleep and lasts what the
  HAL makes it last; the engine adds the accounting above and nothing else.
- The call is counted once, when it starts. Check point 3 is evaluated once,
  when the sleep completes.
- By the board's clock a sleep lasts at least `d` (unless cut, below) and at
  most `d` plus one clock tick plus one poll turn; a poll turn includes at
  most one frame dispatch.
- The cursor gains 24 bytes: 12 for the owed sleep, 12 for the stuck-clock
  accounting (`stuck_count_at` below included); the runtime gains 4 for the
  wrapping counter. The accounting costs
  one comparison per HAL sleep and no extra clock read.

**A stopped clock is also found without a sleep.** The sum above never
grows in a program that does not sleep, and W0 showed what that leaves: the
instruction cap is sized from the peak rate, so a pin loop on a stopped
clock ran for 85 to 126 s before the cap ended it. Instructions take time,
so their count is a clock of its own. No program executes more than
`peak_instructions_per_second`, so `n` instructions executed mean at least
`n / peak_instructions_per_second` seconds have passed. The cursor keeps a
third word beside the two above:

```text
counter              a u32 in the runtime that WRAPS, charged wherever the meter
                     charges the run's count, never reset. It is not the count of
                     the run report: BVM03's cumulative count saturates at
                     u32::MAX and stays there, which is right for a report and
                     useless for a difference
stuck_count_at       `counter` when stuck_at_ms was last set
since()              = exact().wrapping_sub(stuck_count_at): instructions executed
                       since the clock reading last changed

exact()              = counter.wrapping_add(instructions of the current block
                       executed so far): the meter charges `counter` a block at
                       a time at check points, so between check points it lags
                       by the part of the block already run. At a check point
                       the second term is 0

read_clock():        # the only way the runtime reads the clock (1.8)
    hal.executed(exact())                                 # empty on firmware
    t = hal.now_ms()
    if t != stuck_at_ms:  stuck_at_ms = t;  stuck_ms = 0;  stuck_count_at = exact()
    return t

at run start:        stuck_at_ms = read_clock();  stuck_ms = 0;  stuck_count_at = exact()

at slice entry, after read_clock():
    if an owed sleep is still incomplete after its quantum: the slice ends here;
                                            the instruction test is NOT made
    otherwise:
    if since() > STUCK_CLOCK_INSTRUCTIONS:  the run faults: ClockStuck
    instructions = min(instructions, STUCK_CLOCK_INSTRUCTIONS + 1 - since())
```

**`since()` is taken from `exact()` on both sides.** `stuck_count_at` is
written from `exact()`, which runs ahead of `counter` by the part of the
current block already executed. A sleep is a call in the middle of a block,
so when a slice ends inside an owed sleep that block is still pending:
`counter` alone is then *behind* a `stuck_count_at` written during the
sleep, and `counter.wrapping_sub(stuck_count_at)` would be a number near
2^32 and a false `ClockStuck` at the next slice entry. With `exact()` as the
minuend the pending part is on both sides and the difference is the true
count, never negative. And while an owed sleep is incomplete the
instruction test is not made at all: no instruction can run until the sleep
ends, and a stopped clock in that state is the sleep sum's business
(`stuck_ms`), which is tested inside `hal_sleep`.

**The third word is set at run start, not left at 0.** `counter` belongs to
the runtime and is never reset, so by the second run it is wherever the
earlier runs left it. A `stuck_count_at` of 0 would make `since()` the whole
history of the board, and the first slice entry of every run after the
first could fault with `ClockStuck` on a clock that is working. Setting it
from `exact()` at run start makes `since()` 0 there.

**A clock read that is not at a check point passes the exact count.** The
program's own `time.now_ms` is such a read: it can come in the middle of a
block. `read_clock()` therefore passes `exact()`, the counter plus what the
current block has executed so far, both to `executed` and into
`stuck_count_at`. The counted clock's time at that read then includes every
instruction executed up to it, and the value does not depend on where
blocks or slices end. On firmware `executed` is empty and the sum is
computed only where `stuck_count_at` is written, when the clock moved.

**Why a separate counter.** With the saturating count, `since()` would be 0
for ever once the count reached `u32::MAX`: about 32 minutes of a background
run at the Uno R4's peak, 11 at the ESP32's. From then on the instruction
test would be silent on a board, and on the virtual board and the TCP
server fake time would stop advancing for compute, so the run would be
accused or stall. `since()` never exceeds the limit plus one slice, so a
wrapping difference of two `u32`s is exact for ever. The cost is one more
add where the meter charges a block, and 4 bytes.

**What arrives when.** `read_clock()` and the wrapping counter arrive with
W5. There `read_clock()` wraps `now_ms` and the counter only. The
`hal.executed(exact())` call inside it, and the method itself, arrive with
W9a, together with the counted clock that needs them.

The count is taken **at the read that saw the clock move**, not added up a
slice at a time. If check point 3 sees a new reading in the middle of a
slice, the instructions of that slice that ran before it are not counted
against the new reading: `since()` is exactly the instructions executed
after the stored reading was taken, which is what the proof below needs.
(A slice whose quantum was clamped before such a mid-slice reset simply
ends a little early; that changes no result.)

- **The arithmetic is exact.** The test is "the lower bound on elapsed time
  exceeds `2 · poll_interval_ms + clock_tick_ms`", that is
  `n · 1000 > (2 · poll + tick) · peak` in integers. With
  `X = (2 · poll + tick) · peak` computed in 64 bits, `n · 1000 > X` holds
  for an integer `n` exactly when `n > floor(X / 1000)`, and that floor is
  the constant `STUCK_CLOCK_INSTRUCTIONS`. No division, multiplication or
  rounding happens at run time: one subtraction, one comparison and one
  `min` per slice entry.
- **It cannot fire on a working clock.** Let `v` be the reading stored in
  `stuck_at_ms`, taken at real time `t0`. `stuck_count_at` is the count at
  that same read, so every instruction in `since()` ran after `t0`, and
  none that ran before it is included. If the test fires at `t1`, the clock
  still reads `v` and `t1 - t0 >= n / r`, `r` being the rate the program
  really ran at. With `n > (2 · poll + tick) · peak / 1000`:

  ```text
  t1 - t0  >  (2 · poll_interval_ms + clock_tick_ms) · (peak / r)   milliseconds
  ```

  A working clock changes its reading within `clock_tick_ms` of any
  instant. So a false fault needs `t1 - t0 <= clock_tick_ms`, which needs
  `r > peak · (2 · poll + tick) / tick`, 21 times the stored peak on the V1
  ports. The measured peak is 38.7, 27.5 and 21.5 cycles per instruction, so
  the program would have to run at under 1.9, 1.4 and 1.1 cycles per
  instruction, which no loop that fetches, decodes, meters and dispatches
  can do. At exactly the peak rate the test needs 21 ms without a tick from
  a clock that ticks every millisecond. Every slower program, down to the
  slowest measured (the pin loop), only takes longer to reach the count, so
  the margin grows: the slowest case is the conservative one for a false
  fault and the worst one for detection time, below.
- **How long a stopped clock goes unnoticed**, for a program that never
  sleeps: `STUCK_CLOCK_INSTRUCTIONS + 1` instructions, rounded up to a check
  point, at whatever rate it runs.

  | Stopped clock found after | ESP32 | Pico | Uno R4 |
  | --- | ---: | ---: | ---: |
  | `STUCK_CLOCK_INSTRUCTIONS` | 131,250 | 95,550 | 47,250 |
  | At the peak rate | 21 ms | 21 ms | 21 ms |
  | Arithmetic loop | 48 ms | 62 ms | 73 ms |
  | Pin loop (the lowest measured rate) | 90 ms | 107 ms | 132 ms |
  | Every instruction at 1,000 cycles | 547 ms | 764 ms | 984 ms |
  | The instruction cap alone, pin loop (before) | 85 s | 102 s | 126 s |

  Arithmetic on W0's rates, not a measurement; W13 stops a board's clock
  source where the port allows it and measures.
- **Where the run ends.** The `min` makes the slice end at the first check
  point at which the count since the stored reading is at least
  `STUCK_CLOCK_INSTRUCTIONS + 1`, whatever `slice_instructions` is; the
  fault is raised at the next slice entry if the clock still has not moved.
  So on a clock that never advances from the run's start, the faulting
  instruction does not depend on slicing. On a clock that stops part-way it
  depends on when the last tick was seen, which slicing does affect; the
  fault then comes within `STUCK_CLOCK_INSTRUCTIONS + slice_instructions +
  2 · L` instructions of the stop, and what ran before it is a prefix of
  the unsliced run. A run whose instruction budget is reached at that same
  check point ends with `budget_exceeded`, as it would have anyway.
- On a working clock the `min` never shortens a slice: the count is reset at
  least once per tick, and one tick is at most 6,250 instructions on the
  fastest port against a limit of 131,250.
- **The stored peak belongs to one dispatch loop.** It must be at least the
  true peak, and it is W0's largest measured rate rounded up, on today's
  interpreter. `PORT_LIMITS` records that:

  ```rust
  pub struct PeakRate { pub per_second: u32, pub cpu_hz: u32, pub measured_on: DispatchForm }
  pub struct DispatchForm { pub dispatch: Dispatch, pub meter_in_memory: bool, pub hot_path_in_ram: bool }
  pub enum Dispatch { Interpreter1 /* BVM03's loop with W5's slice limits */ }
  // board-vm-runtime:  pub const DISPATCH_FORM: DispatchForm, built from its cargo features
  ```

  `board-vm-runtime` exports the form it is built with, and a port whose
  `measured_on` differs does not compile. What the tag does and does not
  cover:

  - **The runtime's two build features are part of the form.**
    `meter-in-memory` and `hot-path-in-ram` (BVM03) compile the same loop
    differently and measured differently on each CPU, in opposite
    directions on two of them. W0's three images each used a different
    combination, so each port's peak is tagged with its own, and switching
    a feature on a port is a re-measure like any other change.
  - **The clock speed is tagged, not divided out.** The stored figure is the
    measured rate, with the `cpu_hz` it was measured at, and the port's
    clock constant must equal it. Storing cycles per instruction and
    deriving the rate was the alternative; it was not chosen because
    instruction time on these boards does not scale cleanly with the core
    clock (flash wait states and cache behaviour change with it), so a
    derived rate at another speed would be a guess presented as a
    measurement. A port clocked differently re-measures.
  - **A change of form adds a variant.** A change to how instructions are
    dispatched or metered (a translator, threaded code, fused or elided
    instructions, a different meter granularity) adds a `Dispatch` variant
    and changes `DISPATCH_FORM`; every port then fails to build until its
    peak has been measured again on that form and committed with the new
    variant. BVM25 is the first such change ([1.7](#17-composition), item
    9).
  - **Editing the loop without changing the variant is caught by a test.**
    The compiler cannot see that. `board-vm-runtime` has a test that hashes
    the source of the dispatch and meter functions (the test takes the text
    through `include_str!`, between two marker comments) and compares it
    with a constant kept beside `DISPATCH_FORM`. An edit inside the markers
    fails the test. The author then either adds a variant and re-measures,
    or, for an edit that cannot change timing (a comment), updates the
    constant in a commit that says why. The hash pins the source, not the
    machine code: a compiler upgrade is covered by W13's re-measurement,
    not by this test.

  The peak is also
  re-measured in W13. A stored peak that is too low by less
  than the factor of 21 only narrows the margin; one that is too high only
  delays detection and raises the cap.
- The instruction cap of 2.6 stays as the backstop: it ends a foreground
  run even if this test were wrong, and it is what bounds a run on a clock
  that still moves but runs slow.

**What cuts an owed sleep short.** Only three things: `STOP` (or another
request that ends the run), the run's **time** budget, and a fault (of the
HAL sleep, or `ClockStuck`). The run's **instruction** budget does not: a run whose count
reached its budget at the sleep's call finishes the sleep first and then
ends at check point 3, exactly where a single slice would end it.

**The run's stop point does not depend on slicing.** A run with instruction
budget `B` ends at the first check point at which its total executed count is
at least `B`, whatever the slice limits were and whenever the clock test
fired. (A run that faults with `ClockStuck` first is the exception stated
above: independent of slicing only when the clock never moved.) Every slice ends at a check point or inside an owed sleep; an owed
sleep completes before any instruction test; and the last slice is given
exactly what is left. So the run ends at the same instruction, with the same
count, status and stack, as one slice of budget `B` (BVM03's bound
`B - 1 + L`, its determinism and its exact count).

Its HAL trace is equal **modulo sleep splitting**: one `sleep_ms(d)` of the
single slice appears as several consecutive `sleep_ms` calls whose durations
sum to at least `d` and, on a clock that advances, to less than
`d + poll_interval_ms`. Nothing else in the trace differs. Tests compare
traces after merging the quanta of one owed sleep (the fake HAL is told
which calls belong to one).

BVM03's sentence "Each slice starts with an independent budget; it is never
derived from the cumulative cursor total" stays true of the runtime, which is
handed a limit. It is amended to say that the device derives that limit from
what is left of the run's budget, which it tracks itself.

`DEFAULT_BACKGROUND_INSTRUCTION_SLICE = 1` and `limit_background_budget` are
deleted. They bounded latency by making every lap a slice; the clock test and
the yielding sleep bound it directly.

#### As built: W5, the runtime half

`board-vm-runtime` has the slice rules above (module `timed`). The device
does not run timed slices yet, and no port passes limits.

**Open. None of these is shown, and none may be read as passed.**

| What | Waits for |
| --- | --- |
| L5 on the counted clock: every `time.now_ms` value and `elapsed_ms` equal | W9a |
| L23 (a), each port's derived constant | W1 |
| L23 (b) and L24 on the counted clock, the virtual board and the TCP server | W9a |
| `hal.executed` inside `read_clock()` | W9a |
| `SliceLimits` filled from `PORT_LIMITS`; until then no image detects a stopped clock | W1, W6b |
| The DNS retry backoff as an owed sleep: those calls still sleep in one slice | not scheduled |

**Negative controls.** `code/scripts/check_board_vm_timed_mutants.py` breaks
the runtime half of these rules one way at a time and requires a test to
fail ([4.4](#44-negative-controls)). It covers what W5 built; the controls
that need the counted clock are open with their tests.

**Where it differs from the text above and from
[BVM03](BVM03-board-vm-rust-runtime.md).**

- Timed slices are new entry points, `run_module_timed_slice` and
  `run_code_timed_slice`, taking `SliceLimits { instructions, wall_ms,
  poll_interval_ms, stuck_clock_instructions }`. `run_module_slice` and
  `run_admitted_module_slice` still take an instruction budget, make one HAL
  sleep a sleep and read no extra clock, so the device behaves as before.
  W6b moves the device over, adds the admitted form and deletes the old one.
- **`run_module_timed_slice` validates the module again at every slice.** It
  must not ship to a board in this shape: a device runs slices through
  W6b's admitted form.
- A slice that ends on a limit or in a sleep reports `BudgetExceeded` and
  releases nothing. The caller decides when the run's budget is used up:
  `instructions_executed` has reached it and `RunCursor::sleep_owed()` is
  false. It then releases.
- The program's own `time.now_ms` is noted as a reading after the call, not
  made through `read_clock()`. W9a, whose `executed` must be called before
  that read with the exact count, has to change this.
- An untimed resume of a run left inside a sleep sleeps the remainder in one
  HAL call, and forgets the stuck-clock counts.
- The counter is charged once, when a slice ends, so the loop does no new
  work at a jump.
- RAM, on `thumbv6m`: `RunCursor` is 76 bytes, 32 more than before, and the
  runtime holds 56 bytes more (the running slice and the counter), 88 bytes
  in all. The text estimates 24 and 4.

**Recorded for W6b and W9a.**

- One runtime function owns "the run is over if and only if no sleep is owed
  and the executed count is at least the run's budget `B`", and returns
  Paused, BudgetReached or Halted. No caller repeats the test. A run with an
  unlimited budget must not go through it: the executed count saturates at
  `u32::MAX` and would end such a run.
- `clock_tick_ms <= poll_interval_ms` is a compile-time assertion of W1. The
  runtime cannot check it: it is handed no tick.
- W9a's counted clock lands before W6b turns timed slices on, so that L5 and
  L23 (b) are shown before a device depends on them.

### 2.3 The last-run record and `RUN_STATUS`

Without a record, a host whose `RUN` got no report cannot tell four cases
apart: the request never arrived, the report was lost, the run was stopped,
or the board reset. Sending `STOP` to find out destroys the evidence and
releases state a halted run kept. So the board keeps one record.

```text
last-run record (88 bytes of RAM, cleared at boot):
  request_id: u16        # of the RUN that started the run
  session: u32           # the board's session number when it started
  program_id: u16
  mode: u8               # 0 = foreground, 1 = background
  state: u8              # in_flight, ended
  end_reason: u8         # below; valid when ended
  the RunReport the run ended with (status, count, elapsed, depth, handles,
    the returned value), or the fields of its ErrorPayload
```

| `end_reason` | Meaning | What is released when the run ends |
| ---: | --- | --- |
| 0 | halted or returned a value | Without keep: everything. With keep: nothing; it stays recorded and the next fault, `STOP`, `RESET_VM` or halt without keep releases it |
| 1 | faulted (`ClockStuck` included) | Everything; keep does not apply |
| 2 | instruction budget (reported when both budgets are reached at one check point) | Everything; keep does not apply |
| 3 | time budget | Everything; keep does not apply |
| 4 | stopped by `STOP`, `RESET_VM` or `BOOTLOADER_REBOOT` | Everything |
| 5 | ended by `HELLO` (a foreground run whose host went away) | Everything |
| 6 | discarded by a new `RUN`, a replacing commit, `discard_first` or `STORE_PROGRAM` | Everything, before what discards it proceeds |

The third column is BVM22's release table ("When it runs"), applied by the
runtime through the `RunEnd { background, keep }` it is given, with the
rows 2.4 restates: a budget ends a run in both modes here, so reasons 2 and
3 release in both. It is stated here because W0 measured the opposite on
the base it ran (`c2c857daab`, without BVM22 step 1's change): a foreground
run that ended at its budget **kept** its handles, and the 17th run of a
pin loop without `RESET_VM` failed at its `gpio.open` with the handle table
full. That was a defect and BVM22 step 1 fixed it for a foreground run: on
this base `a_budget_exceeded_foreground_run_cannot_be_resumed`
(`board-vm-port-tests`, `stop_running_program.rs`) runs the pin loop three
times without `RESET_VM` and asserts `open_handles` is 0 after each and one
pin release per run. That is a host test with a fake HAL. Two things are
still to do: a **background** run that reaches its budget releases only
when BVM27's W5 lands (step 1's `RunEnd { background: true, .. }` treats a
budget stop as a pause, which was right when a background run had no
budget of its own), and the hardware has not been measured again. So after
a run with `end_reason` 2 or 3, `handles` in the report and in `RUN_STATUS`
is 0, nothing is driven, and the same program can be run again any number
of times (L14, BVM22 P10, and the qualification row of 4.5, which W13
measures).

**Sessions are numbered by the board.** At boot there is no session. The
first `HELLO` of a boot starts session `board_nonce.wrapping_mul(0x9E37_79B1)`
(1 if that is 0); every later `HELLO` starts the next number, skipping 0 when
it wraps. So 0 is never a session: it is what `RUN_STATUS` shows before the
first `HELLO` since boot, and a wrap never produces a false `NoSession`. The
new number is returned in `HELLO_ACK` (a `session: u32` field), so the host
knows which session is its own. It requires nothing of the host: the
host nonces in the tree are constants (`DEFAULT_HOST_NONCE` in
`board-vm-cli`, `HOST_NONCE` in `board-vm-browser`) and request ids restart
with every host process, so a record keyed on them would answer the second
run of the same command line with the first one's report and not run the
program.

The numbering starts from the boot nonce, not from 1, so that a number
issued before a reset is not issued again after it: otherwise a `RUN` frame
held in a USB-to-serial bridge across a reset would be current again as
soon as someone greeted the new boot. With a random nonce, the case that
matters, one particular old number (the one a delayed frame carries) being
issued again by a later boot that sees `h` `HELLO`s, has probability about
`h / 2^32`. (Two boots of `h` `HELLO`s each sharing any number at all is
about `2h / 2^32`; nothing here depends on that.) With a boot-counter nonce the odd multiplier puts consecutive
boots far apart; W6c checks exhaustively that no two of the first 65,536
boots share a number within their first 1,024 sessions. Beyond those
bounds, and after 2^32 `HELLO`s in one boot, a number can repeat; that is
the limit of the claim.

**`RUN` names its session.** `RunRequest` gains `session: u32`, the number
the host got in its `HELLO_ACK`. A `RUN` whose `session` is not the board's
current one is refused with `StaleSession` (`0x0008`): nothing starts,
nothing is released, and the record is not read or written. So a host whose
session has been superseded by another `HELLO`, and a `RUN` frame that
arrives late from an earlier session, run nothing; and the record always
belongs to the session that started the run it describes. The cost is 4
bytes in the request (11 become 15) and one comparison per `RUN`.

A `RUN` is checked in this order, and the first that applies answers it:

1. it does not decode: `InvalidFrame`;
2. no `HELLO` since boot: `NoSession`;
3. `session` is not the current session: `StaleSession`;
4. its request id is the record's (the repeat rule below);
5. everything else: `Busy`, the budgets, the program id, the entry-depth
   rule, a pending release.

Until a `HELLO` since boot, the
board refuses `RUN`, `PROGRAM_BEGIN`, `PROGRAM_CHUNK`, `PROGRAM_END` and
`STORE_PROGRAM` with `NoSession` (`0x0007`). A host that gets `NoSession` in
the middle of a session knows the board reset. This is the reset detection
BVM26's review asked for (owner question 4 there), and BVM26 can rely on it.

**The record is written only by a run that started.** A `RUN` that is
refused (`Busy`, `BudgetNotAllowed`, `ProgramNotLoaded`, `NoSession`,
`StaleSession`, the
entry-depth rule, a pending release) leaves the record as it was.

**`RUN` is safe to repeat.** After the session checks and before any other,
`Busy` included, a `RUN` whose request id equals the record's, when the
record's session is the current one, is compared with the request that
started the run:

- the same payload: it is the same request, received again, and is answered
  from the table below;
- a different payload: `InvalidFrame`, "request id reused". Nothing runs and
  the record is unchanged.

| Record state | Answer |
| --- | --- |
| `in_flight`, foreground | nothing new starts; the one report is sent when the run ends. (The record's session is the current one by construction: a `HELLO` ends a foreground run) |
| `in_flight`, background | the `running` report again |
| `ended` | the recorded report (or error) again; **the program does not run again** |

The record keeps the 11 bytes of the `RunRequest` that precede `session`
for that comparison; `session` itself is the record's own field. Within
a session the host never gives the request id of its last `RUN` to another
request, including when its 16-bit counter wraps: the allocator skips it. A
new `HELLO` starts a new session, so a new process's `RUN` is never taken
for an old one, whatever ids it uses, and an old process's `RUN` is refused.
What this does not cover is two hosts in **one** session, that is, a second
host that sent no `HELLO` of its own: the Trust model says why.

**The boot nonce is per boot.** `board_nonce` in `HELLO_ACK` and
`RUN_STATUS` must differ from one boot to the next. Today it is a constant
on every port (`ESP32_DEFAULT_BOARD_NONCE`, `PICO_DEFAULT_BOARD_NONCE`, the
Uno R4 servers' `BOARD_NONCE`), so a reset is invisible. Each port names its
source in `PORT_LIMITS.boot_nonce`:

| Port | Source | Guarantee |
| --- | --- | --- |
| ESP32 | the hardware random number generator, read once at boot | differs with probability 1 - 2^-32 |
| Pico (RP2040) | 32 bits gathered from the ring oscillator's random bit at boot | the same, to be shown in W1: the bit is biased, so more than 32 samples are folded |
| Uno R4 (RA4M1) | **to be confirmed in W1.** The chip's crypto engine has a true random number generator; whether the port can reach it from this firmware is not yet checked. If it cannot: a boot counter in data flash, incremented at boot | random source: as above. Counter: always differs, at the cost of one data-flash write per boot |
| Virtual board, TCP server | a counter the harness increments at each simulated boot | always differs |

The nonce tells one boot from the next and nothing more. It is not a
security value and must never be used as one (Trust model). If a port's
source is the data-flash counter and the write of the new value fails at
boot, the port does not enter a live session: it must not go on with the
old value, which the host would take for "no reset". It signals the failure
the way its other boot faults are signalled and serves nothing.

A port with no qualified source does not build (`BootNonceSource` has no
"constant" variant). `NoSession` detects a reset even
if two boots drew the same nonce; the nonce detects it without sending a
request that could be refused.

**`RUN_STATUS`** (type `0x17`, host to board, empty payload; `0x16` is
`BOOTLOADER_REBOOT` in `board-vm-protocol`) is answered with:

```text
board_nonce: u32          # as in HELLO_ACK; a new value means the board reset
state: u8                 # 0 = no run since boot, 1 = in flight, 2 = ended
request_id: u16           # of that run's RUN
session: u32              # the board's current session; 0 = no HELLO since boot
run_session: u32          # the session the recorded run started in
mode: u8                  # 0 = foreground, 1 = background
end_reason: u8
dropped_responses: u16    # responses the board could not write (below); saturating
report: RunReport         # the running counts if in flight, else the final report
error_code: u16           # 0 unless the run ended with an ERROR
detail: u32
```

It changes nothing and is served in every state. It is how a host learns
that a background run ended on its own.

**The transport contract, both directions** (BVM14 checks each on hardware):

| | Rule |
| --- | --- |
| Read | `try_read_byte` does not wait. An error is "no byte" for this poll |
| Write | `write_all` and `flush` return within `write_deadline_ms`, written or not. Past the deadline the rest of the response is dropped, `dropped_responses` is incremented, and the loop goes on. If part of the frame was written, the endpoint writes one `0x00` delimiter before its next response, so the host discards the fragment as one malformed frame instead of joining it to the next. The deadline is at least twice the time the link needs for the largest frame (1.1) |
| Disconnect | Reads and writes fail at once; runs continue |
| Flood | Bytes without end are read a bounded number per poll; runs continue; memory is fixed. On a `Drops` port a `STOP` may be lost among them (Trust model) |
| Unread bytes | The transport holds `rx_buffer_bytes` and then does what `rx_overflow` says |

The Uno R4's CDC write loop spins while `write_available() == 0` and the
host is connected (`write_packet`, `board-vm-uno-r4-usb-cdc`), so a host
that stops reading stalls the board and its program. That loop gets the
deadline. A dropped response is never retried by the board. The host
repeats instead, and the requests it may need to repeat are safe to repeat:
the upload requests, a `RUN` with the same request id in the same session,
`STOP`, `RUN_STATUS` and `PING`; `RUN_STATUS` recovers a run's report. That
is not a promise about every request: a `RUN` with a new id runs again,
`RESET_VM` and `HELLO` change state each time, `STORE_PROGRAM` writes flash
each time, and `BOOTLOADER_REBOOT` reboots.

### 2.4 What `STOP` does

`STOP` is read in step 1 of `poll`, between two slices.

| State when `STOP` is dispatched | Effect | Responses, in order |
| --- | --- | --- |
| Foreground run in flight | run discarded, everything released | `RUN_REPORT` for the `RUN` request: `stopped`, its instruction count and elapsed time. Then `RUN_REPORT` for the `STOP` request: `stopped`, the same count and time |
| Background run | run discarded, everything released | `RUN_REPORT` for `STOP`: `stopped`, the run's count and time |
| No run | everything released, **kept handles and outputs included**, as today | `RUN_REPORT` for `STOP`: `stopped`, zeros |
| Release fails | BVM22: the port's fault-stop hook runs and the release stays pending. While it is pending `RUN` and the upload requests are refused with `BoardFault`. A later `STOP`, `RESET_VM` or reset-flagged `RUN` retries the release, and a retry that completes it ends the pending state (BVM22, "When release fails"); `PROGRAM_BEGIN` and `PROGRAM_END` do not retry it | `BoardFault`, "resource cleanup failed", for `STOP`; and for the `RUN` if one was waiting |

Every admitted request gets exactly one response with its own id, with two
exceptions: a `RUN` ended by `HELLO`, and a response dropped at the write
deadline. `STOP` is safe to repeat: a second one finds no run.

**A `STOP` that loses the race with a halt.** If the run halted with keep
just before the `STOP` was dispatched, the `STOP` finds no run and releases
what the halt kept. That is what `STOP` means, and the host can see it
happened: its `RUN` report says `halted`, and the record's `end_reason` is 0,
not 4. A host that wants the report without that risk asks `RUN_STATUS`
instead.

The other control requests in flight:

| Request | Effect on a foreground run |
| --- | --- |
| `RESET_VM` | as `STOP`; answered with its own empty response after the `RUN`'s report |
| `BOOTLOADER_REBOOT` | as `STOP`; the `RUN`'s report, then its own response, then the reboot. It is served, not `Busy`: a board must be recoverable while a program runs |
| `PING`, `RUN_STATUS` | answered between slices; change nothing |
| `HELLO` | ends the run (stopped, released, `end_reason` 5) and sends no report for the old `RUN`. If the release fails, `HELLO` is still answered; the release stays pending and the new session's `RUN` is refused until a `STOP`, `RESET_VM` or reset-flagged `RUN` completes it |

**Release** follows BVM22's table through `Runtime::release_all`, unchanged.
Three rows are restated because this design moves them:

| Event | Release |
| --- | --- |
| `PROGRAM_BEGIN` | Nothing (was: everything). With `discard_first`, everything, when it drops a program |
| A commit at `PROGRAM_END` | Everything, before the slot is assigned, whether or not a run is in progress; a failed release refuses the commit (1.9) |
| A run ends with `budget_exceeded`, foreground or background | Everything. A slice that ends on its quantum is a pause and releases nothing |

**Requests in flight, and `pipelining`.** BVM01 says at most one request may
be in flight on a board that does not advertise `pipelining` (BVM22 bit 2).
That sentence becomes: at most one **ordinary** request. On every live
board, while a `RUN` is in flight, the host may also have **one control
request** outstanding, and may have sent at most 64 bytes of them that the
board has not answered. This is not pipelining: the board serves them
between slices in arrival order, they are a closed list, and none starts
work. `pipelining` keeps its meaning, any requests in flight, and no V1
board sets it.

### 2.5 Cost and bounds

**Per check point.** From the table in 2.2: nothing at a backward jump; one
clock read and compare after a waiting call; one clock read per slice.

**Per slice turn** (leaving the interpreter, `try_read_byte` returning "no
byte", comparing the run's deadline and budget, housekeeping, entering
again). It happens once per `slice_instructions` instructions or
`poll_interval_ms`, whichever comes first. With `T` the cycles of one turn
and `n` the instructions of one lap, the cost per lap is
`T · n / slice_instructions`.

W0 measured today's proxy for a turn on the three boards: one
`serve_available` that finds no byte, then one `poll_background(1)` of a
program whose lap is a bare backward jump (so the lap itself is negligible).
The proxy includes what the new turn will not (parsing the module header, a
traced clock hook) and lacks what it will (the budget and deadline tests), so
W5 and W13 measure the real one. Medians of 30 trials of 1,000 turns; the
spread between trials was under 0.1%.

| | ESP32 (240 MHz) | Pico (125 MHz) | Uno R4 (48 MHz) |
| --- | ---: | ---: | ---: |
| Turn, cycles (12-byte / 248-byte module) | 7,862 / 7,884 | 4,069 / 4,106 | 3,002 / 3,020 |
| of which the transport look that finds nothing | 2,175 | 334 | 223 |
| Worst single turn seen (interrupts included) | 16,925 | 15,370 | 3,288 |
| One clock read (`millis`), cycles | 224 | 192 | 20 |
| Cycles per instruction: arithmetic loop | 88.2 | 81.2 | 73.8 |
| Cycles per instruction: pin loop | 164 | 139.7 | 134.4 |
| Cycles per instruction: straight-line `Nop`s, the peak | 38.7 | 27.5 | 21.5 |
| Chosen `slice_instructions` | 2,048 | 1,024 | 1,024 |
| Turn as a share of a slice, arithmetic / pin loop (248-byte module) | 4.4% / 2.3% | 4.9% / 2.9% | 4.0% / 2.2% |
| Chosen `poll_interval_ms` | 10 | 10 | 10 |

The share is `T / (slice_instructions · c)`, independent of the lap's length.
`slice_instructions` is the smallest power of two that keeps it at or under 5%
for the arithmetic loop. A slice of the pin loop then lasts 1.4 ms, 1.1 ms and
2.9 ms, well inside `poll_interval_ms`. The Uno R4 figure is for the UART
bridge; its SerialUSB server's turn also runs `tud_task_ext` and was **not
measured**. BVM03's rule applies: the change alters the loop's machine code,
so BVM20's tables are measured again and none is quoted across this change.

**Why the work is bounded.** One `poll` reads at most `wire_bytes` bytes,
dispatches at most one frame, writes at most two responses each within
`write_deadline_ms`, and runs at most one slice. A slice executes at most
`slice_instructions - 1 + L` instructions (BVM03, `L` = code length) and,
once `poll_interval_ms` has passed, at most one more waiting call.

**The longest one `poll` may take** follows from that, in the terms of the
stop bound below: the dispatch of one frame, then two writes, then one
slice with at most one waiting call, with one housekeeping round.

```text
T_poll <= E_any + R + D + W + H + 2 · write_deadline_ms
E_any  = the longest dispatch of any one frame: end_timeout_ms, store_timeout_ms,
         or a STOP, RESET_VM or HELLO, whose dispatch is release_all (R)
```

`R` is in it because a `STOP` is dispatched inside a `poll`, and
`release_all` on a dead socket or a hung bus is as slow as that port lets it
be. In `PORT_LIMITS` terms it is bounded by
`POLL_BOUND_MS = max(end_timeout_ms, store_timeout_ms) + stop_latency_ms`,
since `stop_latency_ms` already contains `D`, `W`, `H`, `R` and both
writes. A port's image watchdog is sized from this constant
([1.1](#11-sizes-and-one-place-they-are-stated)).

**Stop latency**, from the last byte of `STOP` reaching the board's receive
buffer to the last byte of its response leaving:

```text
T_stop <= E + D + poll_interval_ms + W + H + R + 2 · write_deadline_ms

E = the longest dispatch of one earlier frame still being served:
    0 during a foreground run (only control requests are served);
    end_timeout_ms or store_timeout_ms during a background run with an upload
D = (slice_instructions - 1 + L) · c    c = cycles of the slowest call that returns at once
W = the longest single waiting call the board's features allow
    (a sleep contributes at most poll_interval_ms)
H = one round of port housekeeping
R = the time of release_all
2 · write_deadline_ms = the RUN's report, then the STOP's response
```

| | ESP32 (240 MHz, `L` 8,192) | Pico (125 MHz, 8,192) | Uno R4 (48 MHz, 4,096) |
| --- | ---: | ---: | ---: |
| `D`, worst case at `c` = 1,000 cycles | 43 ms | 74 ms | 107 ms |
| `D`, every instruction as dear as one `gpio.write` lap (656 / 559 / 538 cycles) | 28 ms | 41 ms | 57 ms |

These rows are arithmetic on the chosen constants and W0's cycle counts, not
measurements of stop latency, which was **not measured**.

The other terms, rechecked against W0's figures:

| | ESP32 | Pico | Uno R4 (UART bridge) |
| --- | ---: | ---: | ---: |
| `frame(256)`, bytes on the wire | 268 | 268 | 268 |
| `write_deadline_ms` must be at least `2 · 268 · 1000 / tx_bytes_per_second` | 6.1, so 7 | 1.1, so 2 | 48.3, so 49 |
| Chosen `write_deadline_ms` | 20 | 20 | 100 |
| `2 · write_deadline_ms` in the stop bound | 40 ms | 40 ms | 200 ms |
| One report on the wire (a 96-byte payload, 107 bytes, at the stated `tx_bytes_per_second`) | 1.2 ms | 0.2 ms | 9.6 ms |
| `poll_interval_ms` | 10 ms | 10 ms | 10 ms |
| A turn, the proxy | 0.033 ms | 0.033 ms | 0.063 ms |
| Stop bound with `E` = 0 and no waiting call at all (`W` = 0), `D` at its worst, without `H` and `R` | 93 ms | 124 ms | 317 ms |
| The same when the program sleeps (`W` = `poll_interval_ms`) | 103 ms | 134 ms | 327 ms |

So on the Uno R4's UART bridge the write deadline, not the slice, is the
largest term, and on every board the bound without `H`, `R` and `W` is
between a tenth and a third of a second. `H`, `R` and each port's `W` are
**not measured**; `stop_latency_ms` cannot be stated until W13 has them.
The earlier guess that a UART report takes "about 2 ms" was low for the Uno
R4: 9.6 ms at the measured 11,176 bytes a second.

`W` is what dominates on a board with buses or sockets: BVM03's wall-time
bound gives `32 · T` for the DNS exchange. A waiting call also starves
whatever the loop services: on the Uno R4, USB is serviced only by `poll`,
so a long `W` makes the host see a stalled device. `stop_latency_ms` in
`PORT_LIMITS` is the qualified value of the whole expression for that port.
A port whose `W` is unbounded cannot be qualified, and that is a port defect
to fix, not a number to pick. (BVM22's fix `2b06ba60aa` stopped the Uno R4's
Qwiic bus and `Serial1` from locking the board; W13 measures what bound
they now have.)

Three things this design changes on a board and has not measured; each is a
W0 or W13 measurement with a pass condition in [4.5](#45-per-port-qualification-on-hardware-bvm14):

| Measure | Why |
| --- | --- |
| Stack high-water of `poll` with a slice inside it, on every port; on the Uno R4, of the VM's own 4,096-byte stack and of the main stack beside it, which now carries every interrupt handler | the run now nests under the endpoint instead of under a frame handler, and W0 found today's paths already use 1,548 bytes there |
| The longest gap between two housekeeping rounds (a slice, plus `PROGRAM_END` with validation) against each port's watchdog and USB service needs | the loop is the only thing servicing them |
| Jitter of a pin loop: the distribution of lap times, not the median | a slice turn, and a blocking response write (1.2 ms for a report on the ESP32's UART, 9.6 ms on the Uno R4's bridge, by W0's rates), land inside some laps |

### 2.6 Budgets

`RunRequest` keeps its layout and gains `session: u32` at the end
([2.3](#23-the-last-run-record-and-run_status)). Both budgets limit the **whole run**, and
each value means the same thing in both modes:

| Value | `instruction_budget` | `time_budget_ms` |
| --- | --- | --- |
| 0 | executes nothing (BVM03) | refused, `BudgetNotAllowed` |
| `1 ..= cap` | that many, rounded up to a check point | that long, overshooting by at most one slice |
| above the cap, below `0xFFFF_FFFF` | foreground: refused. Background: allowed | the same |
| `0xFFFF_FFFF` | no limit. Background only; foreground: refused | the same |

A refused request gets `BudgetNotAllowed` (`0x0221`, `detail` = the cap it
exceeded, or 0 for a zero time budget) before anything runs. It is not
clamped: a host that asked for a minute and got ten seconds must be told.
The host knows both caps from its table and refuses locally first.

`time_budget_ms` is measured on the board's clock from the same instant as
`elapsed_ms`, with wrapping subtraction, and compared between slices. A run
that reaches a budget ends with status `budget_exceeded`; `end_reason` in the
record says which, the instruction budget if both.

**The caps are per port.** `max_foreground_ms` is proposed as 10,000 on
every V1 port. The instruction cap is the backstop: it ends a run where the
clock still moves but cannot be trusted, and where the stuck-clock tests of
2.2 would have to be wrong for the run to go on. It must not end a run
before the time cap does. So:

```text
max_foreground_instructions = 2 · peak_instructions_per_second · max_foreground_ms / 1000
```

The peak is not the shortest loop: W0 found a long straight-line lap of `Nop`
runs 2.3 to 3.4 times as many instructions a second as an arithmetic loop,
because the meter is charged a block at a time.

| Instructions per second, 30 runs of about 1 s | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| Bare backward jump | 2,567,000 | 1,667,000 | 725,000 |
| Arithmetic lap | 2,721,000 | 1,540,000 | 651,000 |
| Pin loop | 1,463,000 | 895,000 | 357,000 |
| 100 `Nop`s and a jump (peak) | 6,194,000 | 4,550,000 | 2,229,000 |
| `peak_instructions_per_second` in `PORT_LIMITS` | 6,250,000 | 4,550,000 | 2,250,000 |
| `max_foreground_instructions` | 125,000,000 | 91,000,000 | 45,000,000 |

By itself the cap would let a loop that never sleeps run much longer than
10 s on a board whose clock has stopped: a pin loop for about 85 s, 102 s
and 126 s. That case is ended by the instruction test of
[2.2](#22-what-ends-a-slice) in about a tenth of a second instead, so the cap is
reached only on a clock that moves. A single figure for every board would
still be wrong by a factor of nearly three. The TCP server's `MAX_FOREGROUND_INSTRUCTIONS`
and its `admit_run` cap are deleted in favour of the same two constants in
its `PORT_LIMITS`.

### 2.7 The feature bit, and continuing a run

BVM22 owns the feature registry. BVM27 requests one bit; the coordinator has
assigned the next three together:

| Bit | Name | Requested by | Set when the board |
| ---: | --- | --- | --- |
| 21 | `background_runs` | BVM27 | advances a run while no request is in flight |
| 22 | `held_resources` | BVM26 | (defined there) |
| 23 | `link_loss_release` | BVM26 | (defined there) |

- The bit and the refusal come from one place: `PORT_LIMITS.background_runs`.
  `features!` sets bit 21 from it, and the device refuses a `RUN` with
  `background_run` set when it is false: `UnsupportedCapability` (`0x0100`),
  "background runs not supported", before anything runs. That is the error
  BVM03's "Main Loop" names. They cannot disagree.
- The host checks the bit first and reports `BackgroundRunsUnsupported`
  without sending.
- A board must not answer `running` unless it will run another slice without
  being asked.
- Every V1 live port sets it, because `endpoint.poll` is the only loop body
  there is. A later port whose transport can only be read by blocking cannot
  run this engine in the background, and the host must know before it
  deploys a rule.
- Rule among bits, checked at build time: `stored_programs` with boot autorun
  requires `background_runs`.
- BVM14 qualification for the bit: a background run advances with a silent
  host, on hardware.

**A foreground run cannot be continued.** When it ends for any reason it is
over: its cursor is gone and, except for a halt with keep, everything it held
is released. A second `RUN` with a new request id starts at instruction 0.
This is BVM22's rule and BVM27 keeps it: a cursor that outlives its request
needs an owner and a lifetime, "continue" after a release would resume a
program whose handles are closed, and the cases it would serve have answers.

| The host wants | It uses |
| --- | --- |
| A longer run | a larger budget, up to the caps |
| A program that outlives one request | a background run, `RUN_STATUS` and `STOP` |
| State carried from one run to the next | a halt with `keep_handles_after_run` (BVM22) |

### 2.8 Host timeouts

The host's wait is derived from what it asked for. The board's clock, not
the host's, enforces the budget; the host's deadline only detects a board
that has stopped answering. Every deadline includes `stop_latency_ms`,
because a board may be inside a slice of a background run when any request
arrives, and the host does not always know that one exists.

```text
base = transport default (1 s on serial) + stop_latency_ms
```

| Request | Deadline |
| --- | --- |
| `HELLO`, `PING`, `RUN_STATUS`, `PROGRAM_BEGIN`, `PROGRAM_CHUNK`, `STOP`, `RESET_VM` | `base` |
| `PROGRAM_END` | `base + end_timeout_ms` |
| `STORE_PROGRAM` | `base + store_timeout_ms` |
| `RUN`, background | `base` (the first slice) |
| `RUN`, foreground | `base + time_budget_ms + time_budget_ms / 50 + 1`, in saturating integer milliseconds |

The fiftieth (2%) is an allowance for the difference between the board's clock and the
host's. It is a proposal: W13 measures each board's clock against the host
and the allowance is set per port from that.

**When a foreground `RUN` passes its deadline** the host does not send
`STOP`. It asks:

```text
mine = the session number this host got in its own HELLO_ACK; every RUN carries it

RUN_STATUS (repeated at most three times, deadline base each)
  no answer                           -> BoardUnresponsive; the session is not reused
  board_nonce changed                 -> BoardReset; the run is gone. The RUN is NOT
                                         sent again: the program may have caused it
  session != mine                     -> SessionLost: another HELLO has happened (another
                                         host, or this board reset and was greeted).
                                         The outcome of the RUN is unknown. It is NOT
                                         sent again, and nothing is waited on or stopped
  session == mine, and the record is:
    in flight, this id, run_session == mine
                                      -> the board is slow: wait one more base,
                                         then STOP (below)
    ended, this id, run_session == mine
                                      -> the report was lost: use the recorded one.
                                         Nothing kept is disturbed
    this id, run_session != mine      -> an old session's run that happens to share the
                                         id. It is not this host's: not waited on, not
                                         stopped, and the RUN is NOT sent again;
                                         the error is SessionLost
    another id, or no run             -> the RUN never arrived: send it again with the
                                         same request id, once
  NoSession to the repeated RUN       -> BoardReset, as above
  StaleSession to any RUN, first or repeated
                                      -> SessionLost. This one is certain: the board
                                         refused the RUN before anything started
```

The `RUN` is sent again in exactly one case: the board is still in this
host's session and its record shows that this request never started a run.
If a `HELLO` from elsewhere lands between that `RUN_STATUS` and the `RUN`
sent again, the board refuses the `RUN` with `StaleSession`, because the
frame names the old session. So this holds without a condition on timing: a
`RUN` runs only in the session it names, at most once, and its sender is
never given a report from another session. The one assumption is one host
per session (Trust model).
In every other case the host reports a typed error and leaves the decision
to its caller, because a second run of a program that moves an actuator is
worse than an error.

**`STOP`** is repeated like any other request: a new request id, at most
three times in all, each waiting `base`; then `BoardUnresponsive`.

The client API changes to match:

```rust
let run = client.start_run(program_id, flags, budgets)?;   // RUN sent
run.stop()?;                    // may be called while the run is in flight
let report = run.wait()?;       // the RUN's report
```

`run()` remains as `start_run(..)?.wait()`. `wait_or_stop(&StopSignal)`
takes a flag another thread may set (a Ctrl-C handler); the wait loop reads
with a short timeout, sends `STOP` when the flag is set, and then collects
both reports. While a `RUN` is in flight the session accepts a response for
either outstanding id; a repeated response for a control id it has already
completed is dropped, and any other id is a protocol error. The session
program of BVM04h gains `stop` and `status` lines that are accepted while
`run` is waiting.

`STORE_PROGRAM` is checked first (id, length and CRC; a refused store
changes nothing, a running program included). One that passes discards a
background run before it writes (BVM22's release
table), so a flash erase never stalls a running program. It does stall the
loop, and on a chip that cannot service USB while it erases flash (the
RP2040 runs with interrupts off during an erase) the host may see the device
stall for the length of the erase. `store_timeout_ms` is that port's
qualified figure, and the port must show the host does not drop the device
during it.

## 3. Ejected images

A run ends in the same ways on every deployment:

| Ending | Live image | Embedded VM image | Native C |
| --- | --- | --- | --- |
| Halt | BVM22's release, keep honoured | the same | the function returns; the admitted module closed its handles |
| Fault | release, then the fault | release; on failure the fault-stop hook | fault status; the firmware calls its fault-stop hook (BVM22) |
| Budget | `budget_exceeded`, release | none unless the build sets one | none |
| Stop | a `STOP` frame between slices | the stop source between slices | the stop hook at stop points, if emitted |
| Reset or power | — | — | — |

`STOP` is defined once: **between two slices, the stop source said stop; the
run is discarded there and everything is released.** What differs is the
stop source.

**The stop source is injected, and has no default.** The embedded runner
takes it as a parameter:

```rust
pub trait StopSource { fn stop_requested(&mut self) -> bool; }

EmbeddedRunner::new(runtime, module, stop_source, limits)
```

It is not a `BoardHal` method with a body that returns `false`: a port that
forgot to implement it would silently build an image that cannot be stopped.
An image with no stop source passes the named type `NeverStops`, and its
eject report then says "this image cannot be stopped except by reset". The
report says the same of every native C image built without `stop_points`. The
live device's stop source is its endpoint.

- **Embedded VM image.** It runs the same engine: one slice, then the stop
  source and the port's housekeeping. After a stop it releases through
  `release_all`; if that fails it calls the port's `fault_stop` hook, as
  BVM22 step 1 does for any failed release with no host. Then it halts and
  does not restart. It links no protocol endpoint and no frame decoder.
- **Native C.** By default no stop point is emitted: the function runs to
  its own end, exactly as a VM run with `NeverStops` and no budget. With the
  ejector option `stop_points`:
  - after each taken backward jump, and after each hook that may wait
    returns, the C tests `bvm_hook_stop_requested()`;
  - a `time.sleep_ms(d)` whose `d` is above the quantum, or not a constant,
    is emitted as a loop of `bvm_hook_sleep_ms` calls of at most one quantum
    with the test after each, so a 65 s sleep is stopped within one quantum,
    as in the VM. The quantum is an ejector option and defaults to the
    port's `poll_interval_ms`;
  - on true the function returns `BVM_NATIVE_STOPPED`. The firmware around
    it **must** then call the port's `fault_stop` hook before doing anything
    else: the function has released nothing, and its outputs are still
    driven. The generated header says so beside the status, and the
    template firmware of each port does it.

  The cost is one call and one branch per lap, paid only by images that ask
  for it; BVM20's native numbers are for images without it.

**Native C does not release.** BVM22 records that an ejected function
returns and leaves its pins as they are, and that the firmware around it
must call its fault-stop hook; releasing inside the function is BVM22 step 5.
Until that step, a stopped native image is made safe by `fault_stop`, not by
the release the VM performs, and the equivalence below compares **the trace
up to the stop only**.

**Stop points are numbered** `1, 2, …` in the order they are passed: each
taken backward jump, each return of a call that may wait, and each sleep
quantum of a long sleep. Slice entry is not a stop point (native code has no
slices), and neither is a slice that ends on its instruction or wall
quantum. The property: for every admitted module and every `k`, the HAL
trace of the native function whose hook first returns true at stop point `k`
equals, modulo sleep splitting, the trace of the interpreter whose stop
source first returns true at stop point `k`, when the interpreter runs with
`slice_instructions = 1` and the same quantum. After BVM22 step 5 the
comparison extends through the release.

## 4. Testing

### 4.1 The reproduction tests flip

`board-vm-port-tests` is on this base. Every test that asserts a
defect is rewritten to assert the fix, keeps its place, and loses the
`defect_2418x_` prefix.

| Test today | Asserts after |
| --- | --- |
| `defect_24181_{esp32,pico}_takes_at_most_248_bytes_of_its_8192` | every size from the smallest module to 8,192 uploads and runs; 8,193 is `ModuleTooLarge` locally and `ProgramTooLarge` from the board |
| `defect_24181_uno_r4_serial_usb_takes_at_most_248_bytes_of_its_4096` | the same to 4,096; and replacing a 3,000-byte program with another is `ReplaceNeedsDiscard` under `Atomic` with the old program still running |
| the sweep's four outcomes (uploads / `BoardFault` / silence / `OutputTooSmall`) | one outcome below the limit, one typed error above it; "no reply" does not occur through the client |
| the `sim://` 504-byte case | `sim://<board>` has that board's limits exactly |
| `a_foreground_run_of_an_endless_loop_returns_at_the_instruction_budget` | unchanged, and the count equals the single-slice count |
| `a_budget_exceeded_foreground_run_cannot_be_resumed` | still cannot; nothing it opened is open; the same request id returns the same report without running |
| `defect_24182_time_budget_ms_is_ignored` | a 1 ms limit ends the sleeping loop within one slice of 1 ms, `budget_exceeded`, `end_reason` 3 |
| `defect_24182_the_largest_budget_keeps_the_board_away_indefinitely` | the request is refused with `BudgetNotAllowed` |
| `defect_24182_stop_during_a_foreground_run_waits_for_the_run_to_end` | the run's report is `stopped`, then the `STOP` report, within the bound of 2.5 on fake time |
| `defect_24182_{esp32,pico,bench_live_loop_shape,uno_r4_uart}_background_run_stalls_after_one_slice` | the program advances with a silent host and `STOP` ends it; the loop bodies are the real `endpoint.poll`, not reproductions |
| `defect_24182_loopback_background_run_never_advances` | the virtual board advances as its port does |
| `uno_r4_serial_usb_…` and `tcp_server_background_run_advances_and_stops` | unchanged in what they assert; rewritten onto `endpoint.poll` |

### 4.2 Properties

| # | Property | Method |
| --- | --- | --- |
| L1 | For every port profile and every module length from the smallest valid module to `max_program_bytes`: the upload succeeds, the board holds exactly the module's bytes, and it runs. For every length up to `atomic_replace_bytes` it replaces any loaded program without `discard_first` | Exhaustive over lengths on each virtual board |
| L2 | **Atomic replace.** Over any sequence of: uploads (complete, abandoned at any chunk, failing CRC, failing validation, refused for space), `HELLO`, `RESET_VM`, runs, stops, **delayed duplicates of any earlier frame, and frames from a second host with its own request ids**: every loaded program is byte-identical to some upload that passed `PROGRAM_END`; an upload that did not pass, without `discard_first`, changes no loaded program, no run and no resource; and a loaded program is never a mix of two uploads | Stateful property test against a model; restates BVM22 P9 per slot |
| L3 | Any split of a module into in-order chunks of 1 to `max_chunk_bytes`, with any chunk or acknowledgement repeated immediately any number of times, loads the same bytes. A repeat that arrives **after later chunks** is refused and loads nothing wrong. Any other order is refused with the board's expected offset | Property test |
| L4 | For every frame length from 0 to twice the wire buffer: the board answers with a typed error or (only above the wire buffer) stays silent, and the next valid frame is served | Exhaustive per profile |
| L5 | **Slicing independence.** For every program, budget, slice quantum, wall quantum and clock schedule (any clock that advances, and a clock that never advances from the run's start, where both runs fault with `ClockStuck` at the same sleep call or the same instruction): the sliced run ends at the same instruction, with the same count, status and stack, as one slice with that budget, and with the same HAL trace modulo sleep splitting. Includes programs whose budget is reached at a sleep. **On the counted clock with zero turn durations the equality includes every value `time.now_ms` returns to the program and the reported `elapsed_ms`**, for programs that read the clock and branch on it; with non-zero turn durations it is claimed for programs whose path does not depend on the clock's value. On a clock that stops part-way the sliced run is a prefix of the unsliced one followed by `ClockStuck` (L23 bounds where) | Property test against the single-slice runtime of BVM03's `budget_horizon.rs`; for a stopped clock, against the same engine with `slice_instructions` at its maximum |
| L6 | **Stop is bounded by the formula.** The fake HAL assigns every call a duration, housekeeping a duration and each write a duration. For every program on every profile and a `STOP` injected at any fake-time instant, the response leaves within `E + D + poll + W + H + R + 2·write` **computed from the durations assigned in that test**, not within the port's `stop_latency_ms` constant. Afterwards BVM22 P10 holds and a valid module runs | Property test over injection times, programs with long sleeps and every waiting call kind |
| L7 | **On a clock that advances** (at any rate, including one that runs slow and one that jumps past the end of the sleep): a sleep of `d` ms with `d > poll_interval_ms` lasts, on the fake clock, at least `d` and at most `d + 1` + one poll turn (one dispatch included), **including with a HAL whose sleep returns early by any amount**, and no subtraction underflows; a sleep with `1 <= d <= poll_interval_ms` is exactly one HAL sleep of `d`; `d = 0` completes at once. For every `d` in 0..=65,535. **On a clock that never advances**, for every sequence of sleep calls with any `d` in 0..=65,535: the run faults with `ClockStuck` at exactly the HAL sleep that takes the sum of requested milliseconds since the run started past `2 · poll_interval_ms`, or earlier, at a slice entry, when it has executed more than `STUCK_CLOCK_INSTRUCTIONS` instructions first (L23), and is released; no sleep longer than `poll_interval_ms` completes; zero sleeps alone never fault. **On a clock that stops and restarts**: the sum is 0 again after the first HAL sleep that sees the clock moved, so a run faults if and only if more than `2 · poll_interval_ms` is requested within one stopped stretch. A working clock with `clock_tick_ms <= poll_interval_ms` and a HAL that honours its sleeps never faults | Exhaustive over `d` at fixed interleavings; property test over interleavings, sleep sequences and clock schedules |
| L8 | With a silent host, a background run's HAL trace equals the foreground trace of the same program on every profile, modulo sleep splitting | Property test |
| L9 | Every admitted request gets exactly one response with its id, in every interleaving of `RUN`, the six control requests and upload requests, except a foreground `RUN` ended by `HELLO` and a response dropped at the write deadline; the `RUN`'s report precedes the `STOP`'s | Stateful property test |
| L10 | A request is accepted if and only if both budgets are allowed for its mode by the table of 2.6; accepted foreground runs end within `max_foreground_ms` + one slice of fake time; on a clock that never advances every run that does not end otherwise ends with `ClockStuck`, before more than `2 · poll_interval_ms` + one HAL sleep has been requested in sleeps of any length and before more than `STUCK_CLOCK_INSTRUCTIONS + L` instructions have run, so the instruction cap is not what ends it unless the budget asked for is smaller; with the stuck-clock tests switched off (a test build) the cap still ends it | Boundary-exhaustive at each cap, 0 and `0xFFFF_FFFF`; property test between |
| L11 | Native C with stop points: the trace-prefix equivalence of section 3, for every admitted module and every `k` up to a bound, including modules with sleeps longer than the quantum | Differential test in the ejector |
| L12 | The virtual board and the firmware of each port are built from the same `PORT_LIMITS` | A test that names the constant item, per port |
| L13 | After any sequence of runs (with and without keep), uploads and commits: a `RUN` starts only if the stack's depth equals the module's validated entry depth; otherwise `InvalidProgram` and no state changes. A flagged module is never loaded: `PROGRAM_END` refuses it and host `admit` refuses it first | Stateful property test; extends BVM22 P2 over commits |
| L14 | **A commit releases; nothing else in an upload does.** Immediately after any commit BVM22 P10's released state holds (nothing open, nothing driven, stack empty). After any `PROGRAM_BEGIN`, chunk, failed `PROGRAM_END` or `already_loaded`, every handle, output and stack value is exactly as before | BVM22's P10 test with uploads added to its alphabet |
| L15 | For every pair of programs A (ends with keep, handles open, outputs driven) and B (committed afterwards): every resource A held is in the safe state before B's first instruction, and B can open any pin A held | Property test over generated pairs |
| L16 | **`RUN` runs once, in the session it names, and a host only acts on its own run.** A `RUN` whose `session` is not the board's current one gets `StaleSession`: the HAL trace has no call from it, nothing is released and the record is unchanged; this is tested before the repeat rule, so a stale `RUN` with the record's request id is not answered from the record. **Interleaved second host:** for every interleaving of two hosts' `HELLO`, `RUN`, repeated `RUN`, `RUN_STATUS` and recovery steps, with equal host nonces, request ids and payloads allowed, and with a `HELLO` allowed between any two frames (between a `RUN_STATUS` and the `RUN` sent again included): each `RUN` request a host makes runs its program at most once; no host is given a report of a run started in another session; every `RUN` sent for a superseded session ends in `SessionLost`. **Stale `RUN`:** a `RUN` frame delivered after any number of later `HELLO`s, or after a reboot followed by `HELLO`s (within the bounds of 2.3), runs nothing. Not covered, by the Trust model: two hosts in one session. A host whose `RUN_STATUS` shows `session` different from its own, or its request id with another `run_session`, reports `SessionLost` and sends no `RUN` and no `STOP`. Also: **`RUN` runs once.** Assuming the link delivers each direction in order (frames may be lost or duplicated, not reordered; every V1 transport is a byte stream): for every sequence in which a `RUN` frame is delivered 1 to 4 times at any points (in flight, after the end, after other requests, while another request would get `Busy`), the program's HAL trace is that of one run, and every delivery in the same session gets the same report. After a `HELLO`, the same request id starts a new run, **with a host whose nonce and request ids are identical in both sessions**. A host that issues 65,536 requests never gives the last `RUN`'s id to another request. The same id with another payload is `InvalidFrame` and runs nothing. A refused `RUN` does not change the record | Stateful property test |
| L17 | `RUN_STATUS` at any point agrees with a model of the last run (state, request id, end reason, report), and changes nothing | Stateful property test |
| L18 | **No poll blocks.** With a write side that accepts no bytes and a read side that errors, every `poll` returns within `2 · write_deadline_ms` + one slice of fake time, a run keeps advancing, and `dropped_responses` counts each dropped response | Property test on each profile |
| L20 | **A reboot is visible.** For every point in a session at which the virtual board reboots: `board_nonce` differs from the previous boot's, the first session of the new boot is a number the previous boot did not issue, the next `RUN` or upload request is `NoSession`, the host reports `BoardReset`, and no `RUN` is sent again after it |  Stateful property test with reboots in the alphabet |
| L21 | An ordinary upload of a module that is already loaded is one exchange on every profile and releases nothing; with `force` it uploads. On a profile where chunk sizes differ, a background `RUN` during an idle-sized upload starts, and the uploader gets `UploadDiscardedByRun` and completes at the smaller size | Property test |
| L22 | **`STORE_PROGRAM` stores only what it names.** For every loaded program and every `STORE_PROGRAM` whose `program_id`, `total_len` or `program_crc32` differs from the loaded program's in any one field, any two, or all three (each field also off by one and with one bit flipped): the answer is `ProgramNotLoaded`, the fake flash records no erase and no write, the stored program is byte for byte what it was, and a background run is not discarded. With all three equal the store happens and what is stored has that length and CRC. Stateful: for every interleaving in which a second host commits a program (the same id included, the same id and length included) between the first host's `PROGRAM_END` and its `STORE_PROGRAM`, the first host's store gets `ProgramNotLoaded` and flash is untouched, unless the second host's bytes have the same id, length and CRC (the deliberate case the Trust model leaves open) | Exhaustive over the field combinations on the fake flash; stateful property test with two hosts |
| L23 | **A stopped clock is found without a sleep, and a working clock is never accused.** (a) For every `PORT_LIMITS` in the tree, `STUCK_CLOCK_INSTRUCTIONS` is the largest `n` with `n · 1000 <= (2 · poll_interval_ms + clock_tick_ms) · peak_instructions_per_second`, checked in 128-bit arithmetic. (b) **On the counted clock of 1.8**, at every rate from one instruction a second to 20 times `peak_instructions_per_second` (the default rate, the peak, included), with any per-instruction durations at or above `1 / (20 · peak)` and any HAL durations: no run of any program, sleeping or not, ends with `ClockStuck`; in particular a compute loop of 10 · `STUCK_CLOCK_INSTRUCTIONS` instructions with no HAL call runs to its end on every profile of the virtual board **and through the TCP server**, in the foreground and in the background. With a clock reading that changes in the middle of a slice (seen at check point 3), the count restarts at that read: a program arranged so that `STUCK_CLOCK_INSTRUCTIONS` instructions precede such a read and as many follow it does not fault. (c) On a clock that never advances: a run that does not otherwise end faults with `ClockStuck` at the first check point at which its count is at least `STUCK_CLOCK_INSTRUCTIONS + 1`, the same instruction for every `slice_instructions`, and is released. (d) On a clock that stops at any instant and stays stopped: `ClockStuck` within `STUCK_CLOCK_INSTRUCTIONS + slice_instructions + 2 · L` instructions of the stop. (e) On a clock that stops and restarts: no fault if at most `STUCK_CLOCK_INSTRUCTIONS` instructions ran between the last change of reading the engine saw before the stop and the first it saw after, and no more than `2 · poll_interval_ms` of sleep was requested in the stopped stretch. (The count starts at the last reading seen, which can be up to one tick and one slice before the stop, so the stretch itself must be that much shorter.) Foreground and background alike | Exhaustive at `STUCK_CLOCK_INSTRUCTIONS - 1`, the limit and `+ 1`; property test over programs, instruction durations and clock schedules |
| L24 | **Nothing about time depends on the saturating count, on earlier runs, or on where a block ends.** **A slice that ends inside an owed sleep**, with the sleep's call at every offset of a block (so every size of pending block) and the clock moving during the sleep (so `stuck_count_at` is rewritten while the block is pending): `since()` at every later slice entry is at most the instructions really executed since that reading, never near 2^32, and no `ClockStuck` follows on a working clock; while the sleep is incomplete the instruction test is not made. A second, third and 1,000th run on one runtime, each after runs that left the wrapping counter anywhere (above `STUCK_CLOCK_INSTRUCTIONS` and just below 2^32 included), starts with `since()` = 0 and does not fault with `ClockStuck` on a working clock at its first slice entry or anywhere else. A program that calls `time.now_ms` at every offset inside a block of straight-line code reads, on the counted clock, the time of exactly the instructions executed before that call. Starting the runtime's wrapping counter at `2^32 - k` for every `k` in 0..=`2 · STUCK_CLOCK_INSTRUCTIONS`, and the report count at `u32::MAX - k` likewise, and (as a slow test) one background run of a compute loop executed for more than 2^32 + 2^20 real instructions on the virtual board and through the TCP server: fake time advances by `instructions / rate` throughout, before and after the report count saturates and across the counter's wrap; no `ClockStuck` on the counted clock; after the counted clock's `stop()` at any point, saturated or not, `ClockStuck` follows within the bound of L23 (d); the report's count is `u32::MAX` and stays there; a `time.now_ms` read by the program and `elapsed_ms` at the end include the instructions executed up to that read, with no slice boundary between | Exhaustive over `k`; one long run, in the nightly set |
| L19 | On a `Drops` profile, a host that follows 1.6 with a run in progress never overflows the receive buffer; with `max_chunk_bytes` raised by one the buffer does overflow in some schedule | Property test over slice and arrival schedules |

### 4.3 Fault injection

Each row is injected, asserted handled, and asserted recovered (a later
upload and run succeed), on every port profile, from a seeded plan.

| Fault | Expected |
| --- | --- |
| The `RUN` request lost | Deadline; `RUN_STATUS` shows another record or none; the host sends the `RUN` again with the same id; it runs once |
| The `RUN`'s report lost, no `STOP` sent | Deadline; `RUN_STATUS` shows `ended` with this id; the host uses the recorded report; a halt's kept state is intact |
| The `RUN` request delivered twice | One run; one report per delivery, identical |
| The board resets mid-run | `RUN_STATUS` carries a new `board_nonce`; the host reports `BoardReset` and does **not** send the `RUN` again; after `HELLO` it finds no program and no run |
| A second host sends `HELLO` while the first waits on a `RUN` whose report was lost | The first host's `RUN_STATUS` shows another `session`: `SessionLost`, outcome unknown; the `RUN` is not sent again and the second host's run is neither waited on nor stopped |
| An old session's ended run has the request id the new session's lost `RUN` used | `run_session` differs: `SessionLost`; the program does not run a second time and the old report is not taken for the new one |
| A second host has already sent `HELLO`; the first, unaware, sends a `RUN` | `StaleSession`: nothing runs, the record is unchanged, the first host reports `SessionLost`. The second host's later `RUN` with the same request id and payload runs its own program once and is not answered from a record of the first |
| A second host's `HELLO` lands between the first host's `RUN_STATUS` ("never arrived") and its `RUN` sent again | `StaleSession` to the `RUN` sent again; `SessionLost`; nothing runs |
| A `RUN` frame from an earlier session is delivered late, after a later `HELLO`, or after a reset and a `HELLO` | `StaleSession`; nothing runs. Before any `HELLO` of the new boot: `NoSession` |
| The same command line run twice (same host nonce, same request ids) | The program runs twice: the second `HELLO` is a new session |
| A partial response write (the host stops reading mid-frame, then resumes) | The host sees one malformed frame, then well-formed ones; its request is repeated and answered |
| A background `RUN` from a second host during an idle-sized upload, on a `Drops` profile | The run starts; the uploader gets `UploadDiscardedByRun` and finishes at the smaller chunk size |
| `STOP` lost | The host's `STOP` deadline passes; it sends `STOP` again; the run stops |
| `STOP` duplicated on the wire (same id) | Two responses with that id; the host drops the second; the board is idle and released |
| `STOP` sent twice by the host (two ids) | The second is answered `stopped` with zeros |
| `STOP` arrives as the run halts with keep | The `RUN` report says `halted`; the `STOP` report says `stopped` with zeros; the kept state is released; the record's `end_reason` is 0 |
| The `RUN`'s report lost after a `STOP` | The host has the `STOP` report; `RUN_STATUS` confirms `end_reason` 4 |
| `STOP` between two chunks of an upload | A background run stops; the upload continues and commits |
| `STOP` bytes interleaved inside a chunk frame | The chunk fails its CRC and gets no reply; the host repeats the chunk; the host's `STOP` retry covers a `STOP` that did not survive |
| A chunk lost; an acknowledgement lost; a chunk duplicated at once | The host repeats; the board acknowledges the repeat; the module loads once |
| A chunk of an abandoned upload delivered late, into a new upload | `ChunkOutOfOrder` (nothing changes), or `ChunkConflict` (staging discarded, the host restarts once); never a commit of mixed bytes |
| A response to a superseded request id arrives late | Dropped by the host; the upload continues |
| A chunk corrupted so that its frame CRC still passes (injected below the frame layer) | `ProgramCrcMismatch` at `PROGRAM_END`; the old program still runs |
| Link drop mid-upload, at every chunk boundary and inside a chunk | The host reports `LinkLost` after its retries; the board still has and still runs the old program; after `HELLO` a new upload succeeds |
| Link drop during a foreground run | The run ends by its time budget and is released; a later `HELLO` finds an idle board. With the `HELLO` arriving first, the run is ended by it |
| Link drop during a background run | The run continues; `HELLO`, `RUN_STATUS`, then `STOP` ends it |
| The host stops reading (the write side stalls) | Each response is dropped at `write_deadline_ms` and counted; the run advances throughout; when the host reads again `RUN_STATUS` reports the count |
| `try_read_byte` errors on every call for a while (cable out) | The run advances on every poll; when reads work again the next frame is served |
| Host sends 64 bytes of control requests during one long waiting call | None is lost; each is answered after the call |
| Chunks sent during a background run on a `Drops` port | None is lost at the stated `max_chunk_bytes` |
| Host floods bytes with no delimiter during a run | The run keeps advancing: one `poll` reads at most `wire_bytes` |
| The clock does not advance (the counted clock's `stop()`) | A run that sleeps faults with `ClockStuck` at the HAL sleep that takes the requested total past `2 · poll_interval_ms` (the third quantum of a long sleep; the third `sleep_ms(10)` of a loop at a 10 ms poll interval) and is released; a run that never sleeps, or only sleeps 0, faults with `ClockStuck` at the first check point after `STUCK_CLOCK_INSTRUCTIONS + 1` instructions and is released; the instruction cap is not reached. A later run on a working clock succeeds |
| The clock stops for a while and restarts (`stall(ms)`) | At most `2 · poll_interval_ms` requested, and at most `STUCK_CLOCK_INSTRUCTIONS` instructions run since the last reading the engine saw change, in the stopped stretch: no fault, and owed sleeps still last at least `d` by the clock. More: `ClockStuck`, as above |
| The VM stack overflows (the virtual board's deep-recursion call damages the modelled canary) | The check after that `poll` finds it: `fault_stop`, then nothing is served, no response to the request in progress. Recovery is a reset: a fresh board with the same profile works, and its boot nonce differs |
| `release_all` fails on `STOP`; on a replacing commit; on `HELLO` during a foreground run | BVM22: `BoardFault`, release pending, `RUN` refused until a `STOP`, `RESET_VM` or reset-flagged `RUN` completes the release. The commit is refused, the staging upload is discarded and a repeated `PROGRAM_END` commits nothing. `HELLO` is answered |
| Arena full; `discard_first` then a failed upload | The typed error for each; in the second, `RUN` is `ProgramNotLoaded` and a new upload succeeds |
| `Busy` on an upload request (a second host starts a foreground run) | The upload fails with `BoardBusy`, unretried; the staging upload is intact; the caller's later retry continues or restarts |
| `STORE_PROGRAM` during a background run | The run is discarded and released first (`end_reason` 6); the store completes within `store_timeout_ms` |
| Another host commits a different program between this host's `PROGRAM_END` and its `STORE_PROGRAM` | `ProgramNotLoaded`; no flash erase or write; what was stored before is still stored; the host reports that the loaded program is not the one it uploaded. Uploading again with `force` and storing succeeds |

### 4.4 Negative controls

Each must make the named test fail. For the runtime half of 2.2 (parts of
L5, L7, L23 and L24), `code/scripts/check_board_vm_timed_mutants.py` applies
such controls and checks that they do.

| Test | Controls |
| --- | --- |
| L1 | The host's chunk size raised by one byte; the board's echo restored |
| L2 | `PROGRAM_BEGIN` clearing the loaded program; the slot assigned before validation; the slot assigned before the release of a replaced run; packing skipped after a commit; the CRC not checked at `PROGRAM_END`; `discard_first` dropping a program when there was room without it; `already_loaded` answered when the id and length match and the CRC differs; `ChunkConflict` leaving the staging upload in place |
| L3 | A chunk accepted at any offset; a repeat with different bytes acknowledged |
| L5 | The last slice given the full quantum instead of what is left; the clock test ending a slice anywhere but a check point; the instruction test made before an owed sleep completes; the sleep's end computed without wrapping subtraction; the sleep stuck-clock test removed; the stuck-clock test completing the sleep instead of faulting; the stuck sum kept per sleep call instead of per run, so a loop of short sleeps never faults; the sum not reset when the clock moves; `d - elapsed` computed before `elapsed >= d` is tested |
| L6 | A firmware loop that serves without running a slice; a loop that runs a slice without reading the transport; the sleep yield removed; the clock test removed; a term dropped from the formula |
| L7 | The start taken at the slice's entry instead of the call's; the stuck sum counting calls instead of requested milliseconds, so zero sleeps fault; the threshold at `poll_interval_ms` or below, so a working clock with a coarse tick faults; an owed sleep completing when the HAL has been asked for `d` in total instead of when the clock shows it, so an early-returning HAL ends a sleep short |
| L9 | `STOP` in flight answered once only; the `RUN` left unanswered |
| L10 | A cap clamped instead of refused; `time_budget_ms` not compared; 0 treated as "no limit" |
| L12 | A virtual board with one limit changed by one |
| L13 | The entry-depth check skipped after a commit; a flagged module committed |
| L16 | The record not consulted, so a repeated `RUN` runs again; the record matched on request id without the session; `RunRequest.session` not compared, or compared after the repeat rule; `StaleSession` writing the record; the session numbering restarting at 1 on every boot; the session taken from the host's nonce; the host re-sending a `RUN` when `session` is not its own, or acting on its request id with another `run_session`; `Busy` tested before the repeat; a refused `RUN` writing the record |
| L14 | The release at commit skipped; a release at `PROGRAM_BEGIN` restored |
| L20 | A constant boot nonce; `NoSession` not enforced; the host re-sending the `RUN` after a nonce change |
| L21 | `restart` also switching off `already_loaded`; a background `RUN` answered `Busy` while an upload is staged |
| L22 | The length not compared; the CRC not compared; the id alone compared (today's behaviour); the comparison made after the erase; the check never switched on, so the board accepts any value as it does between W2 and W3; a background run discarded before the comparison |
| L23 | The instruction test removed, so a loop with no sleep on a stopped clock runs to the cap; the limit computed from the lowest measured rate instead of the peak, so straight-line code on a working clock is accused; `>=` in place of `>`; the limit's product computed in 32 bits; the count not reset when the clock moves; the count kept per slice instead of across slices; the count reset at slice entry whether or not the clock moved; a whole slice's instructions charged to a reading taken in the middle of it; the fake clock advancing only on HAL calls, so a compute loop on the virtual board is accused; `executed` not called before the read at check point 3 or before the program's own `time.now_ms`; the TCP server on the host's wall clock with a board's peak; the `min` on the slice's quantum removed, so the faulting instruction depends on `slice_instructions`; the tick left out of the limit |
| L24 | `since()` taken from the block-granular `counter` while `stuck_count_at` holds `exact()`, so a slice that ends inside a sleep faults at the next entry; the instruction test made while an owed sleep is incomplete; `stuck_count_at` left at 0, or at the previous run's value, when a run starts; `read_clock()` passing the block-granular counter, so a `time.now_ms` in the middle of a block reads the time of the block's start; a HAL sleep reading `now_ms` directly; `since()` computed from the saturating report count; `executed` given the report count; the counted clock taking the counter as a total instead of a wrapping difference; `executed` not called before the program's `time.now_ms` or before the read that ends a run; a second path to `now_ms` beside `read_clock()`; `executed` with a default body, so a fake that forgets it compiles |
| VM stack guard | The handler's one-shot flag removed, so a faulting `fault_stop` is called again; the watchdog refreshed inside the halt, so a halted board never resets; the watchdog refreshed before the canary check; the watchdog period below the longest `poll`, so a healthy board resets; the period computed from `end_timeout_ms` alone, so a slow `STOP` resets the board; no refresh at the end of setup, so a slow boot resets in a loop; the program's `watchdog.configure` reaching the image's timer; the canary not checked after `poll`; checked only when a run ended; one canary word instead of both; `fault_stop` not called before the halt; the board serving another frame after a damaged canary. Each must make the virtual board's deep-recursion test fail |
| L18 | The write deadline removed; `poll` returning before the slice on a read error; no delimiter after a partial write |
| L19 | The idle `max_chunk_bytes` stated while a run exists |

### 4.5 Per-port qualification on hardware (BVM14)

On each of the ESP32 DevKit V1, the Raspberry Pi Pico and the Arduino Uno R4
WiFi (SerialUSB and UART servers), and the TCP server on a host. Full runs
only, 30 trials per cell, median, interquartile range, minimum and maximum,
everything the board sent kept (BVM20's rules).

| Check | Pass |
| --- | --- |
| Upload at the smallest module, 248, 249, half and all of `max_program_bytes` | Each loads and runs; the CRC the board reports equals the host's |
| Upload one byte over | `ProgramTooLarge`; the previous program still runs |
| Replace while a background blink runs | The LED keeps blinking through the chunks, on a logic analyser or the board's own timestamps, and changes pattern at the commit |
| Cable pulled mid-upload, re-plugged | The old program is still loaded and runs |
| Cable pulled during a background run for 60 s | The program advances the whole time (pin trace): reads erroring does not stop it |
| Host stops reading for 10 s during a background run | The program advances; `dropped_responses` rises; no reset |
| `STOP` during: a pin loop, a 60 s sleep, a loop of the slowest waiting call the board offers | Response within the port's `stop_latency_ms`; every pin the program drove is undriven afterwards (BVM22's safe state) |
| **`rx_buffer_bytes` and `rx_overflow`** | The host sends `rx_buffer_bytes` bytes during a waiting call longer than their transmission: all are served. One byte more: lost on a `Drops` port, delayed on a `Blocks` port. The measured figure is at least the constant. **A port states `Blocks` only if** 4 · `rx_buffer_bytes`, and 16,384 bytes, sent while the board does not read for 3 s all arrive, on the transport the image ships with; otherwise it is `Drops` at the largest size that survived 30 of 30 tries. **Where `2 · frame(run_time_max_chunk_bytes + 8)` equals `rx_buffer_bytes`** (the Uno R4: two 256-byte frames in 512 bytes, no margin at all): two chunk frames of exactly that size sent back to back so that both arrive during one slice (the run inside its longest waiting call or a worst-case slice) are both served, 30 of 30, and one byte more in the second loses it. If that fails the port's run-time chunk size is lowered until it passes |
| Board reset during a foreground run | The host reports `BoardReset` and does not run the program again |
| Boot nonce over 1,000 resets (power, pin and software resets) | No two consecutive boots give the same value; the port's stated source is the one in use |
| Sleep accuracy, 1 ms to 60 s | Within the bound of L7, measured on a pin |
| Slice turn and clock read, cycles | Recorded; `slice_instructions` is set from them (W0 baseline below) |
| Instructions per second of the fastest program (straight-line `Nop` laps of 100, 1,000 and the longest that fits, and any instruction W13 finds cheaper than `Nop`); the board's clock against the host's | `peak_instructions_per_second` is at least the largest rate seen in any trial; if it is not, the constant is raised before the port is qualified. The deadline allowance is set from the clock comparison. Measured again whenever the dispatch loop changes |
| A stopped clock, on ports whose clock source can be halted from a test build | A pin loop and a loop of `sleep_ms(1)` both end with `ClockStuck` within the times of 2.2, pins undriven afterwards; with the clock running, 10 minutes of straight-line `Nop` laps never fault |
| **Stack high-water**, by painting every stack the VM's paths can run on before the first frame and reading it after the whole of this table has run (largest upload and commit, a fault that releases every feature the port has, `STOP`, the deepest waiting call, interrupts enabled throughout). On the Uno R4: the VM's own stack of `vm_stack_bytes` **and** the 1 KB main stack | Every painted stack: the painted high-water **plus the computed interrupt allowance** (on a VM stack entered through the process stack pointer, one 104-byte frame; on the stack that carries the handlers, each priority level's largest handler frame and a 104-byte frame for the level it preempts) is at most 75% of the stack, and the canary is intact. On the Uno R4, at most 3,072 of 4,096. A stack that was not painted, a figure the image does not report, or a path of this table that was not run before the reading, is a failure, not a pass. `vm_stack_bytes` may be lowered only to a size at which this row still passes |
| A pin loop that ends at its instruction budget, and one that ends at its time budget, each run 64 times in a row without `RESET_VM` | Every run starts and ends the same way; `handles` is 0 after each; the pin is undriven between runs (W0 saw the 17th fail on the base without BVM22 step 1) |
| **VM stack overflow**, on a port with `vm_stack_bytes > 0`, with test images whose HAL has (a) a deliberately deep recursion of small frames and (b) one function with a frame larger than any real one (2 KB) called near the bottom of the stack | (a) and (b) both: the fault is taken at the first access outside the stack; the handler runs on the main stack; `fault_stop` runs; every pin is in its safe state; the board halts and serves nothing; a marker placed in the statics nearest the stack is unchanged; the core does not lock up (the halt is the handler's, shown by its marker). (c) With the protection off in a third image: the canary check after that `poll` calls `fault_stop` and halts. (d) With a `fault_stop` that faults, in two test images: (d1) the overflow taken by the memory-management handler, where the second fault escalates to the hard fault handler, which finds the flag set and halts without calling `fault_stop` again; (d2) the overflow arranged to arrive as a hard fault (interrupts masked at the overflow), where the fault inside `fault_stop` locks the core up. **In both, recovery is through the watchdog**: the board resets within the watchdog's period with no host action, the reset cause read at boot is the independent watchdog, every pin the program drove measures undriven from the reset onward (before and after the bootloader), and the board then answers `HELLO` with a new boot nonce. (e) A `poll` of the longest legitimate duration does **not** trip the watchdog, 30 of 30 each: the largest `PROGRAM_END`; the longest waiting call; a `STOP` whose `release_all` runs against a dead socket or a hung bus where the port has one, with the host not reading so that both writes run to `write_deadline_ms`. The longest measured `poll` is at most half of `image_watchdog_ms`. (f) **Boot**: 30 cold boots, 30 pin resets and 30 watchdog resets each reach `HELLO` without a further reset, the reset cause is never the watchdog except where the test caused it, and the longest time from reset to the first refresh is at most half the period. (g) A program in an endless loop with no budget in the background: the board is **not** reset; it answers `PING` throughout and `STOP` ends the run. Recorded: that the memory-management and bus fault handlers are enabled and their priority; that `fault_stop` contains no wait and no interrupt dependency, from its disassembly. Each 10 of 10. Also recorded: where the linker placed the stack; the guard's size against the largest frame in the stack-usage output, if a guard is used; `_sbrk` allocating under `poll`; the process-stack monitor's state; the trampoline's disassembly showing no prologue; the main stack pointer inside the main stack at every sample |
| Longest gap between housekeeping rounds, including a `PROGRAM_END` of `max_program_bytes` | Inside the port's watchdog period and USB service need |
| Lap-time distribution of `toggle` (jitter), and `toggle` / `mix` medians, before and after | Recorded under BVM20; no threshold is set here |
| `STORE_PROGRAM` on ports that have it | Completes within `store_timeout_ms`; the host does not lose the device |
| Static RAM and flash, before and after, of every image | Recorded |
| Uno R4, each image: heap high-water after this whole table | `static RAM + 1,024 + heap high-water + 1,024 <= 32,768` ([1.4](#14-atomic-replace-and-its-ram)); not reported is a failure |

`stop_latency_ms`, `end_timeout_ms` and `store_timeout_ms` become
`Qualified` in a port's `PORT_LIMITS` only here: the measured maxima with a
stated margin, naming the record. Until then they are `Provisional`
([1.1](#11-sizes-and-one-place-they-are-stated)), the port is unqualified
and its release image does not build. A missing measurement is not a pass.

### W0 baseline, measured 2026-12-28

One ESP32 DevKit V1, one Raspberry Pi Pico and one Arduino Uno R4 WiFi,
running the BVM20 bench's images built from commit `c2c857daab` (the only live
firmware that runs on them; the port firmware crates are libraries with
injected transports). Timings on the board are by its cycle counter; host
times are the host's clock. Raw logs and `summary.md` are kept outside the
repository (`bvm27-w0-c2c857daab`). The turn, instruction-rate and clock
figures are in [2.5](#25-cost-and-bounds) and [2.6](#26-budgets), the receive
figures in [1.1](#11-sizes-and-one-place-they-are-stated).

| Median of 30 (IQR shown where wide) | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| Upload, 12-byte module | 4.3 ms (IQR 4.2 to 9.5) | 0.8 ms | 13.1 ms |
| Upload, 128 bytes | 8.8 ms (IQR 8.8 to 15.1) | 1.8 ms | 35.3 ms |
| Upload, 248 bytes (the largest today) | 13.1 ms (IQR 13.0 to 16.4) | 2.9 ms | 58.0 ms |
| Upload, 249 bytes | refused, "response too large for the board" | the same | the same |
| `PING` round trip | 1.3 ms | 0.2 ms | 2.3 ms |
| Transmit rate, 4,096 bytes, bytes/s | 89,244 | 885,622 | 11,176 |
| Board clock against host, 3 runs of 10 s | -3 ppm | -47 ppm | +1,232 ppm |
| Static RAM of the live image, bytes | 41,180 | 29,260 | 22,852 |
| Flash of the live image, bytes | 344,953 | 58,256 | 99,664 |
| Static RAM with 271/265 buffers | 39,932 | 28,012 | 21,604 |
| Stack used after a largest upload, runs, a background run and `STOP` | 1,904 of 8,192 (loop task) | 1,256 of 232,860 (main) | **1,548 of 2,048** (the bench's own stack) |

Uploads longer than 248 bytes do not work today (#24181), so chunked upload
time is not measured. The clock differences are well inside the 2% of
[2.8](#28-host-timeouts).

What this changes or contradicts:

- **The Uno R4's 1 KB main stack is too small.** The VM's paths used 1,548
  bytes (frames of the bench core and interrupts included). **Decision: the
  Uno R4 live image runs the VM on its own statically allocated stack**,
  of `vm_stack_bytes` = **4,096**.

  **The VM runs in thread mode on the process stack pointer; the main stack
  pointer never leaves the main stack.** The bench moves the main stack
  pointer itself into its array. That is not good enough for an image that
  must fail safely: exceptions are then stacked and handled on the very
  stack that has overflowed, the fault taken for the overflow cannot stack
  its own frame, the core escalates and can lock up, and the pins stay as
  the program left them. So instead:

  - the trampoline points the process stack pointer at the top of the VM
    stack, selects it for thread mode, calls `endpoint.poll`, and selects
    the main stack pointer again on return. Thread mode stays privileged;
  - every handler runs on the main stack, whatever state the VM stack is
    in. When an interrupt or fault preempts the VM, the core pushes one
    exception frame onto the VM stack and then switches; if that push itself
    runs off the stack, the resulting fault is still handled on the main
    stack;
  - so the fault handler needs no stack surgery, and the question of the
    main stack pointer's monitor does not arise: that pointer never moves.

  What W7 must establish before the switch is relied on, each recorded with
  its evidence, none assumed:

  - **The switch is a naked trampoline**: a function with no
    compiler-generated prologue or epilogue (assembly, or `naked`), because
    the active stack pointer changes in the middle of it.
  - **Nothing else in the core uses the process stack pointer** (no RTOS
    task switch in this image), and the core's startup leaves thread mode
    privileged.
  - **`_sbrk` does not compare the heap's end with the stack pointer.**
    Many newlib ports refuse to grow the heap past the current stack
    pointer. In thread mode that is now a pointer into a static array below
    the heap, and the test would make every `malloc` under `poll` fail. If
    the core's `_sbrk` does this, the image supplies one bounded by the
    linker's heap limit instead, or shows that nothing under `poll`
    allocates.
  - **The RA4M1's process-stack monitor**, if the core enables it, is set to
    the VM stack's range (it is then one more guard); if the core leaves it
    off, that is recorded. The main-stack monitor is untouched.
  - **Interrupt nesting is computed, not only observed.** Painting sees the
    nesting that happened to occur. An exception frame is up to 104 bytes
    with the floating-point context on this core.

    ```text
    VM stack:    painted high-water of the VM's paths + 104
                 (one frame: the first interrupt to preempt the VM; everything
                  nested above it is on the main stack)
    main stack:  painted high-water of what runs on it outside the VM
                 + sum over the priority levels the image uses of
                   (that level's largest handler frame + 104 for the level it preempts)
    ```

    The levels are read from the image's vector table and the handler
    frames from the compiler's stack-usage output. The main stack is 1 KB,
    it now carries every handler, and W0 saw 232 bytes of it used while the
    VM and the interrupts that preempted it were on the other stack; whether 1 KB is enough for the computed
    sum is a W7 result, and if it is not the main stack grows and the RAM
    table of 1.4 changes with it.

  **Overflow is caught, not only measured.**

  - **The VM stack is the lowest thing in RAM**, if the core's linker script
    can be made to put it there. A stack grows down, so an overflow of any
    size, one deep frame included, then leaves RAM and faults at the first
    access, with no guard to jump over and nothing below to corrupt. This
    is the preferred arrangement and W7 tries it first.
  - **Otherwise, a no-access memory-protection region directly below the
    stack, at least as large as the largest single frame** on any path the
    VM stack can carry, taken from the compiler's stack-usage output and
    rounded up to the region sizes the unit allows. A fixed 32 bytes is not
    a guard: a function whose frame is larger steps over it and writes into
    the statics beyond without touching it. This is fail-closed: a build in
    which any function reachable under `poll` has a dynamic or unknown
    frame (variable-length arrays, `alloca`, a missing stack-usage entry)
    does not get this arrangement accepted, and the port is not qualified.
  - **A canary** in either arrangement: two words of a fixed pattern at the
    stack's lowest addresses, checked by the trampoline after **every**
    `poll`. If either is damaged the image calls `fault_stop` and halts. It
    does not serve another frame.
  - **The fault handlers.** Three things are required together, because
    the one-shot flag below helps only if a second fault re-enters a
    handler, and on this core that is not automatic:

    - **The memory-management and bus fault handlers are enabled**, at a
      configurable priority. If they are left disabled, the overflow arrives
      as a hard fault directly; a fault inside a hard fault handler is not
      taken again, the core locks up, and no flag is ever consulted. With
      them enabled, the overflow is taken by the memory-management (or bus)
      handler, and a second fault inside that handler or inside
      `fault_stop` **escalates to the hard fault handler**, which is a
      re-entry the flag can see.
    - **The handler** runs on the main stack, tests a one-shot flag, and if
      it is clear sets it, calls the port's `fault_stop`, and halts with
      interrupts off. It never returns to the VM. **Entered with the flag
      already set**, it halts at once and calls nothing. The hard fault
      handler is the same code.
    - **`fault_stop` needs no interrupts and does not wait.** On this port
      it is plain register writes that put every pin the VM can drive into
      its safe state: no bus transaction, no delay, no loop on a status bit
      that an interrupt would set, no allocation. It may be entered with
      interrupts masked and from any fault handler. (A `fault_stop` that
      waited for an interrupt would hang there, since the handler it runs
      in outranks it.)

    What remains is stated, not hidden. A fault taken while interrupts are
    masked goes straight to the hard fault handler; so does anything when
    the two handlers cannot be enabled. If `fault_stop` then faults inside
    the hard fault handler, **the core locks up, and only a watchdog
    recovers it**. In the halted and locked-up states alike the pins may
    still be as the program left them.
  - **The independent watchdog runs on the Uno R4 live image.** The RA4M1's
    independent watchdog has its own clock and keeps counting when the core
    is locked up or halted with interrupts off. It is refreshed in exactly
    two places (below): once at the end of setup, and by the trampoline
    after a `poll` that returned with the canary intact. Nothing in a
    handler, in `fault_stop` or in the halt refreshes it. So every halt of this section, and a lock-up, ends in a
    watchdog reset.

    **Its period is at least twice the longest legitimate `poll`**, and
    that is the whole bound of [2.5](#25-cost-and-bounds), not only an
    upload's end: `PORT_LIMITS.image_watchdog_ms >= 2 · POLL_BOUND_MS`,
    where `POLL_BOUND_MS` is `max(end_timeout_ms, store_timeout_ms) +
    stop_latency_ms`. That covers a `STOP` whose `release_all` is slow on a
    dead socket or bus and the two writes of up to `write_deadline_ms` each,
    as well as the largest `PROGRAM_END` and the longest waiting call. It is
    a compile-time assertion on the `Timing` values, so a larger
    `end_timeout_ms` from W15, or any timing raised in W13, does not build
    until the watchdog is raised with it. From today's provisional values:
    `2 · (2,000 + 700)` = 5,400 ms. A period shorter than a legitimate
    `poll` would reset a healthy board, so the W13 row fails in that
    direction too.

    **What the watchdog is for, and what it is not for.** A program that is
    stuck in a loop but whose `poll` keeps returning keeps the watchdog fed,
    on purpose: that board is healthy, the host can still reach it, and
    `STOP` and the budgets are what end such a program. The watchdog covers
    the cases in which no request can be served at all: a `poll` that never
    returns, a halt, and a lock-up.

    **Boot is covered too.** If the watchdog starts from the option-setting
    memory it counts from reset, before the image's first `poll`: through
    the bootloader and through setup, which on this board includes bringing
    up the Wi-Fi module's bridge. So the watchdog is refreshed in exactly
    two places, not one: once at the end of setup, immediately before the
    loop is entered, and by the trampoline after each clean `poll`. And the
    period must also exceed the longest time from reset to that first
    refresh, measured in W13 over cold boots, pin resets and watchdog
    resets, with the same factor of two. If the bootloader alone can
    outlast every period the watchdog offers (waiting for an upload, for
    instance), the image cannot own this watchdog on this board, and that
    is the "cannot be started" outcome below: reported, not worked around.

    **This is not the program's watchdog.** BVM22's feature bit 13
    (`watchdog.configure`, `watchdog.kick`) lets a *program* arm a timer
    that resets the board if the program stops kicking it, and BVM22 has
    rules for it (an idle image keeps servicing it; no autorun after such a
    reset). The image's watchdog above is a different thing with a
    different owner, and the two must not share a timer: a program could
    otherwise lengthen, shorten or starve the timer the halt depends on.
    The RA4M1 has two watchdog timers. **The image owns the independent
    one. The program feature, if this port ever offers it, uses the
    ordinary watchdog timer** (the one clocked from the peripheral clock),
    never the independent one. Until a port implementation of bit 13 on
    that timer exists and is qualified against BVM22's watchdog rules, **the
    Uno R4 port does not advertise bit 13**, and a compile-time assertion
    refuses a port that has `image_watchdog_ms > 0` and advertises bit 13
    without naming a different timer for it. W7 checks whether the Uno R4
    descriptor sets bit 13 today and, if it does, which timer its HAL arms;
    if it is the independent one, the bit is cleared.

    After a watchdog reset the board must be safe without any code having
    run. The expectation is that a reset returns the RA4M1's port registers
    to their reset values, with the I/O pins as high-impedance inputs, so
    nothing the program drove stays driven. **That expectation was not
    checked against the hardware manual here, and W7 must confirm it**:

    - from the manual's table of pin states after reset, which pins are
      not plain inputs (debug and mode pins, any with a default pull), and
      that none of them is a pin the VM can drive, or what state it takes;
    - that a watchdog reset resets the port registers as a pin reset does,
      and is not a reset kind that preserves them;
    - what runs before the image after a reset on this board (the
      bootloader) and which pins it drives, measured;
    - **how the independent watchdog is started.** On this chip it may be
      startable only from the option-setting memory, which the board's
      bootloader may own. If the image cannot start it, that is reported
      and the port is **not qualified**: the fall-back (the ordinary
      watchdog, which depends on the main clock) is a weaker guarantee and
      needs a decision, not a silent substitution;
    - the time from reset to the image's first refresh, over cold boots,
      pin resets and watchdog resets, with the bootloader's own waits
      included, against the periods the watchdog offers;
    - which timer the port's `watchdog` feature (BVM22 bit 13) arms today,
      if the descriptor advertises it;
    - that the boot code reads the reset cause and reports a watchdog
      reset in its boot trace.

    The host sees such a reset as any other: the boot nonce changes and
    the next request is `NoSession`.
  - **What this does not police.** The memory-protection unit checks the
    processor's own accesses. A peripheral writing by DMA is not checked,
    so a DMA transfer aimed at the wrong address can still write anywhere,
    the guard region included. That is no worse than today, and BVM27 adds
    no DMA.

  A port with its own VM stack and **no** memory protection unit uses the
  canary alone, and its `PORT_LIMITS` documentation says that an overflow on
  it is detected after the `poll` that caused it, not prevented. No V1 port
  is in that position. Ports with `vm_stack_bytes = 0` rely on what their
  platform gives the stack the VM runs on, and state it: W13 records the
  ESP32's task-stack overflow check and the Pico's arrangement, and "none"
  is recorded as none.

  The endpoint sees this through one narrow injected check, `StackGuard`
  (`intact() -> bool`), which the trampoline's canary implements. On the
  virtual board the fake HAL offers a test-only call that recurses to a
  given depth against a modelled stack of `vm_stack_bytes`; past the limit
  it damages the modelled canary, and the test asserts that `fault_stop`
  ran, that the board served nothing afterwards, and that a fresh board
  works. The virtual board also models the handler's one-shot flag and the
  watchdog: a `fault_stop` that itself faults halts the board without a
  second call, and a halted board is reset by the modelled watchdog after
  its period on the fake clock, coming back with a new boot nonce and
  nothing driven.

  Why 4,096:

  - 1,548 was measured on today's engine. It does not include the slice
    nested under `poll`, a commit with packing, `release_all` over every
    feature after a fault, or BVM25's translation inside `PROGRAM_END`; none
    of those exists yet.
  - The bench's 2,048 leaves 500 bytes, 24%, for all of that. 4,096 puts
    the measured use at 38% and leaves room for it to double (3,096) with a
    quarter still free.
  - It costs 2,048 bytes more than the bench image, which the buffer
    reduction (1,248) and the remaining 8.9 KB cover ([1.4](#14-atomic-replace-and-its-ram)).

  It is a starting size, not a qualified one. Stack painting is a W13 row
  of the table above, with a 75% limit, and the row fails closed: no
  reading is no pass. The ESP32 and Pico live images did not report their
  stacks at all ("not reported" in the evidence); the figures in the table
  are their W0 images', so those two are **not measured** for the live
  image and fall under the same row.
- **On W0's base a foreground run that ends at its budget keeps the handles
  it opened**: a pin loop run 17 times without `RESET_VM` fails on the ESP32
  and Pico with "runtime rejected program" at its `gpio.open`. W0's images
  were built from `c2c857daab`, which does not have BVM22 step 1's change to
  how a run ends. The expected behaviour is in the `end_reason` table of
  [2.3](#23-the-last-run-record-and-run_status): everything is released.
  Step 1 has since landed and its host test asserts it for a foreground run
  (2.3); **no board has been measured with it**, so this stays a W13 row.
- **The Pico is `Drops`, not `Blocks`**, on the only transport measured
  ([1.1](#11-sizes-and-one-place-they-are-stated)); the Uno R4's two chunk
  sizes differ (248 and 237).
- **The instruction cap alone leaves a stopped clock unnoticed for 85 to
  126 s** in a loop that never sleeps. [2.2](#22-what-ends-a-slice) adds a test that
  needs no sleep.
- The earlier figures this replaces: `slice_instructions` 1,024 on every
  port (the ESP32's is 2,048), instruction caps of 18,000,000 and 3,600,000
  (125,000,000, 91,000,000 and 45,000,000), a UART report of "about 2 ms"
  (9.6 ms on the Uno R4), and static RAM of 40,972 / 24,024 / 22,728
  (41,180 / 29,260 / 22,852).

**Not measured.** Each of these is open, none is a pass, and no port is
qualified while one of its rows is open:

| Not measured | Measured in |
| --- | --- |
| Stop latency (`stop_latency_ms`), on any port; the value in `PORT_LIMITS` is provisional | W13; the engine exists from W6b |
| `end_timeout_ms`; provisional likewise | W13 for today's identity image; again in W15 with translation |
| `store_timeout_ms` | W13, on ports that serve `STORE_PROGRAM`; none of the three bench images does |
| The time of `release_all` (`R`) and of one housekeeping round (`H`) | W13 |
| The longest waiting call of each port (`W`) | W13 |
| Lap-time jitter under slicing | W13, under BVM20's rules |
| The real slice turn (W0's figure is a proxy) | W5 on the host and the simulator's cycle model; W13 on the boards |
| The Uno R4's SerialUSB server: static RAM and flash of its image, heap high-water, turn (with `tud_task_ext`), receive buffer and policy, write deadline, stack | W7 builds it on `endpoint.poll`; W13 measures it |
| The Uno R4's UART server of `board-vm-uno-r4-firmware`: the same | W7, W13 |
| Production ESP32 and Pico transports (anything but the bench's `Serial` and ring): `rx_buffer_bytes`, `rx_overflow`, `tx_bytes_per_second` | W13, per transport an image ships with |
| The ESP32 and Pico live images' stack high-water | W13 |
| The Uno R4 on a 4,096-byte VM stack, with the main stack beside it; its heap high-water | W7 builds it; W13 measures it |
| The Uno R4's interrupt priority levels in use and each level's largest handler frame; whether its 1 KB main stack carries every handler; whether its linker script can place the VM stack lowest in RAM; the largest frame under `poll`; whether the image can start the independent watchdog; the pin states after a watchdog reset and under the bootloader; the watchdog period against the full poll bound of 2.5 and against the time from reset to the first refresh; which timer BVM22 bit 13 arms on this port, if it is advertised | W7, from the vector table, the linker map and the compiler's stack-usage output; W13 checks the sums on hardware |
| The TCP server: turn and `write_deadline_ms` on the reference host (its clock and peak are the modelled board's, 1.8, so there is no host peak to measure) | W7 moves it onto `endpoint.poll`; W13 records it |
| Chunked upload: time per chunk, time of the largest module, `max_chunk_bytes` of 237 during a run on the Uno R4 | W13; uploads over 248 bytes do not work before W4 |
| A stopped clock on hardware | W13, where the port's clock source can be halted |
| The RA4M1's boot-nonce source | W1 |

## 5. What is deleted

| Deleted | Replaced by |
| --- | --- |
| The chunk echo and its response codec | The acknowledgement |
| `upload_program` sending one chunk | The splitter |
| `UploadState.received_len = max(end)` (chunks at any offset) | In-order chunks |
| `PROGRAM_BEGIN` calling `stop_and_reset` and zeroing `program_len` | The staging upload |
| The synchronous `handle_run` | The run engine |
| `poll_background`, `limit_background_budget`, `DEFAULT_BACKGROUND_INSTRUCTION_SLICE` | `endpoint.poll`, `slice_instructions`, `poll_interval_ms` |
| `serve_one`, `serve_available`, `read_byte`, the blocking default of `try_read_byte` | `endpoint.poll`; `try_read_byte` required |
| Write loops with no deadline (the Uno R4 CDC's `write_packet` spin) | `write_deadline_ms` |
| The hand-written loops of the Uno R4 UART server and the bench live loop | The same `endpoint.poll` |
| The TCP server's own foreground cap and background budget | `PORT_LIMITS` |
| `board-vm-loopback`'s dispatcher and limits; `sim://` without a board | The virtual board |
| The client's `OutputTooSmall` for long modules; the fixed 1 s wait on `RUN` | Sized buffers; computed deadlines |
| BVM04e: upload errors are fatal | Repeatable requests |
| The untyped `InvalidProgram` for a `RUN` of an id that is not loaded | `ProgramNotLoaded` |

## 6. Work breakdown

Each row is one pull request, in dependency order, stacked on
`claude/bvm22-step1` after its fix round. Tests are written first in each.

The run engine comes **before** the board's upload, because the upload's
rules name runs (`Busy`, a replaced run's release, chunk sizes while a run
exists) and would otherwise be written twice.

| # | Depends on | Content | Flips or adds |
| --- | --- | --- | --- |
| W0 | — | **Done 2026-12-28** ([4.5](#w0-baseline-measured-2026-12-28)). **Measurement first.** On the three boards: cycles of one slice turn (today's `poll_background` with budget 1 is the proxy) and of `now_ms`; instructions per second; upload wall time; static RAM and flash of each live image; main-stack high-water; what each transport really holds unread and what it does when full. `board-vm-port-tests` moves here unchanged | Baseline numbers; the constants of 2.5 and 2.6 chosen |
| W0b | W0 | **Specifications first.** BVM01, BVM03, BVM14 and BVM22 amended as in section 7, before any code. **Done** on `claude/bvm-spec-amend`, with BVM04 and BVM20; BVM04h and BVM09 remain (section 7) | — |
| W1 | W0b | `PortLimits` and `PORT_LIMITS` in each port crate (`clock_tick_ms` and `peak_instructions_per_second` with its `cpu_hz` and `measured_on` tags included, with the two derived constants; `DISPATCH_FORM` in `board-vm-runtime`); the compile-time assertions; firmware and the TCP server read them. **A per-boot `board_nonce` on every port** from its named source (the RA4M1's source is settled here), replacing the constants. No other behaviour change | L12 for firmware; compile-fail tests, including a port with no nonce source and a port whose peak was measured on another dispatch form, with another runtime feature set, or at another clock speed |
| W9a | W1, `claude/board-vm-transport-faults` (unmerged) | The fake wire (receive buffer, overflow policy, stalled writes, seeded faults), the shared **counted** fake clock (`executed(counter)` as a required method of the clock capability, each firmware clock with an explicit empty body; the `executed` call inside `read_clock()`, which W5 has already made the only path to `now_ms`, the program's `time.now_ms` and the end-of-run read included; `stop`, `stall`, `resume`), and the virtual board on **today's** device. The TCP server moves onto the counted clock here. Clocks that advance only on HAL calls are deleted from the board tests. Everything after this is tested on it | L4, L12 for the simulator |
| W2 | W0b | Protocol codecs, **in every codec in one pull request**: Rust `board-vm-protocol`, and the TypeScript, Go, C and C++, Java and C# codecs. New `PROGRAM_*` payloads, `RUN_STATUS`, `HELLO_ACK.session`, `RUN.session`, `STORE_PROGRAM` with `total_len` and `program_crc32`, the error codes (`StaleSession` included), `detail`; BVM09 frame rows. Every wire layout this specification changes is in this one pull request, so that an own-codec client keeps decoding and encoding from W2 on; the board gives the new fields their meaning later (W6c, and W3 for `STORE_PROGRAM`), sending 0 and accepting any value until then. The same pull request makes every client copy `HELLO_ACK.session` into its `RUN`s and fill `STORE_PROGRAM` from the module it uploaded, so no client starts being refused when the board begins to check. The chunk-echo codec is deleted everywhere at once, so no client is left unable to decode a board | Codec vectors in every language |
| W5 | W1; **sequenced with BVM25**, which edits the same dispatch loop (whichever lands second rebases; they are not built in parallel) | Runtime: slice limits, the clock test at check point 3, owed sleeps, the per-run stuck-clock accounting (requested sleep and executed instructions, on the wrapping counter) and `ClockStuck`; the dispatch-source hash test beside `DISPATCH_FORM` | L5 (on the counted clock, clock-reading programs included), L7, L23, L24; `budget_horizon.rs` against sliced runs |
| W6a | W2, W5, W9a | Transport contract: `try_read_byte` required, bounded `write_all`, `dropped_responses`; `endpoint.poll` with "a slice in every poll", still driving the old background run. Deletes `serve_one`, `serve_available`, `poll_background` | L18 |
| W6b | W6a | The run engine: run state with the waiting request, foreground runs driven by the loop, control requests in flight, `Busy`, whole-run budgets, the caps and `BudgetNotAllowed`, the restated release rows. Deletes the synchronous run | L6, L8, L9, L10; the device-level #24182 flips |
| W6c | W6b | Board behaviour only; the fields are on the wire since W2. Session numbering from the boot nonce (with the exhaustive no-repeat check of 2.3), `NoSession`, `StaleSession` for a `RUN` naming another session; the last-run record, `RUN` repeated by request id, `RUN_STATUS`, `end_reason` | L16, L17, L20 |
| W7 | W6b | Every firmware loop is `endpoint.poll`: ESP32 and Pico firmware crates, both Uno R4 servers (with the CDC write deadline), the bench live loop, the TCP server. The Uno R4 images run `endpoint.poll` on the VM's own painted stack of `vm_stack_bytes` through a naked trampoline that runs the VM in thread mode on the process stack pointer, the main stack pointer staying on the main stack; the VM stack lowest in RAM, or else a guard region at least the largest frame in the stack-usage output (fail-closed on unknown frames); the canary check after every `poll` (`StackGuard`); the memory-management and bus fault handlers enabled, the handler with its one-shot flag, a `fault_stop` of plain register writes, and the independent watchdog refreshed only at the end of setup and after a clean `poll`, with `image_watchdog_ms` and its assertions; bit 13 not advertised while the image owns that timer; `_sbrk`, the process-stack monitor and the absence of other users of the process stack pointer checked as 4.5 lists; the interrupt allowance computed for both stacks, and the main stack resized if 1 KB does not carry every handler. Every live image reports its stack marks and, on the Uno R4, its heap high-water | The per-loop #24182 flips, on real loop bodies |
| W3 | W6b | Board upload: staging, arena with one slot, in-order chunks, `restart`, `max_chunk_bytes`, CRC at end, commit and packing, typed errors, `force`, `already_loaded`, the release at commit, `ProgramNotLoaded`, `STORE_PROGRAM` checking length and CRC, `UploadDiscardedByRun`, the flagged-module refusal at `PROGRAM_END` and in host `admit` | L2, L3, L13, L14, L15, L19, L21, L22; board half of the #24181 flips |
| W4 | W3 | Rust client upload: splitter, buffer sizing at `HELLO_ACK`, the recovery table of 1.6, policies, `UploadReport`; CLI and `board-vm-host` | L1; the rest of the #24181 flips |
| W8 | W6c | Rust client run control: `start_run`, `stop`, `wait_or_stop`, two outstanding ids, computed deadlines, the `RUN_STATUS` recovery of 2.8, `BoardReset`, `SessionLost`, `BoardUnresponsive`; CLI Ctrl-C | The client-level #24182 flips |
| W9b | W4, W8 | Loopback and `sim://<board>` rebuilt on the virtual board; the full fault matrix of 4.3; fault scripts recorded into BVM09; the `sim://` documentation | The `sim://` and loopback flips |
| W10 | W8, BVM22 step 3 | Feature bit 21 from `PORT_LIMITS.background_runs`, the build rule, the host check; `board-vm-session` (`stop`, `status`), AWK, Lua, Elixir, Ruby and Python through the shared Rust client | Session transcripts in BVM09 |
| W11a–e | W9b, BVM22 step 4 | Own-codec clients, one pull request each: TypeScript, Go, C and C++, Java, C#. Splitter, recovery table, deadlines, control requests in flight, against the BVM09 fault scripts | Per-client conformance |
| W12 | W5; BVM22 step 5 for the release half | Eject: the embedded runner on the slice engine with an injected `StopSource`; `native_c` option `stop_points` with quantised sleeps and `BVM_NATIVE_STOPPED`; the eject report line. Before step 5 it lands with the trace-prefix comparison only | L11 |
| W13 | W7, W9b | Hardware qualification of 4.5 on the three boards, including every row of its "Not measured" table; the qualified constants set from it; BVM20 re-measured; BVM20 and BVM14 results recorded | Qualification records |
| W14 | W3, owner approval of B1 (b) | Several slots: `program_slots > 1`, `PROGRAM_DROP`, run by id across slots; the commit's release row restated so that it does not end another slot's run (1.7). The upload state becomes one enum (`Empty`, `Uploading`, or `Validated { len, id }`, the last built only by `validate_program`), so that no slot can be run or stored unvalidated | L2 over several slots |
| W15 | W3, BVM25 | `arena_need`, translation inside `PROGRAM_END`, position-independent images, `A`, `max_program_bytes` and `atomic_replace_bytes` fixed per port, `end_timeout_ms` with translation. **The peak, for the new dispatch form** (1.7 item 9): a new `Dispatch` variant and a new source hash; `peak_instructions_per_second` re-measured or derived from BVM25's stated minimum cost, with all-`Nop` and fully fused modules in the program set, and the elided-instruction case answered; the two derived constants follow. **`slice_instructions` chosen again**: the turn is unchanged while a slice gets shorter, so at 3 to 4 times the instruction rate today's choice makes the turn 13 to 17% of a slice instead of 4 to 5% | L1 and L2 with the translator; L23, part (b) above all, against the translated engine; the turn share back under the 5% of 2.5 |

Between W2 and its own W11 item, an own-codec client can decode every frame
a board sends, names its session in `RUN` and states length and CRC in
`STORE_PROGRAM`, but still uploads one chunk and waits a fixed second; it is
correct for modules up to 248 bytes and fails with a typed board error above
that, as today.

#24181 closes with W4 for the Rust path and W11 for every client. #24182
closes with W8 for the Rust path, and is qualified by W13.

### Where BVM27 meets BVM22 step 1

BVM22 step 1 has landed on this document's base. Each row was checked
against that code (`board-vm-device` and `board-vm-runtime` at
`4a7b0ff99d`):

| BVM22 step 1 does | BVM27 |
| --- | --- |
| A failed release with no host calls the port's `fault_stop` hook (`BoardHal::fault_stop`, `Runtime::fault_stop_and_abandon`) | The embedded runner does the same after a stop (section 3). On a live image a failed release on `STOP`, `HELLO` or a commit stays pending until a `STOP`, `RESET_VM` or reset-flagged `RUN` completes it, as BVM22 says for a live image |
| `BOOTLOADER_REBOOT` is a request the device serves, message type `0x16` | It is a control request: served during a foreground run, never `Busy` (2.4). `RUN_STATUS` therefore takes `0x17` and `PROGRAM_DROP` `0x18`; earlier revisions of this document gave them `0x16` and `0x17` |
| `HELLO` is answered whatever state a release is in | `HELLO` during a foreground run whose release fails is answered; the release stays pending (2.4) |
| A foreground run that ends at its budget releases everything; a background budget stop is a pause (`RunEnd { background, keep }`) | The foreground half is what 2.3 requires. The background half changes in W6b, with whole-run budgets: a background run gets a budget for the whole run, and reaching it ends and releases the run; only a slice that ends on its quantum is a pause |
| `PROGRAM_BEGIN` releases everything | Moves to the commit (1.9). BVM22's release table now carries both, each marked |
| The Uno R4's Qwiic bus and `Serial1` no longer lock the board | Their bound is what W13 measures as `W` |
| The device still has `serve_one`, `serve_available`, `poll_background`, a blocking `read_byte` and `DEFAULT_BACKGROUND_INSTRUCTION_SLICE = 1` | All deleted by W6a (2.1, section 5); W5 changes only the runtime and keeps the device's behaviour |

## 7. Amendments

These are made by W0b, before code. **W0b is done** for BVM01, BVM03,
BVM04, BVM14, BVM20 and BVM22, on `claude/bvm-spec-amend`, in one branch
with BVM26's DOC1 so that one author owns each file. The tables below are
the record of what was asked; the amended documents are the text.

Three things came out differently from the tables:

- **Message types.** `0x16` is `BOOTLOADER_REBOOT` in `board-vm-protocol`,
  so `RUN_STATUS` is `0x17` and `PROGRAM_DROP` is `0x18`.
- **The DNS retry calls.** BVM03 now records that this document makes only
  `time.sleep_ms` yield. The backoff sleeps inside
  `network.dns.exchange_udp_retry` and its fallback form are not split, so
  on a port that advertises them one call can hold a slice for up to
  65.535 s, and that is part of the port's `W`. The Uno R4 WiFi port can
  advertise DNS when its backend supports it, so this is not hypothetical.
  Making that backoff an owed sleep is an open item for W5; until it is
  done, a port that offers those calls cannot be qualified for a
  `stop_latency_ms` below that time.
- **Not on this base: BVM04h. Not amended: BVM09.** BVM04h lives on the
  session branches, so its amendment (sections 10 and 11 there: `status`,
  the foreground deadline, raw authority for every caller-supplied module)
  is on `claude/bvm-spec-amend-bvm04h`. BVM09's frame rows and fault scripts are generated
  from the codecs and land with W2 and W9b.

### BVM01

| Section | Change |
| --- | --- |
| Request ID | "At most one request may be in flight on boards that do not advertise `transport.pipelining`" becomes "at most one ordinary request", with the control-request rule of 2.4. The session accepts a response for either outstanding id and drops responses to ids it superseded |
| Message Types | `0x17 RUN_STATUS` (host to board) and its response; `0x18 PROGRAM_DROP` reserved for W14. `BOOTLOADER_REBOOT` (`0x16`), which the device serves today, is entered in the table |
| `ProgramBegin` | Gains `flags` (`discard_first`, `restart`, `force`). "The board allocates or clears a temporary upload buffer" becomes the staging rules of 1.3. The response is `program_id`, `state`, `next_offset`, `max_chunk_bytes`, not an echo |
| `ProgramChunk` | "A retransmit of identical bytes at the same offset" is narrowed to the last accepted chunk; chunks are in order. The response is the acknowledgement of 1.2 |
| `ProgramEnd` | The response carries `total_len` and the board's CRC. "Ready to run" becomes "committed: the program is now these bytes; until this response the previous program was intact" |
| `RunRequest` | Both budgets limit the whole run, with the value table of 2.6; `background_run` requires the feature bit; gains `session: u32` at the end (15 bytes); a `RUN` naming a session that is not current is refused with `StaleSession` before anything else; a repeated `RUN` with the same request id in the same session does not run again |
| `RunReport` | `budget_exceeded` covers the time budget, now enforced. A `STOP` report carries the stopped run's instruction count. A foreground `RUN` stopped by `STOP` is answered `stopped` |
| New: `RunStatus` | The payload of 2.3 |
| `StoreProgram` | Gains `total_len: u32` and `program_crc32: u32`; refused with `ProgramNotLoaded` unless the loaded program matches all three (Trust model) |
| Overview, Future Extensions | The trust model of BVM27: no request is authenticated; CRCs, ids and nonces are not security values; one host per session |
| `ErrorPayload` | `bytecode_offset` is renamed `detail`, same position and width |
| `HelloAck` | Gains `session: u32`, the number of the session this `HELLO` started, never 0 and not restarted at 1 by a reset. `board_nonce` must differ from one boot to the next. A `HELLO` starts a session; before the first one since boot the board answers `NoSession` to `RUN`, the `PROGRAM_*` requests and `STORE_PROGRAM` |
| Error Codes | Adds `0x0006 Busy`, `0x0007 NoSession`, `0x0008 StaleSession`, `0x0210`–`0x021A`, `0x0221 BudgetNotAllowed`. `PayloadTooLarge` is no longer used for a module that is too long |
| Flow Control | Rewritten: the assertions of 1.1; the host splits by `max_chunk_bytes`; "it may return `BoardBusy`" becomes `Busy` with the control requests excepted; "must still accept `STOP`, `PING`, and `READ_STATE`" becomes "serves every request during a background run" |
| Host operation response mapping (BVM04e) | The `PROGRAM_*` identity rows become the acknowledgement fields; "BEGIN, CHUNK, and END board errors are fatal" is replaced by 1.6; `RUN` is repeatable by request id; the recovery of 2.8 |

### BVM03

| Section | Change |
| --- | --- |
| Memory Model | The program buffer becomes the arena; the device holds the staging state, the slot table and the last-run record |
| Main Loop | The pseudo-code becomes `endpoint.poll` (2.1), a slice in every poll. "Boards without background execution … return `UnsupportedCapability` or `BoardBusy`" becomes: `UnsupportedCapability` when `background_runs` is false. `serve_available`, `serve_one` and the blocking default are removed. The transport contract covers writes |
| Instruction Budget, "Check points" | Check point 3 also ends a slice whose wall quantum has passed. Slice entry first continues an owed sleep, then tests a zero limit |
| "The wall-time bound" | The 65.535 s term becomes `poll_interval_ms`: a sleep yields, and a run that requests more than `2 · poll_interval_ms` of sleep, in sleeps of any length, or executes more than `STUCK_CLOCK_INSTRUCTIONS` instructions, while the clock does not move faults with `ClockStuck` |
| "What follows" | "Background slices" and "A budget of 1 is at most one lap" are replaced by 2.2. "Each slice starts with an independent budget" is kept for the runtime and gains: the device derives the limit from what is left of the run's budget. Determinism is restated for the run, with the HAL trace equal modulo sleep splitting |
| Handle Table, "When a program ends" | A device does not load a module flagged for persistent handles (1.9) |
| Public API | `run_slice` takes the two slice limits; the cursor carries the owed sleep; `StopSource` and `EmbeddedRunner` |
| Eject Packaging | Section 3 |
| Test Strategy | L5 to L8, L13 to L18 |

### BVM22

BVM22 owns the feature registry and the release table; these are requests to
it.

| Section | Change |
| --- | --- |
| The feature registry | Bits 21 `background_runs` (BVM27), 22 `held_resources` and 23 `link_loss_release` (BVM26). Bit 2 `pipelining`: its text gains "control requests during a run are not pipelining". Build rule: `stored_programs` with autorun requires `background_runs`. Bit 21 is generated from `PORT_LIMITS.background_runs` |
| Run-time faults and release, "When it runs" | The three rows of 2.4: the release `PROGRAM_BEGIN` performed moves to the commit at `PROGRAM_END` |
| Run entry state | "`PROGRAM_BEGIN` releases everything and empties the stack" becomes "a commit does"; a flagged module is refused at `PROGRAM_END` and by `admit` (1.9) |
| Host tables | Gain what a host needs from `PORT_LIMITS`: `max_program_bytes`, `atomic_replace_bytes`, the two caps, `stop_latency_ms`, `end_timeout_ms`, `store_timeout_ms` (each with whether it is qualified), `background_runs`, `run_time_max_chunk_bytes` (0 = no uploads during a run) |
| Properties | P2 and P10 gain uploads and commits in their alphabets (L13, L14). P9 is stated per slot (L2) |
| Section 4, native C | `stop_points`; release in the ejected function remains step 5 |
| Feature bit 13 `watchdog`, "The watchdog" | A port whose image owns a watchdog for its own halt (BVM27 4.5, `image_watchdog_ms > 0`) advertises bit 13 only with a different timer for the program's watchdog; the Uno R4 does not advertise it in V1 |

### Others

| Specification | Change |
| --- | --- |
| BVM04, BVM04h | `start_run` / `stop` / `wait` / `status`; upload policies and report; the `stop` and `status` session lines; error kinds for the new codes |
| BVM09 | Frame rows for the new payloads and codes; session transcripts; **fault scripts** for own-codec clients |
| BVM14 | The qualification table of 4.5; the transport contract of 2.3, both directions |
| BVM18 | Nothing from this document. BVM26's DOC1 amends it on the same branch |
| BVM20 | The live mode's call region now includes slice turns; results before and after are reported separately; jitter is reported beside the median |
| BVM26 | Review B1: an upload no longer releases at `PROGRAM_BEGIN`, but a commit releases everything, so host-held outputs across a change of program remain B1 (a), gated on the owner's decision and on `link_loss_release`; when granted it changes one row of 1.9. `already_loaded` gives "upload once, run again with keep" without it. Reset detection (review question 4) is `NoSession` and the per-boot nonce of 2.3. `deploy` (review M5) maps to a background run, `RUN_STATUS` and `STOP`; a typed `Busy`; B1 (b) is W14 |

## 8. Owner questions

Each states the proposal the design is written to. A different answer
changes the section named.

1. **Arena size** (1.4). Propose `A = 2 · arena_need(8,192)` on the ESP32
   and Pico (+8,192 bytes of static RAM each with today's identity), so any
   module is replaced atomically, and one arena on the Uno R4, which then
   needs `discard_first` whenever two programs do not fit. The figure is
   fixed only after BVM25 defines `arena_need`.
2. **Default replace policy** (1.4). Propose `AtomicOrDiscard` for
   interactive sessions, with the report saying which happened, and `Atomic`
   for any flow that stores.
3. **Foreground caps** (2.6). Propose 10 s on every port and an instruction
   cap per port of twice what the board can execute in that time.
4. **Where the upload's release happens** (1.9). Propose: at the commit,
   not at `PROGRAM_BEGIN`, so that a failed or abandoned upload disturbs
   nothing and a successful replace still releases everything. Keeping
   outputs driven across a commit is not proposed here: that is exactly
   BVM26 B1 (a), with its link-loss precondition, and is the owner's
   decision in BVM26.
5. **Several program slots** (B1 (b), 1.7). Designed as W14; needs the
   approval the BVM26 review asked for.
6. **Is a foreground run only a dead-man timer?** A foreground run ends when
   its host goes away (its time budget, or the next `HELLO`). A background
   run does not: it keeps driving its outputs with no host for as long as it
   likes. If a product needs "outputs go safe when the link is lost", is
   that `link_loss_release` (BVM26, bit 23) applied to background runs, or
   should a background run be required to carry a time budget unless the
   host opts out? Proposed: the former; BVM27 adds nothing.
7. **Does a new session learn that a background run exists?** Proposed: the
   host sends `RUN_STATUS` after every `HELLO`; no field is added to
   `HELLO_ACK`.
8. **A recovery input for ejected products** (section 3). The injected stop
   source is enough for a stop. Whether a board must name a recovery input
   (a button held at boot) is a question for the first port that autoruns a
   stored program.
9. **Authenticated uploads** (Trust model). Out of scope for V1. Later:
   signed modules, or a pairing secret established out of band? Needed
   before any wireless transport ships.

## Later

- Events: an unsolicited report when a background run ends, instead of
  polling `RUN_STATUS`.
- Waiting calls other than sleep that yield (a bus transfer with a deadline,
  a socket read), which would shrink `W`.
- A larger `max_frame_payload` on boards with RAM for it, for faster
  uploads.
- Resuming an upload across sessions.
- An `end_reason` in `RunReport` itself.
