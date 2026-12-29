# BVM21 Espruino harness (ESP32 only)

The three BVM20 workloads (`mix`, `toggle`, `pulse`), written in JavaScript
and run by Espruino on the ESP32 DevKit V1, measured by the same C code as
Board VM: the BVM20 bench core (`../../core/bench_core.c`) is compiled into
Espruino as the library `bvmbench`. See
[BVM21](../../../../../specs/BVM21-board-vm-against-on-board-interpreters.md)
for the protocol. Espruino 2v29 has no port for the Raspberry Pi Pico or the
RA4M1, so there is nothing to run on the other two boards.

| Path | What it is |
| --- | --- |
| `bvmbench/jswrap_bvmbench.c`, `.h` | the JavaScript library: the six effect hooks, and `serve()` |
| `bvmbench/bench_port_esp32.c` | the bench port: CCOUNT, `gpio_set_level`, delay, reset |
| `bvmbench/bench_port_console.c` | the serial link, through Espruino's console (ESP32 and Linux) |
| `bvmbench/bench_port_linux.c` | a port for tests on the host: fake pins, no timing meaning |
| `build_espruino.sh` | builds the ESP32 image, or Espruino for Linux |
| `flash_espruino.sh` | flashes a build (checks its SHA-256 first) |
| `sweep.py` | switches the radios off, then uploads and collects all nine cells |
| `workloads/*.js` | each workload as `workload` and `workload_ram` |
| `workloads/boot_template.js` | the board's boot code for one cell |
| `test_workloads.py` | workloads under Node against `oracle.py`; the sweep's refusals |
| `test_espruino_linux.py` | all nine cells under the real interpreter on the host |

## Variants

| Variant | Where the function's source is when it runs |
| --- | --- |
| `source` | text in RAM, like code typed at the REPL |
| `ram` | the same body marked `"ram"`: in RAM, reserved words as one-byte tokens |
| `flash` | read in place from flash, like saved code |

Espruino's compiled modes (`"jit"`, `"compiled"`) emit ARM Thumb code and do
not exist for the ESP32's Xtensa cores.

## Two builds: stock and `-O2`

Espruino's stock ESP32 build compiles the interpreter `-Og`. That image is
the `espruino` engine. `BVM_ESPRUINO_OPT=O2 ./build_espruino.sh ...` builds
the same sources with `-O2` (and `-Wno-error=array-bounds`, which that level
needs) as a second engine, `espruino_o2`; its boot lines say `opt=O2` and
its cells are named `espruino_o2_<variant>`. Report both, with their flags.
Both are built at Board VM's flash clock (80 MHz QIO), not Espruino's stock
40 MHz DIO.

## Running it

The source is Espruino RELEASE_2V29 (commit 6106910b) and the SDK is
ESP-IDF v4.4.8. The image is built in a new private directory, never a
predictable `/tmp` path.

```sh
export BVM_ESPRUINO_DIR=/path/to/espruino
export IDF_PATH=/path/to/esp-idf-v4.4.8 IDF_TOOLS_PATH=/path/to/espressif-tools
work=$(mktemp -d) && [ -d "$work" ] &&
    bvm-bench emit "$work/emit" &&
    ./build_espruino.sh esp32 "$work/emit" "$work/esp32"
```

`python` on `PATH` must be the interpreter ESP-IDF's tools were installed
with. Then, on the board (`$work` as above):

```sh
export BVM_BENCH_HOST=/path/to/bvm-bench
BVM_ESP32_TOOLS=/path/to/esptool-dir ./flash_espruino.sh "${work:?}/esp32" <port>
python3 sweep.py <port> 240000000 30 "${work:?}/esp32" <new-run-dir>
python3 ../../compare_interp.py <bvm20-run-dir> <new-run-dir> [<micropython-run-dir>]
```

## Testing without a board

`test_workloads.py` needs node.

