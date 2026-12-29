# coding_adventures.board_vm_session

Run programs on a Board VM board from pure Lua: no C module, no FFI.

```lua
local bvm = require("coding_adventures.board_vm_session")
local posix = require("coding_adventures.board_vm_session.posix")

local board = bvm.open{
    endpoint = "sim://",              -- or port = "/dev/cu.usbmodem..."
    command  = "board-vm-session",    -- on PATH, or a full path
    launcher = posix.launcher(io, os),
}

local blink = board:program(function(p)
    local led = p:gpio_open(13, "output")
    p:repeat_(3, function()
        led:high()
        p:sleep(250)
        led:low()
        p:sleep(250)
    end)
end)

local report = board:run(blink, { budget = 1000 })
print(report.status, report.elapsed_ms)   -- halted  1500
for _, event in ipairs(report.events) do print(event) end
board:close()
```

Build the program first: `cargo build -p board-vm-session-bin` in
`code/packages/rust`.

## Why a program instead of FFI

Board VM's host logic (protocol, assembler, validator, serial and network
transports) is written once, in Rust. The usual way to use it from another
language is a C interface, which needs a language that has one and a compiled
extension for every platform. Starting a program and reading its output needs
neither. So the same Rust is also built as `board-vm-session`, which speaks
one line per request and one line per response
([BVM04h](../../../specs/BVM04h-board-vm-session-protocol.md)). This package
only writes and reads those lines. There is no VM, bytecode format or wire
protocol in Lua.

## How the pipes work

`io.popen` gives one direction only. The adapter makes a FIFO in a private
temporary directory for the other one:

```text
Lua --io.popen "w"--> sh --> board-vm-session --FIFO--> io.open --> Lua
```

The shell script is three lines: redirect output to the FIFO, run the program,
then `exec cat > /dev/null`. Opening the FIFO first means a failure after it is
seen as end of output rather than a hang. The trailing `cat` swallows anything
written after the program has exited; without it that write would raise SIGPIPE
and kill your Lua process. Every argument is single-quoted, so an endpoint or a
path can never become shell code.

## API

| Call | Does |
|---|---|
| `bvm.open{...}` | options: `endpoint` or `port`, `board`, `baud`, `timeout_ms`, `console_prefix`, `command`, and `launcher` or `process` |
| `board:program(fn)` | build a program; `fn` gets the builder |
| `board:run(program, {budget=, id=, foreground=})` | upload and run (defaults 1000, 1 and false) |
| `board:upload(program, id)`, `board:upload_hex(hex, id)`, `board:run_id(id, budget, foreground)` | the two halves |
| `board:hello()`, `caps()`, `ping()`, `reset()`, `stop()`, `close()` | the other requests; `reset()` returns `true` and the events of the reset |

Builder: `gpio_open(pin, mode)`, `sleep(ms)`, `time_now()`, `repeat_(n, fn)`,
`halt()`, `return_top()`, `emit(word)`. Pins: `high()`, `low()`,
`write(bool)`, `read()`, `close()`. A misspelled method raises an error that
lists the real ones.

Firmware that prints text on the same wire as the protocol, such as the BVM20
bench firmware, needs `console_prefix = "#BVM"` with `port`. Without it the
text it prints after a run reaches the next session's frame decoder, and that
session fails with a transport error (BVM04h section 2.1).

A run is a background run unless `foreground` is true. A real board answers a
background run with `running` after one slice and goes on only if its firmware
polls the run; firmware that does not (the BVM20 bench firmware is one) needs
`foreground = true`. The simulator does the same: the run goes on a few
slices before each later request, and its events are in those replies.

A run report has `status`, `program_id`, `instructions`, `elapsed_ms`,
`stack_depth`, `open_handles`, `returns` (a list of `{type, value}`), `events`
(simulator only) and `events_dropped`.

## Errors

Failures raise a table `{ kind, message, verb, code, events }`:

```lua
local ok, err = pcall(board.run, board, blink)
if not ok then print(err.kind, err.message) end
```

`kind` is one of the program's (`board`, `transport`, `protocol`,
`invalid_module`, `unknown_op`, ... see BVM04h section 7) or the client's own:
`usage`, `closed`, `bad_response`. After `closed` or `bad_response` open a new
session.

## Limits

- The `posix` adapter needs `sh`, `mkdir`, `mkfifo` and `cat`; it does not work
  on Windows. Supply your own `process` there.
- No read timeout in Lua. Each request is bounded by the program's
  `timeout_ms`; a program that never answers at all blocks the caller.
- The VM has 8 local slots, shared by open pins and nested `repeat_` loops. A
  jump reaches at most 127 bytes, so a loop body must be small.
- Request lines are at most 8192 bytes and modules 504.
- `sim://` is the `esp32` profile; `sim://uno-r4-wifi`, `sim://pico`,
  `sim://pico-w` or `sim://<scenario text>` choose another. A module must fit
  one upload frame of its 256-byte payload, 248 bytes.

## Injecting a process

`open{ process = p }` takes anything with `p:write_line(line)`,
`p:read_line()` and `p:close()`. The tests use a scripted fake that returns
garbage, errors and end of file.

## Tests

`BUILD` builds the Rust program and runs the unit tests and real sessions
against `sim://`. Run by hand without the program, the integration tests are
reported as pending.
