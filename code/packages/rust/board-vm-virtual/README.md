# board-vm-virtual

The virtual Board VM board: run programs with no hardware. Spec: BVM26
section 6 ("Fakes and the virtual board").

## Where it sits

```text
host bytes -> DeviceStreamEndpoint -> BoardVmDevice -> Runtime
           -> UnoR4Board / Esp32Board / PicoBoard -> Backend (here)
           -> FakeBus (board-vm-fake-peripherals)
```

Everything above `Backend` is the code a board runs, with the buffer sizes the
firmware uses. Scenario files and `sim://` (BVM26 F2b and F2c) and the Elixir
simulator (F2d) are built on it.

## Usage

```rust
use board_vm_virtual::{Profile, SharedClock, VirtualBoard};

let clock = SharedClock::default();
let mut board = VirtualBoard::new(Profile::Esp32, clock.clone(), Default::default());
board.set_input(4, true).unwrap();

// Bytes exactly as they would go down a serial port: COBS frames.
let outcome = board.exchange(&[]).unwrap();
assert!(outcome.reply.is_empty());
assert!(outcome.events.is_empty());
```

`board.bus()` is the fake hardware: attach parts, connect buttons and analog
sources, set fault plans, and look at what a pin is doing.
`board.restart()` is the reset button.

## Scenarios

A board can be described as text: what is wired to it and what goes wrong.
The crate reads no file; pass the string.

```rust
use board_vm_virtual::{Options, SharedClock, VirtualBoard};

let text = "board uno-r4-wifi
i2c 0 0x76 bme280 seed=7 temperature_centi_c=2900..3100
adc A0 ramp 0..65535 step=256
fault i2c 0 0x76 nack register=0xF7 at=5";
let board = VirtualBoard::from_scenario(text, SharedClock::default(), Options::default()).unwrap();
```

The statements, keys and fault kinds are tabled at the top of
`src/scenario.rs`. Anything else is refused with its line number, and the
text is bounded (16 KiB, 256 lines, 512 bytes a line).

`fault clock lost at_ms=<t> until_reset|permanent` rehearses a cycle counter
that stops. From `t` a
program's `time.sleep_ms` (the wait still ends) and `time.now_ms` are board
faults, and the runtime's clock stands at `t`, so a report's `elapsed_ms`
stops growing. A reset clears that latch, and the last word, which must be
written, says what follows: with `permanent` the board has no running counter
and loses its clock again at once (what a real Uno R4 does); with
`until_reset` the restarted board's clock runs. From code,
`VirtualBoard::schedule_clock_loss` takes the same choice, and refuses a time
before the board last started.

On `esp32`, `pico` and `pico-w` the fault rehearses the HAL contract only:
their real ports cannot detect a lost clock.

A scenario must also be one a program could use. An I²C bus or a pin that the
profile's HAL will not open is refused when the text is loaded (`i2c` on
`esp32`; bus 2 or pin 20 on `uno-r4-wifi`), and so is an I²C
address outside 0x08 to 0x77.

## It is no kinder than a board

| Behaviour | Where it comes from |
| --- | --- |
| a module over 248 bytes is refused | the reply buffer, `wifi_firmware::SERVER_PAYLOAD_BYTES` |
| `uno-r4-wifi` does GPIO on D0 to D19 without pull-downs, writes only an output, and has I2C buses 0 and 1 | `board_vm_uno_r4::wifi_firmware`, which the firmware calls |
| `uno-r4-wifi` answers `CAPS_QUERY` with a board fault | its capability list does not fit the reply buffer |
| a failed I2C call is `invalid program` (`unsupported_mode`) | the firmware's `Wire` mapping |
| a stuck I2C bus: no reply ever again, outputs left as they are | no bound of `Wire`'s is verified on a board (`wifi_firmware::I2C_BOUND_MS`) |
| a restart loses the program and releases every pin | RAM |
| no DAC, SPI, UART, LED matrix or storage | they have no fake |

## Limits

One call serves at most 32 frames and `max_budget` instructions, at most 1 MiB
waits, and at most `max_events` events are kept. A board serves **one**
client: do not put it behind a server.

## What it cannot tell you

- `uno-r4-wifi` mirrors a firmware. `esp32`, `pico` and `pico-w` are
  unqualified profiles: a HAL adapter over fakes, offering GPIO and time only,
  and they may be kinder than a future port. Nothing run on them is evidence
  about a board; conformance claims rest on `uno-r4-wifi`.
- Which pins do PWM and ADC on the Uno R4, and the scaling of an ADC sample,
  are decided in the board's C bridge: unconfirmed here until H1.
- A `RUN` over `max_budget` gets no reply. That is this simulator's limit, not
  a board's.
- D13's status blinks are not modelled; no program can see them.
- Timing is virtual: instructions take no time, only sleeps and bus
  transfers do.
