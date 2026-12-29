# BVM04h — Board VM session protocol (the path with no C interface)

**Status:** normative for `board-vm-session` version 1, the Lua client
`coding_adventures.board_vm_session` and the AWK client
(`code/packages/awk/board_vm_session`).
**Amended, ahead of code,** for BVM26 (device abstractions; its item DOC1)
and BVM27 (live control; its W0b): sections 10 and 11. Until BVM26's item
F3 and BVM27's W10 land, the program implements sections 1 to 9 as they
stand; where 10 or 11 changes one of them it says so.

## 1. Why this exists

BVM04 puts the reusable host logic in Rust and lets each language bind to it.
Binding needs a C interface (Ruby extension, Python extension, Node-API, FFI).
Some languages have none, or the user cannot compile one. Almost every language
can still start a program and talk to it over pipes.

So Board VM is also compiled into a small program, `board-vm-session`, whose
only job is to turn lines of text into Board VM protocol exchanges:

```text
  your language                 board-vm-session (Rust)              board
  +-----------+   one request   +----------------------+   BVM01    +-------+
  | client    | --------------> | parse, assemble,     | ---------> | VM    |
  | (pure Lua)|     line        | validate, BoardVm-   |  frames    |       |
  |           | <-------------- | Client               | <--------- |       |
  +-----------+   one response  +----------------------+            +-------+
                      line
```