```sh
python3 test_workloads.py
work=$(mktemp -d) && [ -d "$work" ] && bvm-bench emit "$work/emit" &&
    ./build_espruino.sh linux "$work/emit" "$work/linux" &&
    python3 test_espruino_linux.py "$work/linux/espruino"
```

The host tool's upload is also tested against a fake console with injected
faults (`../../host/src/espruino_tests.rs`).

## The upload can lose input

Espruino 2v29 pushes serial input into its buffer from a second task, and
`jshInterruptOff`, which should guard the buffer, is empty on both the ESP32
and Linux. A lost `\xNN` group would still parse, so `bvm-bench espruino-put`
checks the board's CRC-32 of every file and tries at most three times. It
always says how many attempts an upload took and how many of them a board
restart ended; `sweep.py` records both, and the comparison marks a cell that
needed more than one.

On the Linux build this is a real race that can abort the interpreter,
confirmed with sanitizers. (On the ESP32 both tasks are pinned to core 0, so
the same interleaving cannot happen there; see `../../host/src/espruino.rs`.)

### Reproducing the sanitizer reports

From this directory, with `bvm-bench` in `$BVM_BENCH_HOST` and
`$BVM_ESPRUINO_DIR` set as above. Everything is built in a new private
directory: `make` runs whatever Makefile it finds, so a predictable `/tmp`
path would let another local user plant one.

```sh
here=$PWD
work=$(mktemp -d) && [ -d "$work" ] && echo "$work" &&
    "$BVM_BENCH_HOST" emit "$work/emit" &&
    ./build_espruino.sh linux "$work/emit" "$work/linux" &&
    for san in address thread; do
        d="$work/$san"
        mkdir "$d" && cp -R "$work/linux/espruino-src" "$d/src" &&
            cp "$work/linux/bvmbench.make" "$d/" &&
            (cd "$d/src" || exit 1
                make BOARD=LINUX clean >/dev/null 2>&1
                mkdir -p bin obj && rm -f bin/espruino &&
                    CFLAGS="-Wall -fno-strict-aliasing -g -fsanitize=$san -fno-omit-frame-pointer" \
                    LDFLAGS="-g -fsanitize=$san" \
                    "$here/../../nonet.sh" make BOARD=LINUX PYTHON=python3 RELEASE=1 SINGLETHREAD=1 \
                        UNSUPPORTEDMAKE="$d/bvmbench.make" \
                        ESPRUINO_WRAPPERSOURCES=libs/bvmbench/jswrap_bvmbench.c) ||
            break
    done
ASAN_OPTIONS="log_path=${work:?}/address/report" \
    python3 test_espruino_linux.py "$work/address/src/bin/espruino"
TSAN_OPTIONS="log_path=${work:?}/thread/report" \
    python3 test_espruino_linux.py "$work/thread/src/bin/espruino"
```

The race does not fire on every run; repeat the last commands until a
`$work/<sanitizer>/report.<pid>` file holds one. Addresses and process IDs differ each time. The
AddressSanitizer report starts and ends:

```
==48618==ERROR: AddressSanitizer: stack-buffer-overflow on address 0x00016bd51080
WRITE of size 1 at 0x00016bd51080 thread T0
    #0 jshPopIOEvent jsdevices.c:598
    #1 jsiIdle jsinteractive.c:2264
...
SUMMARY: AddressSanitizer: stack-buffer-overflow jsdevices.c:598 in jshPopIOEvent
```

ThreadSanitizer reports several races; this is the one behind the overflow:

```
WARNING: ThreadSanitizer: data race (pid=44069)
  Read of size 1 at 0x000100e1880c by main thread:
    #0 jshPopIOEvent jsdevices.c:598
    #1 jsiIdle jsinteractive.c:2264
  Previous write of size 1 at 0x000100e1880c by thread T1:
    #0 jshPushIOCharEvents jsdevices.c:505
    #1 jshPushIOCharEvent jsdevices.c:524
    #2 jshInputThread jshardware.c:268
...
SUMMARY: ThreadSanitizer: data race jsdevices.c:598 in jshPopIOEvent
```
