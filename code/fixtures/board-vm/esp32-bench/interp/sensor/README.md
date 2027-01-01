# BMP388 sensor_loop

Run one forced conversion per invocation. The default GPIO suite is unchanged.
The [BVM1 assembler](../../host/src/workloads/bmp388.rs), [C and wasm32
source](../../handwritten/sensor_loop.c) and [MicroPython](sensor_loop.py)
read the chip ID, configure the sensor, wait 10 ms, check both ready bits,
then read six sample bytes and all 21 calibration bytes. Logical bus 0 uses
address 0x76. Each register read uses a pointer write, STOP and one byte read
with STOP, as permitted by the [BMP388 data sheet, section 5.2](https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bmp388-ds001.pdf).

The result packs pressure in Pa above bit 13 and centi-degrees Celsius plus
4000 in the low 14 bits. Zero denotes a rejected sample. A transport error
faults the invocation. The trace includes bus close. See the
[fixed-point reference and scope](../../../devices/BMP388.md).

## Offline verification

From the ESP32 bench directory, use the pinned offline toolchain and set
`BVM_BENCH_HOST` to the rebuilt host executable. Set `BVM_MPY_DIR`,
`BVM_WASM3_DIR` and `BVM_WASI_SDK` to clean local MicroPython v1.29.0,
wasm3 v0.9.0 and WASI SDK 35 trees. Use a new output directory.

```sh
cargo +1.100.0 build --locked --offline --manifest-path host/Cargo.toml
export BVM_BENCH_HOST="$PWD/host/target/debug/bvm-bench"
bash interp/sensor/verify_virtual.sh "$OUT"
```

The Rust VM runs against a clocked BMP388 on FakeBus. The three other
implementations must request exactly its 64 events and return 1650825547
(100758 Pa, 24.75 °C). This is one synthetic fixture. A second test compiles
the optional bvmbench binding into Unix MicroPython and checks two sealed
conversions plus a corrupt trace control. Its virtual counters have no
timing significance. The wasm32 guest imports only the five sensor effects
and requires zero initial memory.

## Physical runs

Use the ordinary fixture procedure for flashing, exclusive board access
and restoration. Confirm the connected part, address and bus before running.

| Board | SDA and SCL | BVM1, C, wasm3 | Sensor MicroPython |
| --- | --- | --- | --- |
| ESP32_GENERIC | GPIO21, GPIO22 | yes | yes |
| RPI_PICO | GP0, GP1 | yes | yes |
| Uno R4 WiFi | Wire1 Qwiic | yes | unavailable |

These are build targets. A hardware result requires a successful capture.
Use `python3 bench.py "$BOARD" "$PORT" "$RUN" --sensor` for the BVM1 and
handwritten C arms. Add `--sensor-wasm3` to build and collect the wasm3 arm.
The standalone wasm3 build command is
`bash interp/sensor/build_wasm3.sh "$BOARD" "$OUT"`. Its image directory
is `$OUT/image` and its collection mode is `wasm3_interp`.

For the optional MicroPython image, follow the [MicroPython build and
flash procedure](../micropython/README.md) with `BVM_MPY_SENSOR=1` in the
build environment and a fresh output directory. Confirm `sensor=bmp388` in
the footprint. Pass its directory to `bench.py --sensor --sensor-mpy-image`
to flash it and collect the bytecode arm as part of the same run. The
MicroPython bus uses machine.I2C at 100 kHz, a 25 ms
timeout and explicit pin release. Its controller implementation can differ
from the other arms, including on Pico. These are end-to-end conversions.
The following upload replaces main.py and sensor_loop.py on the prepared
benchmark firmware. Preserve any existing board files before the run.

```sh
"$BVM_BENCH_HOST" mpy-put "$BOARD-mpy" "$PORT" \
  sensor_loop.py=interp/sensor/sensor_loop.py main.py=interp/sensor/main.py
"$BVM_BENCH_HOST" collect "$BOARD-mpy" "$PORT" mpy_bytecode sensor_loop 30 "$TRACE"
python3 check_sensor.py "$TRACE"
```

Each physical trial uses its own calibration and ADC bytes. A fixed return
from the virtual fixture would be an invalid physical oracle.

### Verify a GPIO or I²C capture

The Pico BVM1, C and wasm3 arms use open-drain software I²C on GP0/GP1.
Use `--sensor --sensor-wasm3 --sensor-build-only` on the bench runner to
check all three links and produce their footprint receipts without opening
the serial port. Remove `--sensor-build-only` to flash and collect.

Start the analyzer before collection and export raw digital CSV or VCD.
Keep the board ground common and record GPIO2 or both SDA and SCL. Pair the
capture with the raw sealed host trace for the same trial. Select the
exported column or signal names and restrict the time window to that
invocation if the capture contains several trials.

```sh
python3 verify_logic_analyzer.py "$CAPTURE" "$GPIO_TRACE" \
  --trial 0 --pin 2 --channel 'Channel 0'
python3 verify_logic_analyzer.py "$CAPTURE" "$SENSOR_TRACE" \
  --trial 0 --sda 'Channel 0' --scl 'Channel 1'
```

Use `--start` and `--stop` for a window in capture seconds. The verifier
reports rising-to-falling and falling-to-rising intervals for GPIO.
For I²C it checks start and stop conditions, address and direction, data,
and ACK/NACK against the sealed trace. It also checks whether the edges
fit the device hook windows under a common clock offset.