The `board-vm-session` **library** holds the session, its transports'
reconnection and `sim://`; the **program** of the same name is built from the
`board-vm-session-bin` package, which opens hardware through `board-vm-cli`
(`cargo build -p board-vm-session-bin`). The library does not
depend on the command line, so an SDK that links it does not either (#24260).

There is still exactly one VM (`board-vm-runtime`), one bytecode format
(BVM02) and one wire protocol (BVM01). A client of this protocol implements
none of them.

## 2. Invocation

```text
board-vm-session [--endpoint <ep> | --port <path>] [--board <id>]
                 [--baud <n>] [--timeout-ms <n>] [--console-prefix <text>]
```

Endpoints are the ones `board-vm` accepts (`serial://`, `tcp://`,
`ble://`, Bluetooth classic) plus `sim://`, an in-process virtual board
(BVM26 section 6): the firmware's dispatcher and HAL adapters over fake
peripherals. It is private to this process and has one client.

| Endpoint | Board |
|---|---|
| `sim://` | the `esp32` profile |
| `sim://<profile>` | `uno-r4-wifi`, `esp32`, `pico` or `pico-w` |
| `sim://<scenario text>` | what the text describes; it starts `board <profile>` |

There is no file form. The `connection` field names the profile and says
`mirrors a firmware` or `unqualified profile`. `--timeout-ms` is 1..=600000 (default:
the serial transport's default, 1000). It is the longest silence allowed from
the board; on serial and TCP a whole request is bounded too (2.2).

### 2.1 Boards that print on the same wire

Some firmware (the BVM20 bench's live build) writes text chunks, each ended by
a `00` byte like a frame, between protocol frames. `--console-prefix <text>`
(1..=32 printable ASCII characters) names them: any `00`-terminated chunk that
*contains* the text is discarded before frame decoding. "Contains", because
boot-ROM noise has no terminator and arrives glued to the first chunk. It is
accepted only with `--port`. Bounds: a chunk longer than 65536 bytes, or more
than 16 discarded chunks without a frame between them, is a transport error.
An empty chunk (a lone `00`) is discarded the same way and counts toward the
same bound; it is never a frame.
With this option the port is opened 8N1 with DTR asserted, input cleared, and
a 2000 ms settle, and is then brought into step (2.2).

### 2.2 Getting in step, and closing quietly

A serial port that has just been opened may deliver bytes that answer nothing
this session asked: answers to an aborted session's requests, the tail of a
console chunk, the board's complaint about half a frame left in its decoder,
or bytes the board never sent at all. The last was measured on macOS with a
CP210x adapter (ESP32 DevKit V1): closing the port while bytes are arriving
leaves the driver returning old input (zeros and copies of the last bytes
received) on the next open, faster than the line rate, until new bytes
arrive; `tcflush` and reopening do not clear it.

On every serial port, with or without `--console-prefix` (`--port`, a
detected port, or a `serial://` endpoint), the session therefore does two
things. Without the option the port is opened as `board-vm` opens it (the
board's open plan and settle time) and no chunk is treated as console text.
TCP gets neither: a new connection carries nothing from an old one.

Every Rust front end does this: the session, and the `board-vm` command line's
`smoke`, `repl` and bootloader-reboot commands (`board-vm-serial`'s `sync`
module is the one implementation).

**Start-up.** Before the HELLO of section 3, in rounds:

1. Write `00`, then a HELLO whose `host_nonce` is new (request ids
   `0xB000`..). The `00` ends any half frame in the board's decoder.
2. Read chunks until the round ends. A chunk is the answer only if it is an
   intact HELLO_ACK echoing the nonce of *any* HELLO sent in this start-up;
   everything else is discarded and counted.
3. On an answer, discard until the line has been silent for 50 ms. If it is
   still delivering bytes after 200 ms, start another round.

The first round waits 250 ms and each later one twice as long; the eighth and
last waits until `--timeout-ms` has passed since the start. `--timeout-ms`
bounds the wait for a first answer. Once a HELLO has been answered the
remaining rounds (250 ms each) are used whatever the timeout, so a noisy line
adds at most 8 x 450 ms. On failure the `err session kind=connect` message
(up to 480 characters, the explanation first and the port last) says which
case it was: nothing received; bytes received but no answer (with
the byte count and the number of intact stale frames); or answered but never
quiet. When more bytes arrived than the baud rate can carry, the message says
the host's serial driver is replaying old input.

A board answers the leading `00` with an "invalid frame" ERROR whose frame
request id is 0 and whose payload's request id is `0xFFFF`. That answer is among the discarded frames on every start.

**Close.** The port is closed only after the line has been silent for 50 ms,
waiting at most 1000 ms. This applies to `quit`, end of input, a failed
start, and a connection dropped under 7.1. A session that is killed cannot
do it; the next start-up recovers.

**One exchange is bounded in time.** The port's read timeout is per byte, so
the byte and chunk bounds of 2.1 alone let a board that sends one byte inside
every timeout, or floods console text, hold a request far beyond
`--timeout-ms`; the frame reader alone gives up only when its 1024-byte
buffer is full, 1024 timeouts later. On every serial port and every TCP
connection, with or without `--console-prefix`, from the moment a request
frame is written its answer must be complete within

```text
exchange limit = --timeout-ms + 655,360,000 / baud  ms
                 (silence allowed    (one 65,536-byte console chunk
                  before an answer)   at 10 bits a byte)

1000 ms at 921600 baud: 1711 ms        1000 ms at 115200 baud: 6689 ms
```

checked before every byte read. Past it the exchange fails as a `transport`
error (a timeout) and 7.1 applies. A read already waiting can overrun by one
`--timeout-ms`, and the quiet close adds at most 1000 ms. A foreground run
that stays silent for up to `--timeout-ms` and a full trace chunk in front of
the next answer both fit; a run that needs longer needs a larger
`--timeout-ms`, as before. **Section 10 changes this for a foreground
`run`:** its limit is BVM27's deadline for the budget that was sent plus
the same console-chunk term, and passing it starts a recovery on the open
connection instead of 7.1. For TCP the same formula is used with `--baud`
(default 115200). Bluetooth endpoints exchange whole frames through the
operating system and are not covered by this bound.

### 2.3 The same rules inside a native extension

A language that *can* bind to Rust does not need the program or its line
protocol, but it needs everything in 2.1 and 2.2. So those rules are a public
part of the `board-vm-session` library (`board_vm_session::link`), and the
Ruby and Python SDKs call it from their native extensions. There is one
implementation; neither SDK has its own start-up, console filter, deadline or
quiet close.

```text
 Ruby / Python SDK     builds request frames, decodes response frames
   | wire frame (COBS + 00)            ^ wire frame
   v                                   |
 board_vm_session::link::WireLink     request-id check, drop on failure
   v
 sync + console filter + deadline + quiet close     (2.1, 2.2; board-vm-serial)
   v
 serial port (opened by board-vm-serial, whose I/O is bounded)
```

- `exchange(wire, timeout)` takes one request frame as the SDK built it and
  returns one response frame. `timeout` has the meaning of `--timeout-ms` for
  that exchange; the whole exchange is bounded by the formula of 2.2.
- A request's send (write, then drain) is inside that bound: the two share one
  budget of `timeout`, whatever a board that has stopped reading does. A send
  that fails discards the queued output, so the close that follows does not
  wait for it.
- A response whose request id is not the request's is refused, except the
  board's "invalid frame" ERROR (outer request id 0, `0xFFFF` in its
  payload), which is the answer to a request it could not decode.
- Any failure closes the port (quietly). The next exchange opens it again and
  gets in step again; nothing is retried. A failure that used up the whole
  timeout is reported with the words
  `timed out waiting for Board VM response`, which the SDKs recognise.
- `ping(timeout)` sends a PING. A board that prints a trace after a RUN report
  answers it only once the trace is out, so the trace is received, and
  dropped, inside the caller's measurement.
- The extensions release the interpreter's global lock while they wait for
  the board, so other threads run.
- `close` is the quiet close. A link the garbage collector frees without it is
  closed at once (`WireLink::close_now`): a collector holds the global lock and
  must not wait on a line. The next open's synchronisation copes with that.
- An extension must not raise into its language while it owns native memory
  that the raise would jump over.
- `assemble(words, max_stack)` turns the assembly words of the `upload .. asm`
  request into a module. `max_stack` may declare more stack than the program
  needs (never less), so a program built in Ruby or Python can be
  byte-identical to one built with `board-vm-asm`.
- `pseudo_terminal` (default off) opens the port without setting a line rate,
  so tests can put a fake board on the other side of a pseudo-terminal.

## 3. Line discipline

1. One request per line on standard input. A line ends with `\n`; a preceding
   `\r` is ignored. The final line may lack `\n`.
2. **Exactly one** response line per request line on standard output, flushed
   immediately. A blank line is a request and gets an error response.
3. Nothing else is ever written to standard output. Diagnostics go to standard
   error.
4. On start, after a successful HELLO, one unsolicited line is printed:
   `ok session version=1 connection=.. board=.. runtime=.. max_frame_payload=..`.
   If the arguments are wrong, the transport cannot be opened or HELLO fails,
   one `err session kind=.. message=..` line is printed and the process exits
   non-zero (2 for bad arguments, 1 otherwise).
5. End of input ends the session with exit status 0. So does `quit`.

A client therefore reads one line at start, then one line per line it writes.

## 4. Requests

Words are separated by one or more spaces or tabs.

| Request | Meaning |
|---|---|
| `hello` | HELLO again |
| `caps` | query the board descriptor |
| `upload <program_id> hex <hexbytes>` | upload a complete BVM1 module |
| `upload <program_id> asm <word> ...` | assemble, validate, upload |
| `run <program_id> <instruction_budget> [foreground]` | reset the VM and run; see below |
| `clock` | read the session's monotonic clock; does not touch the board |
| `stop` | stop and reset |
| `ping` | liveness check |
| `reset` | RESET_VM |
| `quit` | end the session |

Without `foreground`, `run` sends the BACKGROUND_RUN flag. A real device then
executes one slice, up to the program's first backward jump or first sleep
(BVM22), before answering `running`, and continues only if its firmware polls
the background run. `sim://` answers the same way. Its main loop then turns
four slices before each later request, so a run goes on until it halts or is
stopped, whatever its budget, and each reply carries the pin events of its own
exchange. With `foreground` the flag is
not sent: the device executes up to the whole budget and answers when done,
with `halted`, `faulted` or `budget_exceeded`. A foreground run must finish
within `--timeout-ms`.

### 4.1 Assembly words

Words are lowercase op names; an operand follows one `:`. Numbers are decimal
(`push_i16` accepts a leading `-`).

| Words | Operand |
|---|---|
| `halt nop dup drop swap over return_top push_false push_true` | none |
| `add_u32 sub_u32 mul_u32 and_u32 or_u32 xor_u32 shl_u32 shr_u32 eq_u32 lt_u32 nez_u32 bool_to_u32` | none |
| `push_u8 push_u16 push_u32 push_i16` | value of that type |
| `local_get local_set` | slot 0..=7 |
| `call` | capability name |
| `label jump jump_if_true jump_if_false` | label name, `[a-z0-9_]{1,32}` |

A capability name is the `board_vm_ir` constant name without `CAP_`, in lower
case: `CAP_GPIO_OPEN` is `gpio_open`, `CAP_TIME_SLEEP_MS` is `time_sleep_ms`.
`push_bytes` is not available in version 1 because it needs a constant pool;
use `upload ... hex`.

The module's declared `max_stack` is the deepest the stack gets on a straight
walk of the instructions, which is the rule `board_vm_ir::validate` applies.

Both upload forms are parsed and validated with `board_vm_ir` before any byte
is sent. Capability availability and the board's own stack and program limits
remain the board's decision.

## 5. Responses

```text
ok  <verb> [key=value ...]
err <verb> kind=<snake_case> [key=value ...] message=<percent-encoded text>
```

`<verb>` is the request's verb, or `request` when the line could not be
attributed to a verb, or `session` at start-up.

Values contain no spaces. In any free-text value, every byte outside
`A-Z a-z 0-9 - . _ ~` is written `%XX` (upper-case hex). List separators
(`,`, `;`, `:`) are therefore never ambiguous.

| Response | Keys |
|---|---|
| `ok hello` | `board runtime protocol max_frame_payload` |
| `ok caps` | `board runtime max_program_bytes max_stack max_handles store_program capabilities=<id>:<version>:<name>,...` |
| `ok upload` | `program_id bytes crc32` (8 hex digits) |
| `ok run`, `ok stop` | `program_id status instructions elapsed_ms stack_depth open_handles returns` |
| `ok ping`, `ok reset`, `ok quit` | none |
| `ok clock` | `monotonic_us`: microseconds since the session started |

`status` is one of `halted running stopped budget_exceeded faulted`. A run
without `foreground` uses the BACKGROUND_RUN flag, so a program that uses up
its budget reports `running`. That describes version 1 as implemented, and
it is wrong under BVM27 (section 10): `running` is only the first answer of
a background run that has not ended yet. A background run that later
reaches its budget **ends** with `budget_exceeded` and releases everything
it held; the client sees that through `status`.

`returns` is a comma-separated list, empty when nothing is returned, of
`unit`, `bool:true`, `u8:N`, `u16:N`, `u32:N`, `i16:N`, `handle:N`,
`bytes:<hex>` and `string:<percent-encoded>`.

### 5.1 Simulator pin events

With `sim://`, any response (`ok` or `err`) whose request made the simulated
board touch its pins carries `events=` with `;`-separated entries:

```text
gpio_open:<pin>:<input|output|input_pullup|input_pulldown>
gpio_write:<pin>:<high|low>
gpio_read:<pin>
gpio_close:<pin>
sleep:<ms>
```

At most 64 events are listed per response. If any were left out, or the
virtual board discarded any, `events_dropped=N` says how many. Events carry
pin numbers, so a loss leaves no doubt about which pin a later event means.

## 6. Limits (all enforced before the work they bound)

| Limit | Value |
|---|---|
| Request line, excluding the newline | 8192 bytes (longer lines are consumed in bounded pieces and refused) |
| Module bytes | 504 (one PROGRAM_CHUNK in the client's 512-byte payload buffer); a board with a 256-byte payload, `sim://` included, takes 248 |
| Assembly words | 256 |
| `program_id` | 1..=65534 |
| `instruction_budget` | 1..=10000000 |
| Events per response | 64 |

## 7. Error kinds

| Kind | Cause |
|---|---|
| `usage` | bad command-line arguments (`err session` only) |
| `connect` | the transport could not be opened, or could not be brought into step (2.2) |
| `empty_request`, `line_too_long`, `invalid_utf8`, `unknown_request` | the line itself |
| `bad_arguments`, `bad_number`, `out_of_range`, `bad_hex` | the request's arguments |
| `too_many_words`, `unknown_op`, `unknown_capability`, `bad_label`, `duplicate_label`, `unknown_label`, `branch_out_of_range` | assembly |
| `module_too_large`, `invalid_module` | the module |
| `board` | the board answered with an error; `code=N` carries its code |
| `transport` | I/O failure or timeout |
| `protocol` | a response that could not be decoded or does not match the request |
| `run_in_progress` | section 10: a line other than `stop`, `status` or `quit` while a foreground `run` is waiting |
| `session_lost` | section 10: the board is in another session (another `HELLO` has happened); the outcome of the `run` is unknown and it is not sent again |
| `reset_detected` | section 10: the board's boot nonce changed, or it answered `NoSession`; the run is gone and is not sent again |
| `unresponsive` | section 10: no answer to `RUN_STATUS` or `STOP` after the retries of BVM27 2.8 |
| `raw_authority` | section 11: `raw on`, `upload .. asm` or `upload .. hex` without raw authority, or raw authority asked for on an endpoint section 11 does not list |

After any error the session accepts the next line.

### 7.1 Recovery

After a `transport` or `protocol` error the byte stream may hold a late or
half-read response, which would make every later exchange read the previous
answer. The session therefore drops the connection. The next request that
needs the board first reopens it and sends HELLO; if that fails, that request
gets the `connect` (or HELLO's) error and the following one tries again.
Request identifiers keep increasing across reconnections, so a stale frame
cannot be mistaken for a fresh one. Nothing is retried automatically: the
client decides whether repeating a request is safe. Reopening a serial port can
reset some boards, after which the program must be uploaded again.

## 8. The Lua client

Module `coding_adventures.board_vm_session`, pure Lua, no C modules.

```lua
local bvm = require("coding_adventures.board_vm_session")
local posix = require("coding_adventures.board_vm_session.posix")

local board = bvm.open{
  endpoint = "sim://",
  command  = "board-vm-session",
  launcher = posix.launcher(io, os),   -- the only grant of host authority
}
local blink = board:program(function(p)
  local led = p:gpio_open(13, "output")
  p:repeat_(3, function()
    led:high(); p:sleep(250); led:low(); p:sleep(250)
  end)
end)
local report = board:run(blink, { budget = 1000 })
board:close()
```

**This example needs raw authority once section 11 lands.** `board:program`
writes assembly words and `board:run(program)` uploads them, so it is a raw
upload, as `upload`, `upload_hex` and `emit` are. Under section 11 the
session must be opened with raw authority and say `raw on` first, which this
`sim://` endpoint allows. F3 rewrites the example on the device verbs, which
need no such grant.

- **Capabilities.** The client core receives either `launcher`
  (`launcher(argv) -> process`) or an already-started `process` with
  `write_line(line)`, `read_line() -> line|nil` and `close()`. Only the
  `posix` adapter uses `io.popen` and `os.execute`, on the `io` and `os`
  tables the application hands it.
- **Board methods.** `hello`, `caps`, `upload(program[, id])`,
  `upload_hex(hex[, id])`, `run(program[, opts])`, `run_id(id[, budget])`,
  `stop`, `ping`, `reset`, `close`. `board.session` holds the start-up fields.
- **Programs.** `board:program(fn)` calls `fn(builder)` and returns
  `{ words = {...} }` with a final `halt`. Builder methods: `gpio_open(pin,
  mode)`, `sleep(ms)`, `time_now()`, `repeat_(n, fn)`, `halt()`,
  `return_top()`, `emit(word)`. Pin methods: `high`, `low`, `write(bool)`,
  `read`, `close`. The builder only writes assembly words; Rust assembles and
  validates. An unknown method name raises an error naming the valid ones.
- **Errors.** Failures raise a table `{ kind, message, verb, events }` whose
  `tostring` is readable. Kinds are those of section 7 plus `closed` (the
  process ended or the session is closed), `bad_response` (an unparseable or
  mismatched line; the session is closed) and `usage` (a wrong call).
- **Platform.** The `posix` adapter needs `sh`, `mkfifo` and `mkdir`. It has
  no read timeout of its own; the program's transport timeouts bound every
  request.

## 9. The AWK client

POSIX AWK cannot load native code: there is no extension interface at all. It
can run programs, and read and write files, which includes FIFOs.
`code/packages/awk/board_vm_session/src/bvm.awk` is the whole client; its
README documents the functions. It follows section 3 strictly, closes the
session on any line it cannot match to its request, and bounds every exchange
with a watchdog process, because AWK has no read timeout.

The client's upload functions, and the README's examples that use them, send
assembly or hex the caller wrote. Once section 11 lands they need raw
authority as the Lua example of section 8 does, and F3 rewrites the examples
on the device verbs.

## 10. Live control (BVM27)

Added for BVM27. It changes sections 2.2, 4, 5, 6, 7 and 7.1 when BVM27's
W10 lands (sections 8 and 9 change with section 11, not with this one); nothing here is implemented yet.

### 10.1 Uploads

`upload` sends a module as chunks of the size the board states (BVM01
`ProgramBegin`), so the 504-byte limit of section 6 is deleted. The limits
become the board's `max_program_bytes` and, for `upload .. hex`, what fits
in a request line: 4,087 bytes with a five-digit program id, or 4,080 when
the line also ends with `discard_first`. `ok upload` gains `chunks`,
`retries` and `replaced=<fresh|atomic|discarded|already_loaded>`. An upload
never drops the loaded program unless the line ends with the word
`discard_first`.

### 10.2 Runs

```text
run <program_id> <instruction_budget | unlimited> [foreground]
```

The paragraph of section 4 that begins "Without `foreground`" is replaced.
Every `run` carries the session number of the session program's own
`HELLO_ACK`; a client never sees or supplies it.

| | Without `foreground` (a background run) | With `foreground` |
| --- | --- | --- |
| Answered | after the first slice, with `running` or the final status | when the run ends |
| Afterwards | the board advances the run by itself, on every port and on `sim://` alike | nothing is running |
| `instruction_budget` sent | the line's value, limiting the whole run; `unlimited` sends `0xFFFF_FFFF` | the line's value; `unlimited` is refused with `out_of_range` before anything is sent, because a foreground run is always bounded |
| `time_budget_ms` sent | `0xFFFF_FFFF`, which BVM01 defines as no limit | `--timeout-ms`, or the board's `max_foreground_ms` from the host table if that is smaller |
| Refused before anything is sent | a board without the `background_runs` feature | — |

- `ok run` carries `time_budget_ms=<n>`, the value that was sent, so a
  client can see that its `--timeout-ms` was cut to the board's cap. For a
  background run it is `4294967295`.
- `unlimited` is for background runs, and is accepted for a background run
  only. BVM26's `deploy` does not use it yet: BVM26 refuses a background
  deploy in V1, and background deploy comes later.
- **A background run outlives the session that started it.** It keeps
  running, and keeps its outputs driven, after a `HELLO` (this session's or
  another host's), after `quit`, after end of input, and after the link is
  lost. Closing the session program does not make the board safe.
- **What ends a background run this session started** (BVM27 2.3, the
  `end_reason` table):
  - the program halts or returns by itself. The session's `run` sets no
    keep flag, so this releases everything too;
  - `STOP`, `RESET_VM` or `BOOTLOADER_REBOOT`;
  - a new `RUN`;
  - a commit that replaces its program. An upload with `discard_first`
    ends the run earlier, at `PROGRAM_BEGIN`, only when the board has to
    drop that program to make room; when the upload fits beside it, the
    run goes on until the commit;
  - `STORE_PROGRAM`;
  - a fault;
  - its instruction budget;
  - a reset of the board.

  Nothing else ends it. The list is complete for a run this session
  started, because the session sends `time_budget_ms = 0xFFFF_FFFF`. A
  background run another host started with a time budget also ends at
  that budget (`end_reason` 3).

  In every case the board releases everything the run held, which means
  the release is **attempted**. A release that fails stays pending and is
  retried as BVM22's release table and BVM27 2.4 describe; until it
  succeeds the output may still be driven, and the board reports it.
  A client that needs the outputs released sends `stop` and reads its
  answer before it closes.
- The line's own limit on `instruction_budget` (section 6: 10,000,000) is
  below the foreground instruction cap of every V1 port (45,000,000 and
  up, BVM27 1.1). The session still compares the value with the host
  table's cap, and refuses with `out_of_range` before sending if a port's
  cap is ever smaller than the line's value.
- The board's clock enforces a foreground run's time budget; a run that
  reaches it is answered `budget_exceeded`, and everything it held is
  released.

### 10.3 How long a foreground run is waited for

This replaces the last sentences of 2.2 for a foreground `run`. Its
exchange limit is BVM27 2.8's deadline for the budget that was sent, plus
2.2's console-chunk term:

```text
limit = --timeout-ms + stop_latency_ms             (2.8's base; the latency is the port's)
        + time_budget_ms + time_budget_ms / 50 + 1 (the run, and 2% for the two clocks)
        + 655,360,000 / baud                       (one console chunk, as in 2.2)
```

Every other request keeps 2.2's limit, with `stop_latency_ms` added
(and `end_timeout_ms` for the last request of an upload), as BVM27 2.8
says.

**Passing the limit does not drop the connection.** The session runs
BVM27 2.8's recovery on the connection it has: `RUN_STATUS`, repeated at
most three times.

| `RUN_STATUS` says | The `run` line is answered |
| --- | --- |
| nothing, three times | `err run kind=unresponsive`; then 7.1 |
| the boot nonce changed | `err run kind=reset_detected` |
| another session is current, or the recorded run is another session's | `err run kind=session_lost` |
| this session's run is in flight | the session waits one more base, then sends `STOP`; the answer is the run's report, `status=stopped` |
| this session's run has ended | `ok run` with the recorded report: only the report was lost |
| this session, and the request never started a run | the `RUN` is sent again once, with the same request id |

Section 7.1's drop-and-`HELLO` now applies only after `unresponsive` and
after a `protocol` error, and after a `transport` error on any request
other than a waiting foreground `run`. After `session_lost` and
`reset_detected` the connection is kept, and the next line that needs the
board sends `HELLO` first, which starts a new session there. In no case
does the session program repeat a `run` on its own, except the one row
above.

### 10.4 `status`, and lines while a foreground run waits

| Request | Meaning |
|---|---|
| `status` | read the board's last-run record (`RUN_STATUS`); changes nothing |
| `stop` | stop the run, release everything; unchanged in meaning |

| Response | Keys |
|---|---|
| `ok status` | `state=<none|in_flight|ended> own=<true|false> dropped_responses`; and unless `state=none`: `mode=<foreground|background> end_reason=<halted|faulted|instruction_budget|time_budget|stopped|hello|discarded>` (only when `ended`), the keys of `ok run` for that run, and `code` and `detail` if it ended with an error |

`own=true` means the recorded run was started in this session. With
`own=false` the record is another session's (an earlier connection of this
client, or another host): the client may read it and must not take it for
the outcome of its own `run`. For `state=none` the line has exactly
`state`, `own=false` and `dropped_responses`.

**While a foreground `run` is waiting** the session reads its input.

- `stop` and `status` are accepted. `status` is answered at once. `stop`
  is answered after the `run`'s own line, which then says
  `status=stopped`.
- Only one of them is outstanding at a time (BVM01 allows one control
  request in flight). A second `stop` or `status` line that arrives before
  the first is answered is **held**, not refused, and is sent when the
  first has its answer.
- `quit`, and end of input, do not leave a foreground run going: the
  session sends `STOP`, prints the `run`'s line (and `ok quit` for
  `quit`), waits for the `STOP` report, and then closes as in 2.2. If the
  `STOP` gets no answer the session closes anyway, and the board's time
  budget ends the run. A background run is not stopped by `quit` or end of
  input: outliving the client is what it is for.
- Any other line is answered at once with `err <verb> kind=run_in_progress`
  and does not reach the board.

Rule 2 of section 3 still holds: exactly one response line for each
request line. The order can differ from the request order only for a
`status` answered while a `run` waits, and every response names its verb.

### 10.5 Errors

`kind=board` lines carry the board's `code` as before, which covers the
codes BVM27 adds (BVM01: `0x0006` to `0x0008`, `0x0210` to `0x021A`,
`0x0221`). They also carry `detail=N` when the board sent one (BVM01
renames `ErrorPayload.bytecode_offset` to `detail`), and `offset=N` when
the code is a run-time or validation error, where `detail` is a bytecode
offset. That second key is the "bytecode offset on error lines" BVM26 asks
for; the two documents asked for one field under two names, and both keys
are given so that neither reading is wrong.

The four new kinds are in section 7's table. None has the name of a BVM26
kind; BVM26 maps each to one of its own.

## 11. Devices, claims and raw authority (BVM26)

Added for BVM26, in its wording where it states a rule. BVM26 is a proposed
design; this section is what its item F3 implements. It changes sections 4,
4.1, 5 and 7, and the examples of sections 8 and 9, which become raw uploads.

**Additions.**

- A `push_bytes:<hex>` assembly word. It replaces the sentence of 4.1 that
  says `push_bytes` is not available in version 1.
- The bytecode offset on error lines (`offset=N`, section 10).
- A trace option that echoes each module's CRC, so that Lua and AWK can
  observe the modules the session builds.
- `claim i2c <name> <bus> <addr>` and then
  `i2c <name> write <hex> read <n> [poll <reg> <mask> <want> <tries>]`.
- Verbs `device`, `read`, `set`, `output_state`, `system`, `tick` and
  `deploy`, which run the Rust drivers inside the session program.
- `sim` verbs, refused on other endpoints.

`output_state` reports an actuator's state. It returns the variant's name,
`driven`, `unknown` or `not_driven`, with `confirmed_ms` and `age_ms`, a
`value` only for `driven`, and the last commanded value. The name keeps it
apart from BVM01's `READ_STATE`, which reads a VM's state and has nothing to
do with a pin.

**Bus operations act on grants; raw module bytes are the declared escape
hatch.** This changes today's `upload`.

- The `i2c` verb acts only through a **claim**: the same sealed,
  single-claim handle for one bus and address that a device holds. The line
  names a claim made earlier in the session, and the host refuses an
  address that is not claimed. An address a device holds cannot be claimed
  again.
- **Every verb that sends module bytes the caller supplied has whole-board
  authority**: such a module can address any pin or bus part, whatever has
  been claimed. That is `upload .. asm` (its words, `push_bytes` among
  them), **`upload .. hex`**, the Lua client's `upload` and `upload_hex`
  and the program builder that feeds them, the AWK client's equivalents,
  and any verb added later that takes bytes or assembly from the caller. A
  hex module is the same authority as assembly with the assembler skipped,
  so it is gated the same way.
- They need an explicit board-level grant: the session program is opened
  with raw authority by whoever starts it, and the session then says
  `raw on`. The host refuses `raw on` in a session opened without it, and
  refuses each of those verbs before `raw on`, with `kind=raw_authority`
  and nothing sent.
- **Raw authority is granted only on the endpoints listed here**, and
  refused on every other, so an endpoint this list does not name fails
  closed:

  | Endpoint | Raw authority |
  | --- | --- |
  | `serial://`, and `--port` | may be granted, on the assumption stated below |
  | `sim://`, the in-process board of section 2, which is private to this session program and has one client | may be granted |
  | `tcp://` (localhost included), `ble://`, the Bluetooth classic endpoint scheme, a virtual board served to more than one client, an endpoint with no scheme, and any endpoint added later until it is added to this table | refused |

  The test is the endpoint's scheme against this table, made when the
  session is opened; a scheme the session does not recognise is refused.
  An endpoint written with no scheme is refused raw authority as well:
  today's endpoint parser reads a bare string as a TCP address, and raw
  authority never follows from a guess.

  **The serial rows rest on an assumption the session cannot check.** A
  scheme says nothing about what is behind a serial path. A paired
  Bluetooth serial port (`/dev/cu.<name>`, `/dev/rfcomm0`, a COM port), a
  pty made by `socat` or `ser2net`, and a shared serial bridge all open as
  serial ports, and the session does not try to detect them. Raw authority
  on `--port` or `serial://` therefore assumes that the path is a locally
  attached, wired device used by this program alone. Whoever grants raw
  authority asserts that. They must not grant it on a Bluetooth serial
  port, a network-backed pty or a shared bridge, although the session
  cannot tell and will not refuse.
  `raw on` is an explicit choice made again in each session, and it is
  recorded in the session log.
- Every module the session builds, raw or not, passes the same shared
  `admit` and upload cap before it is sent. **These check the module, not
  its target:** they say a board can run it, not that the user was granted
  the address or pin it touches. Only the claim does that.

**What the gate is, and is not.** The board protocol is unauthenticated
(BVM01, "Trust model"; BVM27, owner question 9): whoever can write to the
board's link has full control of it, with or without this program. The
claim and raw-authority rules are checks inside one session program. They
stop a script from touching a pin or address by mistake, and they are a
second layer in front of the board. They are **not an isolation boundary**
against anyone who can reach the endpoint: a second program on the same
serial port, or any client of a TCP server, speaks BVM01 directly and none
of this applies to it.

**Error kinds.** No BVM26 kind has the name of a kind in section 7.
`out_of_range` here means a request argument out of range, and on a session
line `kind=out_of_range` is always this document's; the driver's kind for a
converted value outside a part's range is `reading_out_of_range`. Every
kind of section 7 except `board` maps to exactly one BVM26 kind; `board`
carries the board's code, and BVM26's board code table maps every code.

**Not yet specified.** BVM26 names the verbs `device`, `read`, `set`,
`output_state`, `system`, `tick` and `deploy`, the `sim` verbs, the trace
option and the way a session is opened with raw authority, but gives no
request syntax, response keys or limits for them. They are written into
sections 2, 4, 5 and 6 of this document as the first step of F3, before its
code; until then no client may depend on a spelling.
