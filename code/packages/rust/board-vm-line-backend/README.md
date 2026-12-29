# board-vm-line-backend

One Board VM backend for every board that can be described as pins, buses and
channels (BVM28). It holds every decision a board's hardware support has to
make; an image holds only register access.

## Where it sits

```text
board-vm-esp32 / board-vm-pico   pin table, BoardPolicy, backend trait impls
board-vm-line-backend            LineBackend, I2C recovery, RxRing
<image crate>                    the line traits over a chip HAL
```

## Using it

An image implements the line traits it needs on one type:

| Trait | For |
| --- | --- |
| `GpioLines`, `Clock`, `Watchdog`, `LinkPoll` | every backend |
| `I2cLine`, `I2cPins`, `CallGuard` | I2C |
| `AdcLine` | analog input |
| `PwmLines` | PWM |

and builds `LineBackend<Lines, Policy, ..>`. The last three type parameters are
the board crate's slot markers; the board crate implements its backend traits
for the combinations.

`LinkPoll` is where a USB image services its stack: the backend calls it from
every wait it owns. A UART filled by an interrupt implements it as nothing.

The `fakes` feature provides `fake::FakeLines`, which records every call and
can fail any of them, with or without the call taking effect first.

## Testing

```sh
cargo test -p board-vm-line-backend --features fakes
```
