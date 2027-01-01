# BVM24 — Bus, sensor and interrupt workloads

**Status:** proposed. Docs only; nothing here is implemented. No sensors or
analyzer are on hand yet.
**Extends:** [BVM20](BVM20-interactive-to-native-benchmark.md) (deployments,
hooks, trace, oracle, run gate, 30 trials) to buses, converters and pin
events.
**Depends on:** IR and runtime additions listed in
[Dependencies](#dependencies); the feature registry and host tables of
[BVM22](BVM22-static-capability-tables.md); the wall-time bound and HAL wait
`T` of [BVM03](BVM03-board-vm-rust-runtime.md); port qualification in
[BVM14](BVM14-board-port-contract-and-qualification.md).

## Question

BVM20 showed what each deployment costs when a program only toggles pins.
Real programs talk to sensors over I²C and SPI, read converters, and wait
for events. Those calls take microseconds to milliseconds of bus time, so
the interpreter's cost may vanish behind them, or it may not.

This experiment asks, on the same three boards:

1. **Fidelity.** With real buses and real timing, does ejected C still do
   exactly what the live VM did, and what hand-written C does? The same
   bytes on the bus, the same computed values, the same pin effects.
2. **Cost.** How much of each sample period is bus time, driver time, and
   time between calls? How does that split change between the four
   deployments, between I²C and SPI, and between a 48 MHz and a 240 MHz CPU?
3. **Timing.** Does a deployment change the period jitter of a sampling
   loop, or the latency from a pin edge to the first pin effect?

## What stays from BVM20

| Kept as is | Where |
| --- | --- |
| Four deployments: live VM, embedded VM, ejected C (`native_c`), hand-written C | BVM20 "Deployment modes" |
| Every build reaches hardware only through the shared bench-core hooks, which read the cycle counter on entry and exit | `core/bench_core.c` |
| The three boards: ESP32 DevKit V1 (reference), Raspberry Pi Pico (RP2040), Arduino Uno R4 WiFi (RA4M1) | BVM20 "Boards" |
| An independent Python oracle that uses no Board VM code | `oracle.py` |
| 30 trials per cell in one boot session; median, IQR, min, max | BVM20 "Measurements" |
| The run gate: complete only when every trial is intact and matches the oracle, the tree was clean, no stack reached its limit | `analyze.py` |
| Sealed text chunks, publish copies with identifiers removed | bench README |

What changes: modules are no longer byte-identical across boards. Pin and
bus numbers differ per board ([Wiring](#wiring)). Each workload is one
source, assembled once per board from that board's wiring table. A test
decodes the three modules and requires that they differ only in the
immediates the wiring table names.

## Workloads

| Name | What it does | What it isolates | Needs |
| --- | --- | --- | --- |
| `sensor-log` | Every 50 ms: trigger a BME280-class sensor over I²C, wait, read 8 raw bytes, compensate temperature, pressure and humidity in integer arithmetic, report them, drive a pin by a threshold. 20 samples per trial | Bus time against compute time; period jitter | D1–D5, D7 |
| `imu-burst` | Read 64 samples (12 bytes each) from an LSM6DSOX-class IMU back to back, over I²C; the same module with `spi.transfer` over SPI | Per-transaction overhead; I²C against SPI with one sensor model | D1, D5, D7 |
| `imu-paced` | As `imu-burst`, but wait for the data-ready flag before each read, at 1.66 kHz | Whether a deployment keeps up with a sensor's data rate | D1, D5, D7 |
| `adc-filter` | Read an analog pin 256 times, run an integer exponential moving average, write the result as PWM duty | Converter time against compute; dispatch cost of a tight read–compute–write loop | D2, D5, D7 |
| `irq-latency` (polling) | Mirror an input pin to an output pin for 64 edges, by polling | Edge-to-effect latency as a function of loop cost | nothing new (trace coalescing only) |
| `irq-latency` (interrupt) | The same, waiting on a pin interrupt | Edge-to-effect latency with an interrupt | D8 (pin interrupts) |

Every workload runs in all four deployments on all three boards. The
hand-written C for each lives beside BVM20's in `handwritten/`.

### Rules for the hand-written C

The hand-written C is a yardstick for code generation, not a different
algorithm. It must:

- call the same hooks, in the same order, with the same arguments;
- use the same formulas as the module (the BME280 32-bit forms below, not
  the vendor driver's 64-bit or floating-point forms);
- end with the same fault result when a hook fails, as the VM faults;
- be built with the same compiler and flags as the ejected C;
- have no undefined behaviour on any input the fakes produce. It may use
  `int32_t` as the datasheet does. Where a datasheet expression can
  overflow on a corrupted calibration block, it casts through `uint32_t`.
  The host check builds it with `-fsanitize=undefined` and runs every fake
  scenario ([Fakes first](#fakes-first)).

It does not use a vendor or Arduino sensor library. A vendor-driver
yardstick is a possible later addition and would be reported separately.

### `sensor-log`

**Part.** A BME280-class temperature, humidity and pressure sensor on I²C,
address 0x76 or 0x77 (the breakout's jumper decides; it is recorded in the
wiring file). The chip id register tells a BME280 (0x60) from a BMP280
(0x56–0x58), which is often sold under the wrong name and has no humidity.

**Registers used.** Reference transcription from the Bosch BME280
datasheet; check every value against the datasheet revision recorded in the
run evidence before the first hardware run.

| Register | Address | Use |
| --- | --- | --- |
| `id` | 0xD0 | Must read 0x60 |
| `reset` | 0xE0 | Write 0xB6 for a soft reset; start-up takes 2 ms |
| `calib00..25` | 0x88–0xA1 | 26 bytes: `dig_T1..T3`, `dig_P1..P9` (little-endian 16-bit), 0xA0 unused, `dig_H1` at 0xA1 |
| `calib26..32` | 0xE1–0xE7 | 7 bytes: `dig_H2` (s16), `dig_H3` (u8), `dig_H4` = `E4 << 4 \| (E5 & 0x0F)` (s12), `dig_H5` = `E6 << 4 \| E5 >> 4` (s12), `dig_H6` (s8) |
| `ctrl_hum` | 0xF2 | 0x01: humidity oversampling ×1. Takes effect at the next `ctrl_meas` write |
| `status` | 0xF3 | bit 3 `measuring`, bit 0 `im_update` |
| `ctrl_meas` | 0xF4 | 0x25: temperature ×1, pressure ×1, forced mode |
| `config` | 0xF5 | 0x00: filter off |
| `press`, `temp`, `hum` | 0xF7–0xFE | 8 bytes. `adc_P = F7 << 12 \| F8 << 4 \| F9 >> 4`; `adc_T` likewise from FA–FC; `adc_H = FD << 8 \| FE`. `adc_T` = 0x80000 means "no measurement" |

With all oversampling at ×1 the datasheet's maximum measurement time is
1.25 + 2.3 + (2.3 + 0.575) + (2.3 + 0.575) = 9.3 ms. The workload sleeps
10 ms and then checks `measuring`.

**Sequence.** `S` = 20 samples, period `P` = 50 ms, poll limit `K` = 5.

```text
init     i2c.open(bus); gpio.open(out, output)
         i2c.transfer(addr, [D0], 1)            id; != 0x60 -> return E_CHIP_ID
         i2c.write(addr, [E0 B6]); sleep_ms(3)
         up to K x: i2c.transfer(addr, [F3], 1) until im_update == 0, sleep_ms(1) between
                                                  still set -> return E_TIMEOUT
         i2c.transfer(addr, [88], 26)            calibration A (a local)
         i2c.transfer(addr, [E1], 7)             calibration B (a local)
         dig_T1 in {0, 0xFFFF} or dig_P1 == 0     -> return E_CALIB
         i2c.write(addr, [F2 01]); i2c.write(addr, [F5 00])
         start = now_ms
sample k i2c.write(addr, [F4 25])                trigger one forced measurement
         sleep_ms(10)
         up to K x: i2c.transfer(addr, [F3], 1) until measuring == 0, sleep_ms(1) between
                                                  still set -> return E_TIMEOUT
         i2c.transfer(addr, [F7], 8)             raw
         adc_T == 0x80000 -> emit(4, k); skip to the sleep
         compensate; emit(1, T); emit(2, P); emit(3, H)
         thr_set == 0 -> thr = T; thr_set = 1   the first valid sample sets it
         gpio.write(out, T > thr)                signed comparison
         d = start + (k+1)*P - now_ms; 0 < d <= P -> sleep_ms(d)
end      gpio.write(out, true); gpio.close(out); i2c.close
         return count of samples with T > thr
```

Every exit closes what it opened, so `native_c` can prove no handle leaks.
Error results are distinct small integers returned with `RETURN_TOP`
(`E_CHIP_ID` = 0xE001, `E_TIMEOUT` = 0xE002, `E_CALIB` = 0xE003); a VM or
hook fault is a fault, not a returned value.

The threshold is the first valid sample's temperature; an explicit flag
says whether it is set, so a skipped first sample cannot leave it at zero.
The flag needs a local; see the note on `MAX_LOCALS` under
[Dependencies](#dependencies). A BME280's temperature
output moves by a few hundredths of a degree between samples, so the pin
depends on the data on real hardware too, and the oracle can still check
every write.

**Compensation.** The datasheet's 32-bit integer formulas, transcribed for
reference; verify against the datasheet before hardware runs. All variables
are `int32_t` unless marked; `>>` on a signed value is arithmetic. The IR
has no 64-bit integers, so pressure uses the 32-bit form, which the
datasheet gives for exactly that case. It is coarser than the 64-bit form.
Every deployment and the oracle compute the same thing, which is what the
comparison needs.

```c
/* Temperature: 0.01 degC. Sets t_fine. */
var1 = ((((adc_T >> 3) - ((int32_t)dig_T1 << 1))) * ((int32_t)dig_T2)) >> 11;
var2 = (((((adc_T >> 4) - ((int32_t)dig_T1)) * ((adc_T >> 4) - ((int32_t)dig_T1))) >> 12)
        * ((int32_t)dig_T3)) >> 14;
t_fine = var1 + var2;
T = (t_fine * 5 + 128) >> 8;

/* Pressure, 32-bit form: Pa. p is uint32_t. */
var1 = (((int32_t)t_fine) >> 1) - (int32_t)64000;
var2 = (((var1 >> 2) * (var1 >> 2)) >> 11) * ((int32_t)dig_P6);
var2 = var2 + ((var1 * ((int32_t)dig_P5)) << 1);
var2 = (var2 >> 2) + (((int32_t)dig_P4) << 16);
var1 = (((dig_P3 * (((var1 >> 2) * (var1 >> 2)) >> 13)) >> 3)
        + ((((int32_t)dig_P2) * var1) >> 1)) >> 18;
var1 = ((((32768 + var1)) * ((int32_t)dig_P1)) >> 15);
if (var1 == 0) P = 0;                       /* the datasheet's division guard */
else {
  p = (((uint32_t)(((int32_t)1048576) - adc_P) - (var2 >> 12))) * 3125;
  if (p < 0x80000000) p = (p << 1) / ((uint32_t)var1);
  else                p = (p / (uint32_t)var1) * 2;
  var1 = (((int32_t)dig_P9) * ((int32_t)(((p >> 3) * (p >> 3)) >> 13))) >> 12;
  var2 = (((int32_t)(p >> 2)) * ((int32_t)dig_P8)) >> 13;
  P = (uint32_t)((int32_t)p + ((var1 + var2 + dig_P7) >> 4));
}

/* Humidity: %RH in Q22.10 (uint32_t). */
v = (t_fine - ((int32_t)76800));
v = (((((adc_H << 14) - (((int32_t)dig_H4) << 20) - (((int32_t)dig_H5) * v))
      + ((int32_t)16384)) >> 15)
     * (((((((v * ((int32_t)dig_H6)) >> 10) * (((v * ((int32_t)dig_H3)) >> 11)
           + ((int32_t)32768))) >> 10) + ((int32_t)2097152)) * ((int32_t)dig_H2) + 8192) >> 14));
v = (v - (((((v >> 15) * (v >> 15)) >> 7) * ((int32_t)dig_H1)) >> 4));
v = (v < 0 ? 0 : v);
v = (v > 419430400 ? 419430400 : v);
H = (uint32_t)(v >> 12);
```

In the module, two's-complement multiply, add and subtract are the
existing `u32` operations; sign extension of `s16`/`s12`/`s8` fields is
`(x ^ m) - m`; signed comparison is an unsigned comparison of
`x ^ 0x80000000`. The new operations it needs are byte extraction,
arithmetic right shift and unsigned division (D1, D3, D4).

**Known-answer test.** The BMP280 datasheet's worked example uses the same
temperature and pressure formulas (`dig_T1` = 27504, `dig_T2` = 26435,
`dig_T3` = −1000, `adc_T` = 519888 gives 25.08 °C). The oracle, the module
and the hand-written C must reproduce it before anything else; check the
numbers against that datasheet when transcribing them into the test. A
second independent check: on every hardware sample the analysis also
evaluates the datasheet's floating-point formulas and requires agreement
within their stated resolution. That catches a transcription error the
three integer implementations could share.

**Measures.**

| Measure | Definition |
| --- | --- |
| Transaction time (hook) | `t_out − t_in` of each bus hook, by kind: `ctrl_meas` write, `status` read, 8-byte data read |
| Transaction time (wire) | START to STOP of the same transaction, from the analyzer |
| Driver overhead | Hook time minus wire time. The same driver runs under every deployment, so this should not depend on the deployment; a difference is a finding |
| Compute time | Data-read hook exit to the next hook entry (the first `emit`): the compensation |
| Period lateness | For sample `k ≥ 1`: trigger hook entry minus (sample 0's trigger entry + `k·P`). Median, IQR, max |
| Late samples | Samples whose lateness exceeds `P` |
| Iteration latency | As BVM20, editing the threshold rule |

The schedule uses `time.now_ms`, so lateness has up to 1 ms of
quantization in every deployment. That is the real shape of such a loop on
these boards. The cycle-resolved compute and bus phases are what separate
the deployments; lateness shows whether anything else does.

### `imu-burst` and `imu-paced`

**Part.** An LSM6DSOX-class 6-axis IMU on a breakout that exposes both a
STEMMA QT/Qwiic I²C connector and the SPI pins. The part supports I²C and
SPI, so one model gives the I²C-against-SPI comparison. An MPU-6050 is
I²C-only and does not qualify. An ADXL345-class accelerometer (I²C and SPI,
SPI up to 5 MHz) is the fallback if the LSM6DSOX breakout cannot be had.

The I²C and SPI lines share chip pins (SCL/SPC, SDA/SDI), so one unit
cannot be wired to both buses at once. Either rewire between cells, or
keep two units per board, one per bus ([open question 1](#open-questions-for-the-owner)).

**Registers used** (reference; verify against the LSM6DSOX datasheet).

| Register | Address | Use |
| --- | --- | --- |
| `WHO_AM_I` | 0x0F | Must read 0x6C |
| `CTRL1_XL` | 0x10 | 0xA0: accelerometer 6.66 kHz, ±2 g |
| `CTRL2_G` | 0x11 | 0xA0: gyroscope 6.66 kHz, 250 dps (`imu-paced`: 0x80 / 0x80, 1.66 kHz) |
| `CTRL3_C` | 0x12 | 0x01 software reset (self-clearing); then 0x44: block data update, address auto-increment |
| `CTRL4_C` | 0x13 | SPI only: set `I2C_disable` so SPI traffic cannot be read as I²C |
| `STATUS_REG` | 0x1E | bit 0 `XLDA`, bit 1 `GDA` |
| `OUTX_L_G` … `OUTZ_H_A` | 0x22–0x2D | 12 bytes: gyro x, y, z then accel x, y, z, little-endian `s16` |

I²C address 0x6A or 0x6B (SA0). SPI: mode 3, MSB first, bit 7 of the
first byte set for a read, so the burst read is `spi.transfer(cs, [A2], 12)`.

**Sequence.** `N` = 64.

```text
init  open bus; WHO_AM_I == 0x6C else E_CHIP_ID
      CTRL3_C <- 01; poll until bit 0 clears (<= K) else E_TIMEOUT
      CTRL3_C <- 44; (SPI) CTRL4_C <- I2C_disable; CTRL1_XL <- A0; CTRL2_G <- A0
loop  i = 0..N-1:
        (imu-paced) poll STATUS_REG until XLDA (<= K polls) else E_TIMEOUT
        I2C: i2c.transfer(addr, [22], 12)   SPI: spi.transfer(cs, [A2], 12)
        sum_g += gx + gy + gz; sum_a += ax + ay + az   (sign-extended, wrapping u32)
end   emit(10, sum_g); emit(11, sum_a); close bus; return N
```

The module keeps the bus handle, `i`, and the two sums in locals, which
leaves four of `MAX_LOCALS` = 8 for temporaries.

**Measures.** Per-sample cost (region / `N`) split into hook time and gap
time; samples per second; wire time per transaction from the analyzer; the
ratio I²C/SPI per deployment and board. `imu-paced` adds status polls per
sample (the slack a deployment has left) and the interval between reads,
whose excess over 1/ODR shows a sample the program missed.

**Bus speeds.** Primary cells: I²C 400 kHz, SPI 8 MHz nominal. A secondary
sweep, on the ESP32 only, adds I²C 100 kHz and SPI 1 MHz. The speed is a
firmware setting, recorded in the board facts (`i2c_hz`, `spi_hz`,
`spi_mode`); the analyzer measures what each board actually produces
(the RP2040's SPI divider gives 7.8125 MHz for 8 MHz, for example).

### `adc-filter`

**Input.** A 10 kΩ linear potentiometer as a divider between the board's
own supply and ground, wiper to an ADC pin. A photoresistor divider is a
variant with a moving input.

**Sequence.** `N` = 256, free-running. A paced variant
(`adc-filter-paced`) waits for each 2 ms tick by `now_ms`.

```text
init  x = adc.read(pin); acc = x << 4
loop  k = 0..N-1:
        x = adc.read(pin)
        acc = acc - (acc >> 4) + x          unsigned, never overflows: acc <= 16 * 65535
        pwm.write(pwm_pin, (u16)(acc >> 4))
end   pwm.write(pwm_pin, 0xFFFF); emit(20, acc); return acc >> 4
```

`adc.read` returns a sample normalized to 16 bits; each port records its
converter width (`adc_bits`: ESP32 12, Pico 12, Uno R4 14) and, on the
ESP32, its attenuation. PWM frequency and duty resolution are the port's
choice, at least 1 kHz, recorded in the board facts and measured by the
analyzer.

**Measures.** Per-sample cost; the gap from `adc.read` exit to `pwm.write`
entry (the filter); converter time (the `adc.read` hook). On the analyzer,
duty against the recorded duty, and the delay from a `pwm.write` hook to the
first PWM period that shows the new duty (up to one PWM period, set by the
timer hardware, not by the deployment).

### `irq-latency`

**Stimulus.** A spare RP2040 board runs a fixed stimulus program (in the
bench fixture, `boards/stimulus/`). It free-runs a seeded schedule of edges
1–3 ms apart, so the phase of the edge against the program's loop varies.
Nothing on the board under test depends on the stimulus timing; the
analyzer records both. A push button is not used for measurement: it
bounces and cannot be repeated 30 times.

**Polling variant (runs today).** Needs only `gpio.read` and `gpio.write`.

```text
prev = gpio.read(in)
loop until 64 edges seen, or L laps without one -> E_TIMEOUT:
  v = gpio.read(in)
  v != prev -> gpio.write(out, v); prev = v
gpio.write(out, true)                   last effect, for the release check
```

The read loop would flood the trace, so the shared read hook coalesces:
a read that returns the same level as the previous read of the same pin
adds to a repeat count on the previous event (`EV_READ_RUN`) instead of a
new event. It is the same code in every deployment, so instrumentation stays
equal; the count also gives the loop period on the board.

**Interrupt variant (blocked on D8).** Arm a both-edge interrupt on `in`,
then 64 times: `n = gpio.irq_wait(in, 100)`; `n == 0` is a timeout; read
`in`; write it to `out`. `n > 1` counts edges that arrived while the program
was busy. After the 64th, a final `gpio.write(out, true)`, as in the polling
variant.

A further hand-written yardstick, reported apart from the four
deployments, writes the output from the interrupt handler itself. It is the
floor that no program waiting in a loop can reach.

**Measures.** Edge-to-edge latency from the analyzer (stimulus edge to
output edge): min, median, IQR, max, over 30 trials × 64 edges. Missed
edges. Polling: the loop period from the repeat counts. Interrupt: the
handler's entry timestamp (taken by the port's interrupt handler with the
cycle counter) to the output hook's entry, which separates hardware
interrupt entry from program response.

## Dependencies

None of these exist today. Each is its own change to the spec it names,
specified there before it is built.

| Id | What | Spec | Why the workloads need it |
| --- | --- | --- | --- |
| D1 | `BYTES_GET_U8`: `bytes index -> u32` (zero-extended); index out of range is a fault | BVM02 | `i2c.transfer` and `spi.transfer` return `bytes`; today no instruction can read a byte out of one. Reading register by register with `i2c.read_u8` instead would change the bus traffic and break the BME280's burst-read shadowing |
| D2 | `TRUNC_U16`: `a -> u16` (`a & 0xFFFF`, as a C cast) | BVM02 | Integer results are `u32`, and `pwm.write` and `time.sleep_ms` take `u16`, so a computed duty or delay cannot be passed today |
| D3 | `DIV_U32`: `a b -> u32`; `b = 0` is a new `DivideByZero` fault | BVM02, BVM03 | BME280 pressure divides. A division loop in bytecode would measure the workaround, not the deployment |
| D4 | `SAR_U32`: arithmetic shift right | BVM02 | The datasheet shifts signed values. It can be emulated with three operations, but then the module and the ejected C pay for an emulation the hand-written C does not |
| D5 | `program.emit_event` (0x70) with code and a feature bit: `event_id: u16, value: u32 -> unit`. It never blocks: the HAL puts the event in a fixed-size buffer, and when that is full it drops the event and counts the drop. An event is data for the host, never a command to it. It is a check point under BVM03's budget rules, like every call that is not a register access. The bench HAL records it in the trace | BVM02, BVM03, BVM22 | The workloads report computed values. BVM22 notes 0x70 has no code and no bit |
| D6 | Typed bus errors: `HalError` gains `BusNack`, `BusTimeout`, `BusStuck`, mirrored in `RuntimeErrorKind` and the protocol's error codes | BVM03, BVM01 | Today every bus failure is `BoardFault`, so the fault matrix cannot tell a missing device from a locked bus. BVM18 asks for these outcomes |
| D7 | `native_c` admission for `i2c.*`, `spi.*`, `adc.read`, `pwm.write`, `emit_event`, `bytes` values, and D1–D4, with the safety obligations [below](#what-ejected-c-must-prove-or-check-d7) | BVM20 "Native ejection admission" | Ejection admits only GPIO and time today |
| D8 | Pin interrupts ([below](#pin-interrupts-what-has-to-exist)) | BVM02, BVM03, BVM22 | Only the interrupt variant of `irq-latency` |
| D9 | Bus routes and flags in the host tables ([Wiring](#wiring)), compiled into the firmware as well. BVM22's list of facts the firmware compiles in (GPIO modes, ADC, PWM and DAC flags, reserved flags, the bus list, `PIN_COUNT`) gains the `interrupt` flag and each SPI bus's allowed chip-select pins. The board checks every CS pin passed to `spi.transfer`: one of that bus's compiled-in allowed CS pins, not reserved, not a transport pin, not a signal of any bus, and a valid output; otherwise `InvalidPin` before any hardware is touched. The CS pin is recorded in the driven-pin bitmap before the HAL call, as BVM22 does for PWM and DAC, and release returns every recorded CS pin to an undriven input | BVM22, board descriptor crates | `admit` must prove each constant pin and bus; the board must refuse what a hostile host sends |

**Where D8 starts from.** `MAX_CALL_SLEEP_MS`, the budget check points and
the per-board wait `T` that this document cites are on the branch
`claude/board-vm-budget-horizon` (pushed at `e4e3012717`), not yet on
`main`. They must land before D8 or with it.

**D2–D4 in the shared analyses.** The new opcodes enter the one stack-effect
table that the validator, `admit`'s typed-pin analysis and `native_c` share,
in the same change that adds them. `admit` treats their results as unknown
integers unless it folds them exactly from constants. An opcode any of
these analyses does not model makes every call site in the module Unknown,
as BVM22 requires for an unfinished analysis. A `DivideByZero` or
`BYTES_GET_U8` index fault goes through `release_all` like every other
run-time fault (BVM22 property P10), and P10's generated programs include
both.

`TRUNC_U16` truncates as a C cast does; that is intended, and a program that
needs a range check writes one.

### What ejected C must prove or check (D7)

Ejected C has no interpreter underneath to catch a mistake. So `native_c`
admits a module that uses these calls only if, for each one, the C it emits
either holds by proof or checks at run time and fails exactly as the VM
fails. No path may reach undefined behaviour.

| Obligation | How the ejected C meets it |
| --- | --- |
| Every VM fault has the same fault in C | The function returns the same fault result at the same instruction. The host check compares the fault kind and offset between the VM and the ejected C for every fault-matrix row |
| `BYTES_GET_U8` stays in bounds | A constant index below a length known at that point is proven; any other index is compared with the value's length, and out of range is the VM's index fault |
| Division by zero | A divisor not proven non-zero is tested first; zero is `DivideByZero` |
| Received bytes are defined | Each receive buffer is zeroed before the hook call, so a short or failed transfer never leaves uninitialized bytes in a `bytes` value |
| Lengths fit the VM's buffers | Every write length and `read_length` is proven at most 32 (`MAX_BYTE_BUFFER_LEN`) or checked before the hook call. The hooks take `uint8_t` lengths, which allow 255, so the C must not rely on them to refuse |
| Buses, pins and CS are fixed | Bus ids, GPIO pins, CS pins, ADC pins and PWM pins are proven constant, and `admit(.., Shipping)` proves each against the host table, as for `gpio.open` today |
| Every exit releases | Every exit of the ejected function (normal return, a fault, a failed hook call) runs a generated release inside the ejected image, equivalent to BVM22's `release_all`: close handles, undrive PWM and CS pins, disarm interrupts, and run bus recovery on a bus whose last call failed. The bench does not do this for it. The hand-written C does the same, in its own code |
| A failed release stops the board | If any step of that release fails, the ejected code calls the port's fault-stop hook and sets the release-failure latch, as BVM22 does when no host is attached; it never returns as if released. Fault-injection test: the fake fails each release step in turn, and the board must stop with the latch set |

Each row has a negative admission test (a module that breaks it is refused,
with the reason) and a fault-injection test (the fake returns the failure,
and the ejected C ends with the VM's fault and nothing left open or driven).
The bench's hook layer only checks, after every run of every deployment,
that nothing is left open; a leftover resource fails the trial.

Opcode numbers 0x6C–0x6F are free and are the proposal for D1–D4. The final
numbers belong to the BVM02 change. Following
[the no-compatibility rule until first release](BVM22-static-capability-tables.md#after-the-first-release),
none of this keeps an old path.

`MAX_LOCALS` = 8 is tight for `sensor-log` (two calibration buffers, two
handles, the loop counter, the threshold and its flag, the schedule start
and `t_fine`: nine).
If the assembled module does not fit, the choice is between raising
`MAX_LOCALS` and recomputing from the calibration buffers; that is decided in
the BVM02 change, with the measured cost of each.

## Pin interrupts: what has to exist

Feature bit 20 `pin_interrupts` is reserved in BVM22 with no call and no HAL
trait. The interrupt variant needs all of this.

**Model.** The VM stays single-threaded. An interrupt never runs bytecode.
The port's interrupt handler only sets a latch for its pin: a pending flag,
a saturating `u16` edge count and the cycle counter at the first edge. A
program waits for the latch with a waiting call. This is "wait for an
event", not an asynchronous handler, so the VM, the budget rules and
ejection keep their shape.

**Calls** (proposed ids; final in the BVM02 change).

| Id | Name | Args | Returns |
| --- | --- | --- | --- |
| 0x05 | `gpio.irq_arm` | `handle`, `edge: u8` (1 rising, 2 falling, 3 both) | `unit` |
| 0x06 | `gpio.irq_wait` | `handle`, `timeout_ms: u16` | `u32`: 0 on timeout, else edges latched since the last wait (more than 1 means some were not seen one by one) |
| 0x07 | `gpio.irq_disarm` | `handle` | `unit` |

A module that calls any of them must set module flag bit 1
(`program_uses_events`); the validator refuses it otherwise, so a module
that waits on events says so in its header.

**HAL trait.** `PinInterruptHal` with `irq_arm(token, edge)`,
`irq_wait(token, timeout_ms) -> Result<u32, HalError>` and
`irq_disarm(token)`, no default bodies, named in `features!` as
`pin_interrupts`. Its release arm is `irq_disarm`, run on every event
BVM22's release table lists. Closing a GPIO handle disarms it first.

**Board-side checks.** The board does not trust the host's `admit`:

- `irq_arm` refuses, with `InvalidPin` and no hardware touched, a pin whose
  compiled-in `interrupt` flag is clear (D9), a reserved or transport pin, and
  a handle not opened as an input;
- `irq_wait` or `irq_disarm` on a handle that is not armed is a defined
  error (`UnsupportedMode`), not a wait for ever and not a no-op;
- arming clears the latch, so an edge from before the arm is never
  reported;
- BVM22's fault-stop hook masks every pin interrupt before it stops.

**Edge storms.** The handler counts edges per pin. After 256 edges since the
last `irq_wait`, it masks its own pin and sets an overflow flag; the next
`irq_wait` reports the saturated count and unmasks. So a storm costs at most
256 handler entries between two waits, and the main loop keeps running. When
a program stops: a halt without keep, a fault, `STOP` and `RESET_VM` disarm
every pin through release. A halt with keep, or a paused background slice,
leaves armed pins armed, and the storm mask still applies to them.

A fake edge source replaces the port's handler, so a host or
simulated-peripheral F18 cannot show that a port masks. F18 therefore also
runs on the wire for every port that sets `pin_interrupts`: the stimulus
RP2040 drives a real input pin of the board under test, from its PIO, at
1 MHz edge rate or more. It has two phases, each with its own program:

1. **Mask.** The program arms the pin, then sleeps (`sleep_ms(100)`) while
   the stimulus sends a burst of at least 1,000 edges, then calls
   `irq_wait` once. That call must return exactly 256: the handler masked
   the pin at 256 and counted nothing after. A port that never masks also
   saturates its count, but not at 256.
2. **Answer.** The program is a background loop of `gpio.irq_wait(in, t)`
   with `t` ≤ 10 ms, under a sustained storm for 10 s. During the storm the
   board answers `STOP` to that program within 100 ms. Provisional: once
   the board's `STOP` time without a storm is measured, the limit becomes
   that time plus 10 ms if lower, and is never raised. The limit applies
   to this program only; a program in a 65.535 s `sleep_ms` cannot answer
   in 100 ms, storm or not.

The qualification image that runs F18 may set the `pin_interrupts` bit. No
shipped image of a port sets it until F18 has passed on the wire.

**Runtime.** `gpio.irq_wait` is a waiting call, so it is a check point
under BVM03's budget rules, and it waits at most `timeout_ms`, which is
within `MAX_CALL_SLEEP_MS`. The latch is fixed-size per pin; an edge storm
saturates the count and cannot grow anything. The handler is the only
writer of the latch. `irq_wait` reads and clears it inside a critical
section. For the benchmark, `irq_wait` spins on the latch rather than
sleeping the CPU, in every deployment, so wake-up time from sleep does not
enter the latency.

**Host.** `admit` follows each handle passed to `gpio.irq_arm` back to the
`gpio.open` that made it, by the same forward analysis it uses for typed
pins, and requires the host table's `interrupt` flag for that pin. A
handle it cannot trace makes the call site Unknown. On the Uno R4 WiFi
the descriptor marks D2 and D3 only; any other pin needs the RA4M1 IRQ map
checked first.

**Ejection.** `native_c` accepts the three calls on constant pins and
requires every armed pin to be disarmed at every exit, as it does for open
handles. Hooks: `bvm_hook_irq_arm`, `bvm_hook_irq_wait`,
`bvm_hook_irq_disarm`.

**Ports.** ESP32: the GPIO interrupt service. Pico: `IO_IRQ_BANK0` through
`rp2040-hal`, already a dependency. Uno R4: the ICU on an IRQ-capable pin.

## Measurement

### Hooks for buses, converters and reports

The bench-core hooks are the measurement module every build calls. They
gain one hook per call, each timed on entry and exit as today:

```c
int32_t bvm_hook_i2c_open(uint16_t bus);
int32_t bvm_hook_i2c_close(uint16_t bus);
int32_t bvm_hook_i2c_transfer(uint16_t bus, uint16_t addr,
                              const uint8_t *w, uint8_t wlen,
                              uint8_t *r, uint8_t rlen);   /* write, read, or both */
int32_t bvm_hook_spi_open(uint16_t bus);
int32_t bvm_hook_spi_close(uint16_t bus);
int32_t bvm_hook_spi_transfer(uint16_t bus, uint16_t cs,
                              const uint8_t *w, uint8_t wlen,
                              uint8_t *r, uint8_t rlen);
int32_t bvm_hook_adc_read(uint16_t pin);                  /* 0..65535, or < 0 */
int32_t bvm_hook_pwm_write(uint16_t pin, uint16_t duty);
int32_t bvm_hook_emit(uint16_t id, uint32_t value);
```

A negative result is the error: −1 refused (pin, bus or mode), −2 NACK,
−3 timeout, −4 bus stuck, −5 other board fault. `i2c.write_u8`,
`i2c.read_u8`, `i2c.write` and `i2c.read` lower to `bvm_hook_i2c_transfer`
with one side empty. A write-then-read uses a repeated START with no STOP
between (BVM02 says "write-then-read" without saying which; the BVM02
change states it, and the analyzer checks it).

The hooks reach the hardware through new port functions in
`core/bench_port.h`: `port_i2c_xfer`, `port_i2c_recover` (bus clear: up to
nine SCL pulses, then STOP), `port_spi_xfer`, `port_adc_read`,
`port_pwm_write`, and `port_sync(level)` for the analyzer marker. Each port
states its longest I²C and SPI wait, BVM03's `T`, in its board facts
(`i2c_timeout_us`), and its bus functions must return within it.

The hook times the whole call, so it includes the driver (the Arduino
`Wire` and `SPI` libraries on the ESP32 and Uno R4, `rp2040-hal` on the
Pico). The analyzer gives the time on the wire. Ports whose driver allows
it may also stamp the cycle counter at START and STOP; those stamps are
reported as optional, labelled, and not used for cross-board comparison.

Release is the program's own image's job in every deployment: the VM's
`release_all`, or the generated release in ejected C
([D7](#what-ejected-c-must-prove-or-check-d7)), or the hand-written C's own.
The hooks track what is open only to check it: after every run, anything
still open or driven fails the trial.

`T` bounds the whole transaction, including any `port_i2c_recover` it
triggers. Each port configures its driver's timeouts explicitly; an
Arduino `Wire` left at its defaults can block without one, and clock
stretching on every byte adds up across a transaction, so the timeout covers
the transaction, not one byte. A driver return code the port does not know
maps to a fault, never to success. No wall-time claim is made for a port
until F5–F7 pass on the wire with the emulated target.

### Trace format

Events stay 12 bytes; payloads go into a byte arena beside them
(`BENCH_PAYLOAD_MAX`, 1,024 bytes on the Uno R4, 4,096 elsewhere; an
overflow is counted and invalidates the trial, as an event overflow does).

| Kind | Event | `pin` | `arg` | Extra fields on the text line |
| ---: | --- | --- | --- | --- |
| 6 | `EV_NOW` (changed) | 0 | 0 | `v=<ms returned>`, so the oracle can check each sleep argument |
| 8 | `EV_I2C` | bus | address | `w=<hex> r=<hex>` |
| 9 | `EV_SPI` | bus | CS pin | `w=<hex> r=<hex>` |
| 10 | `EV_ADC` | pin | sample | |
| 11 | `EV_PWM` | pin | duty | |
| 12 | `EV_EMIT` | 0 | event id | `v=<u32>` |
| 13 | `EV_BUS_FAULT` | bus | address or CS | `e=<code> w=<hex>` (bytes sent before the failure, if the driver says) |
| 14 | `EV_READ_RUN` | pin | level | `n=<repeats>` |
| 15 | `EV_IRQ` | pin | edges | `c=<cycle stamp of first edge>` |
| 16 | `EV_RELEASE` | pin or bus | what was released (handle, drive, interrupt, bus recovery) | |
| 17 | `EV_READBACK` | pin | direction, pull and function-select read back from the pin's registers after release | |
| — | `EV_I2C_OPEN`/`CLOSE`, `EV_SPI_OPEN`/`CLOSE` | bus | 0 | |

`analyze.py` and `oracle.py` read the new kinds. Old traces need not parse
(BVM22's no-compatibility rule).

### Measures common to all workloads

As BVM20: effect region, call region, effect gap, footprint, stack,
iteration latency. Added: hook time by call kind, the gap before and after
each bus call, and per-workload measures listed with each workload.

Bus calls go through the runtime's `call_extended`, whose frame holds byte
buffers ([lesson](../../lessons.d/a-match-dispatcher-s-stack-frame-is-sized-for-its-largest-arm.md)).
The Uno R4's painted-stack report must therefore come from runs of these
workloads, not from BVM20's.

### Logic analyzer cross-check

Board timestamps are device-instrumented. The analyzer is the external
instrument that checks them, and the only measure of time on the wire and
of edge-to-edge latency.

**Channels.** Per workload at most 8 signals are needed:

| Signal | sensor-log | imu I²C | imu SPI | adc-filter | irq-latency |
| --- | :---: | :---: | :---: | :---: | :---: |
| sync marker | ✓ | ✓ | ✓ | ✓ | ✓ |
| SCL / SDA | ✓ ✓ | ✓ ✓ | | | |
| SCK / COPI / CIPO / CS | | | ✓ ✓ ✓ ✓ | | |
| IMU INT1 (later) | | | ✓ | | |
| threshold / mirror output | ✓ | | | | ✓ |
| PWM | | | | ✓ | |
| stimulus | | | | | ✓ |

Eleven signals in all. With 16 channels every probe stays attached while
the workloads change, so a probe is not moved between cells; with 8 it must
be.

**Sample rate.** The fastest thing to resolve sets it.

| Board | CPU clock | Cycle | Analyzer samples per cycle at 100 MS/s |
| --- | ---: | ---: | ---: |
| ESP32 DevKit V1 | 240 MHz | 4.17 ns | 0.42 (one sample = 2.4 cycles) |
| Raspberry Pi Pico | 125 MHz | 8 ns | 0.8 |
| Uno R4 WiFi | 48 MHz | 20.8 ns | 2.1 |

- SPI at 8 MHz has a 62.5 ns half period. A decoder needs at least two
  samples per half period, so 32 MS/s is the floor; 100 MS/s gives six.
- Effect gaps of ejected and hand-written C are hundreds of nanoseconds on
  the ESP32 (hook bookkeeping included). Resolving 0.5 µs to 2% needs a
  10 ns sample: 100 MS/s.
- I²C at 400 kHz, PWM duty and millisecond jitter need far less.

So: at least 100 MS/s at the channel count in use, inputs tolerant of 5 V
(the Uno R4's headers), a threshold that reads both 3.3 V and 5 V logic.
Per-workload rates: `sensor-log`, `imu-burst` over I²C and `adc-filter` at
25 MS/s; `imu-burst` over SPI and `irq-latency` at 100 MS/s. Each trial is
captured on its own, so buffer depth is per trial (the longest is
`sensor-log`, 1 s: 25 M samples).

**Tooling.** Captures are scripted with an open capture tool that has a
command-line interface and protocol decoders (sigrok's `sigrok-cli` is the
reference: `i2c`, `spi` with the board's recorded CPOL/CPHA, `pwm`).
`analyzer_align.py`, Python with no packages like the rest of the bench,
reads the decoded export. The raw capture and the export go into the run
directory under `raw/analyzer/`, and their SHA-256 into `environment.txt`.
Only the export is published by default ([the wiring record](#the-wiring-record)).

**Aligning analyzer time with board cycles.** The two clocks are
independent and drift (tens of ppm, which is tens of microseconds per
second), so one offset is not enough.

1. Before the first hook of a trial, the bench core drives the sync pin
   with a short header: a start pulse and the trial number as 8 bits of
   short and long pulses. Then one rising edge marks the start; a falling
   edge after the last hook marks the end. The core records the cycle
   counter before and after each of those two writes. This is bench-core
   code, the same in all four deployments, and outside the measured region.
2. At the start of each analyzer session, a calibration run makes 1,000
   sync edges at known cycle intervals. It gives the latency and spread of
   `port_sync` on that board.
3. For each trial, a two-point fit from the start and end edges maps cycles
   to analyzer time (offset and rate). Each edge's uncertainty is its
   before–after window plus one sample period.
4. Every GPIO write that changed the level must show its edge inside its
   hook window `[t_in, t_out]` mapped to analyzer time, widened by that
   uncertainty. Every decoded bus transaction must lie inside its hook
   window, and its bytes (address, R/W, data, ACK/NACK) must equal the
   trace's. A write-then-read must show a repeated START.
5. The match is one to one inside the sync window. Every edge on an output
   channel, every decoded transaction and every PWM duty change between the
   start and end marks must belong to exactly one trace event, and every
   trace event that should appear on a wire must have exactly one. An
   unexplained edge or transaction fails the trial. Only a channel whose
   role in the wiring record is `stimulus` may be excluded; the
   `wiring.json` schema allows no other excluded role, and
   `analyzer_align.py` refuses a capture that excludes any other channel.
6. Outside the window the outputs must be quiet. Any edge on an output or
   bus channel anywhere in the capture, other than the sync header and the
   matched events, fails the trial. Release is part of the window: every
   release action (each handle closed, pin undriven, bus recovered) is a
   trace event (`EV_RELEASE`, kind 16, `pin` = the pin or bus), emitted by
   the port function that performs the release, not by its caller, and the end
   mark comes after the last of them, so the edges release makes are
   matched like any other. After the end mark: every output the workload
   used is undriven, the I²C lines are both high (bus idle), and every SPI
   CS is high, until the capture ends.

   An analyzer cannot tell an undriven line from one driven to the same
   level. So the output and PWM lines (GPIO2 / GP2 / D2 and D9) each get a
   100 kΩ pull-down to ground, and each workload's last effect on them
   drives them high (a final `gpio.write(out, true)`, or `pwm.write(pin,
   0xFFFF)`), which is part of the oracle's structure. Release then shows
   as a falling edge matched to its `EV_RELEASE`, and a line still high
   after the end mark was never released. Pull-downs, not pull-ups: GPIO2
   on the ESP32 must not be pulled high at boot, or the board cannot enter
   its serial bootloader.

   The limit: through the pull-down, a line driven low looks the same as an
   undriven one, so a port that writes 0 or duty 0 instead of releasing
   passes this check. Likewise a released CS reads high through the
   breakout's own pull-up, the same as an idle driven CS. The analyzer
   shows only that the line left its last driven level at the right time.
   Proof that outputs, PWM and CS are undriven is this specification's
   read-back check: after release, the bench image reads back the
   direction, pull and function-select registers of every output, PWM and
   CS pin the workload uses, and reports each as one `EV_READBACK` (kind
   17) after the last `EV_RELEASE`. The pins checked are those the board's
   wiring table assigns to the workload, never a list taken from the
   trace. A missing or duplicate record, or a pin not in the safe
   (undriven input) state, fails the trial. BVM22 P10 covers only the
   runtime's release bookkeeping, against a recording fake; it reads no
   registers.

**Negative controls.** The read-back check must reject a port that drives
a line low instead of releasing it, and a trace with one `EV_READBACK`
record dropped or duplicated. The cross-check must reject: a trace with one bus
byte changed; a GPIO edge moved outside its window; a fit with the rate
error set to 200 ppm; a trial number that does not match; a STOP where a
repeated START belongs; a capture with one extra transaction; a capture
with one extra edge on an output channel; an edge on an output channel
before the sync header and one after the end mark; a wiring record that
excludes a non-stimulus channel; a sync window or fit residual just over
its cap ([Tolerances](#oracles)).

## Oracles

The rule from BVM20 stands: a trial matches the oracle exactly or is a
failure, never dropped. Sensor values change from sample to sample, so the
oracle does not predict them. It checks structure, arithmetic and timing
bounds from what the trace recorded.

| Workload | Structure | Arithmetic, from the trace's own bytes | Timing bounds |
| --- | --- | --- | --- |
| `sensor-log` | The init sequence with exact write bytes; per sample: trigger `[F4 25]`, `SLEEP(10)`, 1..K status reads (all but the last with `measuring` set, `SLEEP(1)` between), an 8-byte read at 0xF7, three emits, one GPIO write, then a sleep; after the last sample, exactly one final `gpio.write(out, true)` and no other write. Exact handles, addresses, lengths. On hardware runs, exactly S compensated samples: any `emit(4)` fails the trial | T, P, H of every sample equal the oracle's compensation of the recorded raw and calibration bytes, exactly. The GPIO level equals `T > thr`, with `thr` the first valid sample's T. The return value equals the count | Each sleep argument equals the deadline minus the recorded `now_ms` value. Each sleep hook lasts at least its argument and less than argument + 1 ms + the port's stated slack. Lateness above `P` is a late sample |
| `imu-burst` | Init writes exact; `N` reads of 12 bytes at 0x22 (I²C `w=[22]`, SPI `w=[A2]`) | The two sums equal the oracle's sums of the recorded bytes | None beyond completion |
| `imu-paced` | As above, each read preceded by 1..K status reads, the last with `XLDA` set | As above | None; the read intervals are a measure |
| `adc-filter` | One initial ADC read with no write, then `N` ADC reads each followed by one PWM write; then exactly one final `pwm.write(pin, 0xFFFF)` and no other write | Every duty before the final write equals the oracle's filter over the recorded samples (the final 0xFFFF is excluded from that check); final emit and return value equal | Paced variant: as `sensor-log`'s sleeps |
| `irq-latency` | Polling: each output write follows a read run that ended in a level change, and its level equals the new input level. Interrupt: each output write follows an `irq_wait` with `n` ≥ 1 and a read, and its level equals that read. Both: 64 such writes, then exactly one final `gpio.write(out, true)` and no other write | — | Lap limit not reached; analyzer: every stimulus edge has a following output edge before the next stimulus edge, otherwise a missed edge |

The oracle also flags, without failing the trial: readings outside the
part's range (−40–85 °C, 300–1100 hPa, 0–100 %RH), identical raw bytes
on every sample (a frozen sensor), and an ADC stuck at a rail. Those point
to wiring or a part, not to a deployment. Every flag is listed per trial in
`summary.md` and `summary.json`, and a run with any flag cannot have status
"Complete"; its status names the flags.

**Tolerances.** Everything the oracle computes from the trace is compared
exactly. The only tolerances are these, each stated once in `oracle.py`
with its reason, and each with a negative control just outside it. A
measurement may lower a provisional number, never raise it.

| Quantity | Tolerance |
| --- | --- |
| Floating-point cross-check of T, P, H | \|integer − float\| at most 0.02 °C, 3 Pa, 0.01 %RH. Provisional: F14's plausible-calibration cases measure the largest difference; the cap becomes twice that if lower, and never rises above these values |
| Sleep duration | At least the argument; at most argument + 1 ms + the port's stated slack, and that slack is capped at 1 ms; a port that needs more fails the bound |
| Sync before–after window (`port_sync` latency) | At most 1 µs on the ESP32 and Pico, 3 µs on the Uno R4. Provisional until step 2's calibration run measures it; a trial whose sync window exceeds the cap fails |
| Analyzer fit residual | After the two-point fit, every calibration-run sync edge lies within its window's midpoint ± (half window + 50 ns). Provisional; a trial or session over the cap fails |
| Analyzer alignment | One sample period plus the edge's before–after window plus the fit residual, each within the caps above |

**Replay: the same inputs into all four builds.** On hardware each trial
reads different sensor values, so outputs cannot be compared across
deployments directly. So one hardware trial's bytes-read and analog
samples per workload and board are recorded, then replayed, by the fake
device models in replay mode, into all four builds, on the host and on the
board ([below](#fakes-first)). The four traces must be identical apart
from the fields listed as ignored: `t_in`, `t_out`, the values returned by
`time.now_ms` and the sleep arguments derived from them, and the repeat
counts of `EV_READ_RUN`. A replay must also be non-empty and must consume
every recorded input; a replay that ends early, asks for an input the
recording lacks, or leaves inputs unread fails. Negative controls: a
replay with one input dropped, one extra, and one changed byte. Replay is the
strongest fidelity check, and it uses real calibration constants and real
noise.

## Fakes first

All four workloads are written and tested before any sensor arrives. Faults
are injected below the HAL, in the device and the bus, so the HAL's error
mapping, the runtime's release and the program's checks are all exercised,
not just an injected `HalError`.

### Where they live

A new library crate, `code/packages/rust/board-vm-fake-peripherals`:

- `no_std`, no allocation, no host services. Time comes in as an argument
  (`now_us`); nothing reads a clock, the environment or a file. Its
  `required_capabilities.json` declares none.
- Traits `I2cTarget` (address match, write bytes, read bytes, with ACK/NACK
  and stretch per byte) and `SpiTarget` (one transfer with CS).
- `FakeBus`: routes transactions by address or CS, implements wire-level
  behaviour (address ACK, register pointer and auto-increment, repeated
  START, clock stretching as elapsed time, a lock-up state machine that
  releases after up to nine SCL pulses) and applies a `FaultPlan`. It
  **implements no HAL trait**. It exposes its own narrow bus trait (I²C
  write, read and transfer, ADC sample, PWM duty, GPIO level; and, for this
  document's workloads, one SPI transfer with CS and the edge sources) over
  `I2cTarget` and `SpiTarget`, so it needs nothing from BVM22. A thin
  adapter implements each port's existing `*Backend` trait (`Esp32Backend`,
  `PicoBackend`, `UnoR4Backend`) over it; that is the only place HAL types
  appear. An earlier revision said `FakeBus` implements BVM22's `I2cHal`
  and `SpiHal`; BVM26, which shares this crate, corrected it, and the crate
  must not wait for BVM22's per-feature traits.
- A GPIO or PWM output has **three states**, high (or a duty), low and
  undriven, and every release is recorded with the output's history; the
  trait therefore has release operations as well as writes (BVM26).
- Device models: `Bme280` and `Lsm6dsox` (and `Adxl345` if the fallback
  part is bought), each a register map with reset values, chip id,
  calibration bytes, measurement timing (`measuring` set for the
  oversampling-dependent time after a trigger; `XLDA` at the ODR) and a
  scripted raw-value source.
- `AnalogSource` (constant, ramp, seeded noise, rails, replay) and
  `EdgeSchedule` (seeded intervals, storms, bounce, replay).
- `FaultPlan`: each fault fires at a chosen transaction index, once or for
  ever, as the bench's serial `Faults` do, so every test is deterministic
  and can also show recovery. BVM26 adds a second way to choose: by address
  and register.
- BVM26 adds parts to this crate rather than making a second one: `Button`
  (seeded bounce), `Led` (history) and a **scripted part** (a register map
  with reset values, or an expected-transaction → reply script). Every part
  takes a `FaultPlan`.

The crate is injected, never reached for: the bench's `RecordingHal` takes a
`FakeBus` as a parameter, through the narrow trait above, and nothing in the
crate chooses a backend. BVM26's virtual board (`board-vm-virtual`) is the
second user: the firmware's own HAL adapters over a backend over `FakeBus`.
BVM26 says that no firmware image links these crates. That holds for
everything BVM26 builds and for every product, ejected and embedded image;
the one exception is this document's own `sim-peripherals` bench image,
which links `board-vm-fake-peripherals` on the board and is fenced by the
checks below.

**Keeping fakes out of real images.**

- The firmware's `sim-peripherals` feature is off by default and exists
  only in the bench fixture's firmware, not in a board's product firmware.
- A check in `check.sh` fails if any image other than a `sim-peripherals`
  bench image, and in particular any ejected or embedded image, links
  `board-vm-fake-peripherals` (by dependency graph and by symbol).
- A `sim-peripherals` image says so in its boot line (`sim_peripherals=1`);
  every other bench image says `sim_peripherals=0`. The value comes from the
  same `cfg` that routes the `port_*` bus functions to `FakeBus`, through a
  symbol linked only in that case, so the field cannot disagree with the
  routing; `check.sh` asserts the field against the linked symbol for every
  image it builds. `analyze.py` takes the evidence class from that field and
  fails closed: the whole run fails unless every intact boot chunk carries
  the field, with exactly `0` or `1`, and all of them agree.
- Fault and replay control (choosing a `FaultPlan`, loading a replay) exists
  only in bench images, as bench text commands; it is not a Board VM
  protocol message and is not reachable from a program.

### Four places the same models run

| Where | What it exercises | Evidence class |
| --- | --- | --- |
| Host, Rust: `RecordingHal` with a `FakeBus` | The VM, the runtime's release, the modules | simulated |
| Host, C: `host_check.c` links a static library exporting the `port_*` bus functions over the same `FakeBus` | Ejected and hand-written C, the shared hooks, with UBSan | simulated |
| On the board: the firmware library built with a `sim-peripherals` feature routes the `port_*` bus functions to `FakeBus` | All four deployments on the real CPU, the trace and wire format, the stack and memory budget; replay of hardware captures | device-instrumented, simulated peripheral |
| On the wire: a spare RP2040 runs the device models as a real I²C/SPI target (PIO-driven, so it can NACK, stretch and hold SDA low on command). It drives SDA and SCL open-drain only, never high, and the real sensors are disconnected from that bus while it is attached | The ports' real drivers and their error mapping, which no other stage reaches; real bus timing with injected faults | device-instrumented and physically observed |

The first three need no new hardware. The fourth is optional and comes
last.

### Fault matrix

For every fault: inject it, assert the handling, assert the recovery.
"All builds" means the four deployments must give the same result.

| # | Fault (injected at) | Expected handling, all builds | Recovery asserted |
| --- | --- | --- | --- |
| F1 | No device: address NACK on the first transaction (bus) | Fault at that call, `BusNack` (D6); `EV_BUS_FAULT` with the address; no GPIO effect after it | Release closes the bus and runs bus clear; with the device present, the next trial matches the oracle |
| F2 | Data byte NACK during a register write (device) | Fault at that call, `BusNack`; bytes sent before it recorded | As F1 |
| F3 | Transient NACK at sample `k` (bus, once) | Trial faults at sample `k`; the `k` earlier samples' events are intact | Next trial complete and matching |
| F4 | Clock stretch within the port's `T`, e.g. 500 µs per byte (device) | No fault; trial matches the oracle; hook time grows by the stretch | — |
| F5 | Clock stretch beyond `T` (device) | `BusTimeout`, and the hook returns within `T` plus a stated margin: no hang | Bus clear observed by the fake; next trial matching |
| F6 | Bus lock-up: device holds SDA low until clocked out (bus) | `BusStuck` or `BusTimeout` within `T` | The fake sees ≤ 9 SCL pulses and a STOP from `port_i2c_recover`, releases SDA; next trial matching |
| F7 | SDA stuck low for ever (bus) | Every trial faults within `T`; the host stops the run as "bus stuck" after 3 such trials instead of spending 30 timeouts | Run status `failed` with that reason |
| F8 | Wrong chip id: BMP280 (0x58), 0x00, 0xFF (device) | Returns `E_CHIP_ID` with no further bus traffic | Correct device: next trial matching |
| F9 | Blank calibration: all 0x00 or all 0xFF (device) | Returns `E_CALIB`; no division by zero, no UB (UBSan clean) | — |
| F10 | `measuring` or `im_update` never clears; `XLDA` never sets (device) | Returns `E_TIMEOUT` after exactly K polls | Next trial matching once cleared |
| F11 | `adc_T` = 0x80000 for one sample (device) | `emit(4, k)` for that sample, no GPIO write, loop continues | Following samples normal |
| F12 | Frozen sensor: same raw bytes every sample (device) | Trial matches the oracle | Analysis flags "frozen sensor" |
| F13 | SPI MISO stuck high or low (bus) | `WHO_AM_I` mismatch: `E_CHIP_ID` | — |
| F14 | Random calibration and raw values, seeded, 10,000 cases (device) | Module, ejected C, hand-written C and oracle agree on every value; UBSan clean | — |
| F15 | ADC at a rail; ADC error (source; HAL) | Rail: matches oracle, analysis flags it. Error: fault at that call | Next trial matching |
| F16 | PWM write error (HAL) | Fault at that call | Next trial matching |
| F17 | Sleep overshoots by 5 ms (fake clock) | The oracle's timing bound reports a port timing fault: a negative control for the bound | — |
| F18 | Edge storm: 1,000 edges while busy; bounce; edge during disarm; a sustained storm for 10 s at ≥ 1 MHz edge rate (edge source; on the wire, the stimulus RP2040 on a real pin, required for every port that sets `pin_interrupts`) | Mask phase: after a burst of ≥ 1,000 edges during `sleep_ms`, the next `irq_wait` returns exactly 256; no growth; no edge after disarm is reported; answer phase: during a 10 s storm the board answers `STOP` to an `irq_wait` loop (`t` ≤ 10 ms) within 100 ms (provisional; both phases are in [Pin interrupts](#pin-interrupts-what-has-to-exist)) | Next trial matching |
| F19 | One trace byte or level corrupted (recorder) | Oracle rejects the trial: a negative control for the oracle | — |

F1–F18 run in all four places that apply (F5–F7 on the wire only with the
emulated target). The emulated target adds what only real wires show: each
port's driver must map its library's return codes to the right D6 kind, and
must honour `T`.

## Wiring

### Per board

| Role | ESP32 DevKit V1 | Raspberry Pi Pico | Uno R4 WiFi |
| --- | --- | --- | --- |
| Logic level | 3.3 V, not 5 V tolerant | 3.3 V, not 5 V tolerant | 5 V headers; Qwiic is 3.3 V |
| Output (threshold, mirror) | GPIO2 (blue LED) | GP2 (+ LED) | D2 (+ LED) |
| Stimulus input | GPIO4 | GP4 | D3 (IRQ-capable), through the translator |
| I²C, bus id | GPIO21 SDA, GPIO22 SCL, bus 0 | GP8 SDA, GP9 SCL (I2C0), bus 0 | Qwiic connector, `Wire1`, bus 1 |
| SPI SCK / COPI / CIPO / CS | GPIO18 / 23 / 19 / 5 | GP18 / GP19 / GP16 / GP17 (SPI0) | D13 / D11 / D12 / D10, through the translator |
| IMU INT1 (interrupt variant only) | GPIO27 | GP15 | D3 shared with the stimulus by jumper, unless the IRQ map allows another pin |
| ADC | GPIO34 (ADC1, input only) | GP26 (ADC0) | A0 |
| PWM | GPIO2 | GP2 | D9 |
| Sync marker (bench-reserved) | GPIO25 | GP14 | D7 |
| Pot supply | 3V3 | 3V3 | 5V (A0 reference is 5 V by default; recorded) |
| 100 kΩ pull-down (release check) | GPIO2 | GP2 | D2, D9 |

BVM20's pins 2 and 4 keep their roles. GPIO5 on the ESP32 is a boot strap
pin; as an idle-high chip select it is at the right level for boot, and the
host's strap warning is expected.

### Levels and the Uno R4

- Never connect a 5 V signal to an ESP32, Pico or sensor pin.
- The sensors are 3.3 V parts on breakouts with their own regulator.
  ESP32 and Pico power them from 3V3.
- On the Uno R4 WiFi, I²C uses the Qwiic connector, which is 3.3 V on the
  second bus: no shifting. Both sensors chain on it (BME280 0x76/0x77,
  LSM6DSOX 0x6A/0x6B: no clash).
- The Uno R4's SPI, the stimulus input and INT1 are on 5 V headers. They go
  through a push-pull level translator: 5 V to 3.3 V for SCK, COPI and CS;
  3.3 V to 5 V for CIPO, INT1 and the stimulus. A 3.3 V output may be below
  the RA4M1's input-high threshold at 5 V supply; check the datasheet's
  `VIH` for those ports rather than rely on it. Auto-direction translators
  misbehave with strong pull-ups on their lines; a breakout's pull-up on CS
  or INT may force a unidirectional translator instead. Decide when the
  breakout is chosen. A MOSFET-and-resistor shifter is too slow for 8 MHz
  SPI.
- The analyzer probes the board side, and its ground goes to each board's
  GND. The stimulus board shares that ground.
- Never let two push-pull outputs drive one line. INT1 and the stimulus
  are both push-pull: where they share an input (D3 on the Uno R4), only
  one is connected at a time, and the wiring record says which. A line that
  could ever have two drivers gets a series resistor (1 kΩ) on each, or the
  sources are set open-drain with one pull-up.

### Pull-ups

STEMMA QT/Qwiic breakouts carry their own I²C pull-ups, typically 10 kΩ to
3.3 V; two breakouts on one bus make about 5 kΩ. Fast mode (400 kHz)
allows 300 ns rise time. With 5 kΩ that holds only below about 70 pF of
bus capacitance (rise ≈ 0.85·R·C), so cables stay short (50–100 mm) and
analyzer leads add to it. If decoding shows errors at 400 kHz, fit 4.7 kΩ
or 2.2 kΩ to 3.3 V and record it. Rise time itself needs an oscilloscope,
which is optional.

### The wiring record

Each run directory gets `wiring.json`, written by the operator before the
run and never edited after it:

- board id and board-facts hash;
- every connection: signal, board pin label and number, part and part pin,
  and the path (direct, Qwiic, translator channel);
- every part: role, part class, breakout as labelled, expected chip id,
  bus address, supply voltage, pull-up values;
- translator, stimulus board, analyzer class, channel map, threshold and
  sample rate per workload.

The file has a strict schema, checked in beside `bench.py`: a version, the
fields above with their types, and nothing else. An unknown key, a missing
field or a wrong type refuses the run.

Before the run, `bench.py` checks every connection against the host table:
an SDA or SCL pin must be on a route of that bus, an ADC pin must have ADC,
a stimulus pin must have the interrupt flag where the interrupt variant
runs, and nothing may use the sync pin. It also requires every signal the
selected workloads need to be present, and at most one driver on each
line. Then a self-check trial reads each part's chip id and the analyzer
must see the sync header. A failure stops the run before any measured
trial. `wiring.json` is hashed into `environment.txt`. It is on
`publish_copy.py`'s allowlist, and like every allowlisted file it goes
through that script's identifier scan, since an operator's free-text field
could hold one.

Raw analyzer captures stay private by default, like `bench.log`; the
decoded exports the analysis uses are published. A raw capture is
published only when exported on purpose and passed through the same scan.
Photos of the setup stay private: their metadata identifies the camera and
place, and the image can show the room. That is the recommendation for
open question 8, which stays open for the owner.

### Host table changes (D9)

| Board | Needed |
| --- | --- |
| ESP32 DevKit V1 | An I²C bus 0 route (GPIO21/22) and an SPI bus route (18/19/23, CS 5); the descriptor has no bus list today. PWM and interrupt flags per pin (the descriptor has neither field). GPIO25 reserved in bench images |
| Raspberry Pi Pico | I2C0 on GP8/GP9 and SPI0 on GP16–19 as routes (today only notes in the pin labels). Interrupt flags per pin. GP14 reserved in bench images |
| Uno R4 WiFi | Bus 1's Qwiic pins (26, 27) lie beyond `PIN_COUNT` = 20, which BVM22's release bitmap uses; either the bitmap covers them or the bus is released as one resource. D7 reserved in bench images. The IRQ map checked before INT1 uses any pin but D2/D3 |
| All | The hooks' pin policy (today pins 2 and 4 only) becomes the per-board allowlist generated from the wiring table |

## Bill of materials

Part classes, not shops. Buy cheap parts in threes so every board stays
wired: rewiring between runs is where wiring mistakes come from, and a run
is only replicable if its wiring is.

| Item | Requirement | Qty | Why |
| --- | --- | ---: | --- |
| Environmental sensor | BME280 (chip id 0x60) breakout: I²C, STEMMA QT/Qwiic, on-board 3.3 V regulator, I²C pull-ups, address jumper | 4 | `sensor-log`; 3 boards + 1 spare. Many "BME280" listings ship a BMP280; the chip-id check will refuse one |
| IMU | LSM6DSOX-class 6-axis breakout with STEMMA QT/Qwiic **and** SPI pins (CS, SDO/SA0, SCK, SDI) and INT1 broken out | 6 (3 minimum) | `imu-burst`, `imu-paced`. Two per board: one wired to I²C, one to SPI, no rewiring between cells |
| Logic analyzer | 16 channels (8 minimum); ≥ 100 MS/s at the channel count used (many units halve the rate as channels are added); 5 V-tolerant inputs; works with an open capture tool with CLI and I²C/SPI/PWM decoders | 1 | Shared; one board at a time. Rates and channel count reasoned in [Logic analyzer cross-check](#logic-analyzer-cross-check). A 24 MS/s 8-channel unit can do the I²C, ADC/PWM and millisecond checks but not 8 MHz SPI or sub-microsecond gaps |
| Spare RP2040 boards | Pico-class, with headers, plus USB cables | 2 | One stimulus generator for `irq-latency`; one emulated I²C/SPI target for hardware fault injection |
| Level translator | 8-channel push-pull (TXB0108-class), or a 74LVC/74AHCT unidirectional pair | 2 | Uno R4 SPI, INT1 and stimulus; 1 + spare |
| Potentiometer | 10 kΩ linear, breadboard-mountable | 3 (+2) | `adc-filter` |
| Photoresistor + 10 kΩ resistor | — | 3 | `adc-filter` variant with a moving input (optional) |
| LED + 330 Ω resistor | — | 6 | Visible output and PWM on the Pico and Uno R4 |
| Push button | 6 mm tactile | 3 | Manual demonstrations only |
| Breadboards | 830-point; plus two half-size | 3 + 2 | One per board stays built. The DevKit V1 is wide enough to cover a standard breadboard's rows; two half-size boards side by side fit it |
| STEMMA QT/Qwiic cables | QT to QT, 50–100 mm | 6 | Chains sensors; short keeps bus capacitance down |
| STEMMA QT to jumper cables | QT to male pins | 6 | The ESP32 and Pico have no Qwiic connector |
| Jumper wires | M-M, M-F, F-F, 10–20 cm | 1 pack each | — |
| Resistor kit | Including 2.2 kΩ, 4.7 kΩ, 10 kΩ, 100 kΩ | 1 | Pull-up adjustment, dividers, release-check pull-downs |
| Oscilloscope (optional) | ≥ 100 MHz, 2 channels | 0 | I²C rise time; not needed for any result here |

## Steps

| # | Step | Needs | Blocked on |
| ---: | --- | --- | --- |
| 1 | Owner approves this spec; the BVM02/BVM03/BVM22 changes for D1–D6 and D9 are written | — | — |
| 2 | D1–D6 implemented with tests and negative controls | code | 1 |
| 3 | `board-vm-fake-peripherals`: models, `FakeBus`, `FaultPlan`, the fault matrix on the host | code | 1 |
| 4 | Workloads assembled; `oracle.py` extended (BME280 forms, known-answer test); hand-written C; host check with UBSan; F1–F19 on the host | code | 2, 3 |
| 5 | D7: `native_c` admits the new calls; ejected C passes the host check | code | 2 |
| 6 | Bench core: hooks, trace kinds, payload arena, release after every run; ports: bus, ADC, PWM, sync functions and `T`; `sim-peripherals` images; all workloads in all four deployments on all three boards with simulated peripherals | the three boards (on hand) | 4, 5 |
| 7 | `irq-latency` polling, analyzer alignment and its negative controls; BVM20's `toggle`, `mix` and `pulse` re-checked by the analyzer as physically observed | analyzer, spare RP2040 | 6 |
| 8 | Wiring, `wiring.json`, self-check; live runs with real sensors | sensors, translator | 6 |
| 9 | Ejection and the full hardware runs: 30 trials, every deployment, workload and board; replay of one hardware trial per workload through all four builds on host and board | sensors | 8 |
| 10 | Analyzer cross-check of every workload | analyzer | 9 |
| 11 | Emulated target on the wire: F1–F7 against each port's real driver | spare RP2040 | 6 |
| 12 | D8 specified and built; `irq-latency` interrupt variant, the handler-floor yardstick, IMU INT1 variant | pin-interrupt support | 7 |

Steps 1–6 need nothing bought. Step 7 needs only the analyzer and a spare
RP2040, no sensors. Steps 8–10 wait for sensors. Step 12 waits for
interrupt support, not for hardware.

## Evidence classes

BVM20's three classes, with one qualifier:

- **simulated**: host runs with the fake peripherals;
- **device-instrumented, simulated peripheral**: the board measuring itself,
  with `FakeBus` behind its port. Real CPU, trace and memory; no real bus;
- **device-instrumented**: the board measuring itself with real parts;
- **physically observed**: the analyzer.

A result is labelled with exactly one. Hook times on a simulated peripheral
are not bus times and are never reported as such.

## What this does not measure

- Energy, and unit-to-unit spread: one unit of each board, as in BVM20.
- Sensor accuracy. The oracle checks the arithmetic and plausibility, not
  whether 23.41 °C is the room's temperature.
- Electrical edge quality (rise times, ringing): that needs an oscilloscope.
- Asynchronous handlers in bytecode: D8 deliberately avoids them.
- The on-board interpreters of BVM21 (MicroPython, Espruino). Their
  `machine.I2C`/`SPI` versions of these workloads are a later extension
  under BVM21's harness.

## Open questions for the owner

1. **IMUs: three or six?** Six lets each board keep one IMU on I²C and one
   on SPI. Three means rewiring between the I²C and SPI cells, with a new
   wiring record each time. Recommendation: six.
2. **Analyzer class.** 16 channels at ≥ 100 MS/s covers every check. An
   8-channel 24 MS/s unit is much cheaper and covers the I²C, ADC and
   millisecond checks only. Recommendation: the 16-channel unit.
3. **Two spare RP2040 boards** for the stimulus and the emulated target:
   approve?
4. **IR additions D1–D4 and D5's feature bit.** Approve them as BVM02 and
   BVM22 changes? Pressure would otherwise need 64-bit operations; the
   proposal takes the datasheet's 32-bit form instead.
5. **Typed bus errors (D6).** Approve adding `BusNack`, `BusTimeout` and
   `BusStuck` now, before the first release?
6. **Uno R4 SPI.** Measure SPI on the Uno R4 through a translator, as
   proposed, or report SPI on the ESP32 and Pico only?
7. **Timer resolution.** `sensor-log`'s jitter is dominated by
   `time.now_ms`'s 1 ms steps. Is that the loop to measure, or should a
   microsecond clock (`time.now_us`) be added first?
8. **Photos of the wiring** in published evidence (stripped of metadata),
   or private only? Recommendation: private only; the wiring record and
   the decoded captures carry what a replicator needs.
