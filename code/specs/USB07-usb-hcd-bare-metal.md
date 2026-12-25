# USB07 — bare-metal host controllers (specified only)

Parent: [PRN00](PRN00-composable-print-stack.md). Each implements the
`UsbHostController` trait of [USB05](USB05-usb-host-stack.md). Board access
follows the ownership rules of
[BVM14](BVM14-board-port-contract-and-qualification.md); targets are those of
[BVM06](BVM06-board-target-matrix.md).

Status: **specified only**. No crate, build entry, firmware or hardware-support
claim. Chip facts below come from vendor documentation as remembered and must be
checked against current datasheets before code is written.

## Purpose and layer

The lowest layer: move packets on real wires when there is no OS. One crate per
controller, each `#![no_std]`, depending on `usb-host-stack` (for the trait),
`usb-host-core` and `mono-clock`, and taking every board resource as an injected
**port trait**.

| Order | Crate | Controller | Reaches |
|---|---|---|---|
| 1 (default, pending confirmation) | `max3421e-hcd` | external chip on SPI | any board with SPI |
| 2 (default, pending confirmation) | `dwc2-hcd` | on-chip OTG core | ESP32-S2/S3, many STM32 |
| 3 | `rp2040-hcd` | on-chip | RP2040 boards (RP2350 to be assessed) |
| 4 | `pio-usb-hcd` | programmable I/O bit-banging | RP2040/RP2350 spare pins |

## Why MAX3421E first

It is a USB host controller in a separate chip, driven over SPI plus one
interrupt wire.

- **One driver for every microcontroller.** It asks a board only for SPI, an
  interrupt input and a reset output, which nearly every HAL has. It needs no
  clock tree, PHY or interrupt-controller knowledge.
- **It covers boards with no USB host at all**, including classic ESP32 and the
  ESP32-C3/C6, and the Arduino families.
- **The hard timing is in the chip**: packet framing, CRC, start-of-frame and
  handshakes.
- **A small, stable register model**, so a register-level fake is practical.
- **Full speed is enough** for the printer tested (12 Mbit/s, 64-byte packets).

Its limits: throughput is bounded by SPI, one root port, full and low speed
only, and it is an extra part to buy.

## Port traits

Narrow, injected, and owned by the HCD while it lives. An HCD never reaches for
a global peripheral.

```rust
pub trait SpiPort {                    // one chip-select held for the whole call
    type Error;
    fn transfer(&mut self, header: &[u8], write: &[u8], read: &mut [u8]) -> Result<(), Self::Error>;
}
pub trait InterruptLine { type Error; fn is_asserted(&mut self) -> Result<bool, Self::Error>; }
pub trait OutputLine   { type Error; fn set(&mut self, high: bool) -> Result<(), Self::Error>; }
pub trait Mmio32 {                     // a bounded register window, offsets checked
    fn read32(&mut self, offset: u32) -> u32;
    fn write32(&mut self, offset: u32, value: u32);
}
pub trait UsbPlatform {                // vendor glue for on-chip controllers
    type Error;
    fn power_and_clock(&mut self, on: bool) -> Result<(), Self::Error>;
    fn configure_phy(&mut self) -> Result<(), Self::Error>;
    fn set_vbus(&mut self, on: bool) -> Result<(), Self::Error>;
}
```

Time comes from `MonoClock` and `Pacer` ([DIO01](DIO01-mono-clock.md)). A port
error becomes `HcdError::Controller(code)`; no HCD panics on any register value.
`Mmio32` implementations are the only place volatile access, and therefore
`unsafe`, appears; they live in the board adapter, not the HCD.

`required_capabilities.json` of an HCD crate is empty: authority arrives only
through these parameters. A board adapter declares its own.

## The controllers

### MAX3421E

Registers are read and written over SPI (a command byte, then data). The driver
selects host mode, watches the connect-status bits to report `Connected` and
speed, drives bus reset, loads the send FIFO, launches a token by writing the
host-transfer register, waits on the interrupt line and reads the result code
(ACK, NAK, STALL, toggle error, timeout, babble and so on), which maps onto
`HcdError`. Firmware must retry NAKs until the timeout and must **save and
restore each pipe's data toggle** around transfers, because the chip holds only
the current one; `reset_toggle` clears the saved bit. `port_count` is 1.

### DWC2 (ESP32-S2/S3, STM32 OTG)

The same Synopsys core appears in both families, so one driver over `Mmio32`
plus per-vendor `UsbPlatform` glue covers them; that is why it is second.
It works through a small number of *host channels*, shared packet FIFOs that
software must size, per-channel interrupts and optional DMA. Pipes are
multiplexed onto channels by the driver. High speed exists on some STM32 parts
and needs an external PHY.

### RP2040 native

The on-chip controller has a host mode with packet buffers in dedicated RAM,
one general endpoint used for control and bulk, and hardware polling slots for
interrupt endpoints. The driver is mostly buffer and toggle management through
`Mmio32`. Silicon errata must be reviewed before design.

### PIO-USB

The RP2040's programmable I/O state machines generate the USB signal on ordinary
pins. It adds a second host port without extra chips, but the whole line
protocol (encoding, bit stuffing, CRC, start-of-frame) is software with strict
timing, typically a system clock that is a multiple of 12 MHz and a core kept
busy. Last, and only with a measured need.

## What the repository's board HALs do not have yet

| Needed | Needed by | State today |
|---|---|---|
| a chosen HAL in the ESP32 and Pico firmware scaffolds | all on those boards | **not chosen**; this is the real blocker |
| SPI transaction of arbitrary length with chip-select held | MAX3421E | `BoardHal::spi_transfer` is a runtime-token hook capped at 32-byte reads by `ByteBuffer`, implemented for Uno R4; not suitable as this port |
| interrupt-capable input | MAX3421E | no trait |
| bounded register window | DWC2, RP2040, PIO-USB | no trait |
| interrupt registration and critical sections | DWC2, RP2040 | none (`interrupt-handler` is for the simulated computer) |
| USB clock and PHY setup, VBUS switch | on-chip controllers | none |
| pin and state-machine allocation, DMA | PIO-USB | none |
| a monotonic microsecond clock | all | `now_ms` only; DIO01 defines the trait |

`embedded-hal` is on the dependency allow-list, so a small adapter from its
`SpiDevice` and digital traits to these port traits is the expected route. These
additions belong to the Board VM port work, not to a second HAL invented here.

Electrical notes: the host must supply 5 V on VBUS and detect attachment even
for a self-powered printer; boards' 3.3 V supplies and connectors vary. Check
the schematic before connecting anything.

## When built

Each HCD ships with a register-level fake behind its port traits and must pass
the same behavioural properties as [USB06](USB06-usb-hcd-fake.md) (HF-P1,
HF-P3, HF-P4, HF-P6), plus:

| ID | Property | Mutant it kills |
|---|---|---|
| HC-P1 | any sequence of register values or SPI responses returns, within the timeout | waits for a status bit forever |
| HC-P2 | toggles are kept per pipe across interleaved transfers | one shared toggle |
| HC-P3 | a FIFO or buffer is never read or written past its size | trusts the chip's byte count |
| HC-P4 | a port error leaves no transfer marked in progress | early return without cleanup |

Fuzz: register and SPI response streams, 50,000 cases. Hostile: all-ones and
all-zero buses (chip absent), stuck interrupt line, byte counts above FIFO size.
Proof candidates: command-byte and register field packing, result-code mapping
(`proved-over-model`); the rest `not-yet-provable`. Coverage 95%.

Qualification follows BVM14's three separate records: host contract tests,
target firmware compile, physical smoke on a named board. A fake is not a board.
