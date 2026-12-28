# BVM21 MicroPython harness

The same three BVM20 workloads (`mix`, `toggle`, `pulse`), written in Python
and run by MicroPython on the board, measured by the same C code as the
Board VM: the BVM20 bench core (`../../core/bench_core.c`) is compiled into
MicroPython as the user C module `bvmbench`. See
[BVM21](../../../../../specs/BVM21-board-vm-against-on-board-interpreters.md)
for the protocol and why it is built this way.

| Path | What it is |
| --- | --- |
| `bvmbench/modbvmbench.c` | the Python module: the six effect hooks, and `serve()` |
| `bvmbench/bench_port_micropython.c` | the bench port on MicroPython's HAL, per board |
| `bvmbench/bench_config.h` | the core's configuration (`BVM_MODE_INTERP`) |
| `bvmbench/micropython.cmake`, `.mk` | user C module build files (CMake and Make ports) |
| `build_mpy.sh` | stages the module with the core and builds one board's image |
| `workloads/*.py` | each workload as `workload_bytecode`, `workload_native`, `workload_viper` |
| `workloads/main_template.py` | the board's `main.py`: sets the BVM20 clock, then `serve()` |
| `test_workloads.py` | runs all nine variants under CPython against `oracle.py` (`python3 test_workloads.py`) |

## Running it (ESP32)

```sh
export BVM_MPY_DIR=/path/to/micropython         # v1.29.0, submodules updated
export IDF_PATH=/path/to/esp-idf-v5.5.2 IDF_TOOLS_PATH=/path/to/espressif-tools
./build_mpy.sh esp32 /tmp/bvm-emit /tmp/mpy-esp32   # /tmp/bvm-emit from `bvm-bench emit`
esptool.py --chip esp32 --port <port> erase_flash
esptool.py --chip esp32 --port <port> -b 460800 write_flash 0x1000 /tmp/mpy-esp32/firmware.bin

# One cell: put the workload and a main.py on the board, then collect.
sed -e s/WORKLOAD/toggle/g -e s/VARIANT/bytecode/g -e s/FREQ/240_000_000/ \
    workloads/main_template.py > /tmp/main.py
$BVM_BENCH_HOST mpy-put esp32-mpy <port> toggle.py=workloads/toggle.py main.py=/tmp/main.py
$BVM_BENCH_HOST collect esp32-mpy <port> mpy_bytecode toggle 30 toggle-bytecode.txt
```

`analyze.py` checks the traces against the same oracle as every BVM20
build. The Pico and Uno R4 WiFi builds are not done yet (`build_mpy.sh`
refuses them).

## Notes

* The Python sources are MicroPython, not CPython: `@micropython.viper`
  functions use viper's machine-integer types (`uint`), which CPython and
  ruff do not know.
* `serve()` turns off Ctrl-C while it runs, because the console carries the
  bench protocol. `#X` (sent by `mpy-put`) returns to the REPL.
* The boot chunk carries no MAC address or unique ID.
