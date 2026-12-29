# board_vm_session (AWK)

Run programs on a Board VM board from POSIX AWK.

AWK is a language with **no** way to load native code: no extension interface,
and the `/usr/bin/awk` on macOS (the Bell Labs "one true awk") does not even
import `dlopen`. All it can do is run programs and read and write files. That
is enough:

```text
your.awk --FIFO--> board-vm-session (Rust) --BVM01--> board-vm-runtime
your.awk <--FIFO--
```

There is one VM. This package encodes, validates and interprets nothing; it
writes and reads the text lines of
[BVM04h](../../../specs/BVM04h-board-vm-session-protocol.md).

## Try it

```sh
cargo build -p board-vm-session            # in code/packages/rust
awk -v bvm_command=/path/to/board-vm-session -v bvm_tmpdir=/tmp \
    -v bvm_endpoint=sim:// -f src/bvm.awk -f examples/blink.awk
```

```awk
BEGIN {
    config["command"] = bvm_command      # you say what to run
    config["tmpdir"] = bvm_tmpdir        # and where the FIFOs may go
    config["endpoint"] = "sim://"        # or config["port"] = "/dev/cu...."
    bvm_check(bvm_open(config))

    bvm_program_new()
    led = bvm_gpio_open(13, "output")
    bvm_repeat(3)
    bvm_high(led); bvm_sleep_ms(250); bvm_low(led); bvm_sleep_ms(250)
    bvm_end_repeat()
    bvm_pin_close(led)

    bvm_check(bvm_upload_asm(1, bvm_program_asm()))
    bvm_check(bvm_run(1, 10000, "foreground"))
    print bvm_field("status"), bvm_field("elapsed_ms")
    bvm_check(bvm_close())
}
```

AWK has no modules: load the library with `awk -f src/bvm.awk -f yours.awk`.
It has one global namespace, so every library name starts `bvm_` or `BVM_`.

## API

| Call | Does |
|---|---|
| `bvm_open(config)` | keys `command`, `tmpdir`, `endpoint` or `port`, `board`, `baud`, `timeout_ms`, `console_prefix`, `watchdog_s` (30) |
| `bvm_upload_asm(id, asm)`, `bvm_upload_hex(id, hex)` | upload |
| `bvm_run(id, budget [, "foreground"])`, `bvm_stop()` | run and stop |
| `bvm_hello()`, `bvm_caps()`, `bvm_ping()`, `bvm_reset()`, `bvm_clock()` | the other requests |
| `bvm_field(name)` | a value from the last reply |
| `bvm_check(ok)` | exit with the error if a call failed |
| `bvm_close()` | quit, wait, remove the FIFOs |

Builder: `bvm_program_new`, `bvm_gpio_open(pin, mode)`, `bvm_high`, `bvm_low`,
`bvm_write(pin, 0|1)`, `bvm_read`, `bvm_pin_close`, `bvm_sleep_ms`,
`bvm_time_now`, `bvm_repeat(n)` ... `bvm_end_repeat()`, `bvm_loop_counter`,
`bvm_pin_push`, `bvm_emit(word)`, `bvm_return_top`, `bvm_program_asm`.

Use `"foreground"` on real boards: a plain run is a background run, which a
device cuts into slices and answers `running`.

## Errors

AWK has no exceptions. A call returns 0 (or "") and sets `BVM_ERROR` and
`BVM_ERROR_KIND`: a kind from BVM04h section 7, or `usage`, `closed`,
`bad_response`, `watchdog`. A reply that cannot be matched to its request ends
the session. A builder mistake poisons the program so nothing is uploaded.

AWK silently creates any variable you misspell. The library refuses unknown
option names, request names, pin modes and reply fields. A misspelled function
stops AWK, but only when it is reached; `tests/lint.awk` finds it before:

```sh
awk -f tests/lint.awk src/bvm.awk yours.awk
```

## The pipes and the watchdog

AWK's `|` goes one way, so there are two FIFOs in a private directory. Opening
a FIFO waits for the other end: both sides open the request pipe first, then
the response pipe. After the program exits its shell keeps reading the request
pipe, so a late write cannot kill AWK with SIGPIPE.

AWK cannot time out a read. A background shell watches a `beat` file that
changes with every exchange; if one exchange lasts `watchdog_s` seconds it
kills the session and writes a line that unblocks AWK. It also removes the
directory if AWK itself is killed.

## Limits

- Needs `sh`, `mkfifo`, `sleep`, `kill`; not Windows.
- One session per AWK program at a time.
- `-v name=value` interprets backslashes in the value.
- A reply cut off after its last required field cannot be told from a whole
  one; the next request then fails.
- Extra replies with the same verb are only noticed at `bvm_close`.
- The watchdog kills the program it started, not that program's children.

## Experiment

`experiments/iterate.awk` repeats the BVM20 bench's live edit loop and writes
the same CSV columns; its header explains each column and how `trace_ok`
differs. `experiments/check_workloads.sh <session> <dir>` proves the modules it
uploads are byte for byte the Rust host's.

For the ESP32 running the bench's live firmware:

```sh
awk -v bvm_command=/path/to/board-vm-session -v bvm_tmpdir=/tmp \
    -v bvm_port=/dev/cu.usbserial-0001 -v bvm_baud=921600 \
    -v 'bvm_console_prefix=#BVM' -v out=iterate-live.csv \
    -f src/bvm.awk -f experiments/workloads.awk -f experiments/iterate.awk
```

## Tests

`sh tests/run.sh <board-vm-session> [--coverage]`. AWK has no test framework,
so the runner is a small shell script: AWK cases with a few assertions, a
deadline each, and a check that no file or process is left. Coverage is line
coverage from `tests/instrument.awk`, not branch coverage.

## Layout

There was no AWK package before this one. It follows the repository's
`code/packages/<language>/<package>` shape with `src/`, `tests/`, `examples/`
and `experiments/`.

The build tool does not yet list `awk` as a language. It discovers this package
as `unknown/board_vm_session` and runs its `BUILD`. It reads no AWK metadata:
the only dependency it can infer is Rust code that `BUILD` builds with cargo
(`BUILD` also declares that one). Anything else this package comes to run needs
a `# build-tool: deps=` line.
