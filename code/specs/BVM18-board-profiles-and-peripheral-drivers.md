# BVM18 — Board profiles and peripheral drivers

Status: proposed. Complements the [board port contract](BVM14-board-port-contract-and-qualification.md) and [typed frontend](BVM15-board-vm-portable-development-and-shipping.md).

## A supported board supplies its own map

Publish a versioned profile for the exact board and hardware revision. The port author owns the map and its evidence. Record header labels and aliases, MCU pin mapping, onboard devices, input/output modes, multiplexed bus routes, controller/address limits, PWM and interrupt resources, shared functions, reserved and boot-strapping pins, voltage and power limits, and any pin use that changes during startup. Source mappings from vendor documentation, qualify them with a physical board, and distinguish modeled or revision-unknown entries. An end user selects the board and can use the default bus or specify the connections they actually made using its named pins.

Reuse the target registry, live capabilities, and `BoardHal` operation contracts. Generate idiomatic SDK types and diagnostics from the same versioned map. Pin types describe valid operations. A resource plan also checks combinations, such as whether SDA and SCL can share the chosen I²C controller, whether a pin is already occupied, and whether a peripheral requires a capability the deployed firmware lacks. Pass the resolved plan to the runtime for validation at its own boundary.

## Resolve live operations before binding

Use the existing [HELLO and CAPS query](BVM01-board-vm-protocol.md). The raw
report keeps descriptor order, duplicates, and complete flags. A driver
requiring a bytecode call by numeric ID and exact version uses a separate
lookup over the returned descriptor. An absent ID, multiple rows for that ID,
a row without the bytecode-callable flag, or a version mismatch yields a
distinct refusal. Duplicates are refused for the ID the driver requests.
Unknown entries, display names, and unrecognized flag bits do not influence
that lookup. A discovery refusal occurs before the driver uploads bytecode.

The descriptor is a snapshot of advertised operations. Refresh discovery when
the connection or firmware changes. Resource bindings, grants and device-side
admission have their own checks. A new board supplies its own descriptor and
profile. Portable driver selection depends on operation IDs and versions and
does not contain a list of board identities.

The host qualification lane supplies complete HELLO and CAPS frames through
an injected transport. Independent fixtures exercise two board identities
with different inventories, duplicate requested IDs, missing and wrong-kind
operations, an incompatible version, and a failed transport exchange. Review
the request transcript for unintended upload or retry effects. Keep physical
USB, BLE and GPIO observations in the hardware qualification lane.

## Compose peripherals through shared drivers

Start with I²C OLED text, I²C environmental sensors, and PWM servos. A driver owns device initialization, addressing, rendering, timing and protocol quirks. It declares required capabilities, configuration, resource bounds and recovery behavior. The board port supplies bus and pin primitives. Driver fixtures run against injectable fake buses and the same public driver API as on hardware.

In an idiomatic Python frontend, a user could write `screen.text("Hello World")` or `screen.text(f"{sensor.temperature_c():.1f} °C")`. The device language subset must support the formatting and scheduling used in the example or diagnose them at compile time. A reactive data pipeline can lower to periodic reads and bounded redraws through the same calls. Designs with limited RAM can use page buffering and dirty-region updates within declared time and memory limits.

| Stage | Checks and outcomes |
| --- | --- |
| Compile with selected profile | Fail on unknown header labels, input-only pins used as outputs, invalid bus routes, reserved pins and declared resource conflicts |
| Open the live board and peripheral | Verify the board profile and refresh its descriptor. Report a missing I²C acknowledgement, unexpected device signature where readable, write-only devices with no probe, and unsupported capabilities distinctly |
| Deliver updates during execution | Surface typed bus timeout, busy, disconnect, bad data and partial-frame outcomes. Limit retry, preserve resource ownership and expose last-known-good data separately from fresh readings |

Compiler checks validate the declared wiring. Live probes can detect some mismatches. A cable connected to another electrically valid pin, an unpowered device and some wiring mistakes can look identical. Diagnostics should name the expected pins and bus, show what was observed, and avoid claiming a physical diagnosis the driver cannot establish.

The Rust VM and host APIs own the structured runtime error variants. Preserve the stable protocol code, operation and diagnostic fields across bindings. Ruby should expose ordinary subclasses such as `BoardVM::PinModeError` and `BoardVM::DeviceAbsent` under `BoardVM::Error`, with symbolic codes and structured attributes suitable for rescue, logging or a result-oriented API. Optional RBS or Sorbet signatures can document that shape. The device-source compiler checks declared pin modes and wiring before emitting bytecode regardless of the host language's type system. A C-style binding can return the equivalent status code and an error record.

## Host orchestration comes first (BVM26)

Added for BVM26 (device abstractions), in its wording where it states a
rule.

**A change of direction.** BVM15 and this document plan a *device-language
frontend*: a user's Python or Ruby function compiled into bytecode that runs
on the board. BVM26 is **host orchestration**: the user's program runs on
the host and sends one short module per bus operation. It does not replace
that frontend; it is what can be built on today's calls, and its drivers and
fakes can be reused by it later.

What that changes here:

- **The first drivers.** BVM26's V1 parts are the `bme280` and `lsm6dsox`
  I²C sensors, a button, an LED (GPIO or PWM) and an analog input. Of the
  three this document starts with, the environmental sensor is BVM26's;
  the other two stay here. A display stays here because a 128×64 OLED frame
  is 1,024 bytes, at least 32 bus writes of 32 bytes, each a round trip, so
  a useful display driver has to run on the board. A servo stays here
  because no call sets a PWM pulse width.
- **One implementation.** A driver is written once, in Rust, and each
  language is a thin layer over it. The "shared drivers" of this document
  are those crates.
- **The resource plan is built there.** Claims go through this document's
  resource plan (built in BVM26's item D1), which also covers bus routes:
  on the Uno R4 WiFi, A4/A5 are I²C bus 0, so a plan that claims bus 0 and
  A4 as an analog input is refused. Each claim is a sealed handle that can
  be claimed once, for one bus and address or one pin; a device accepts only
  handles, never the board. Every generated module then passes BVM22's
  shared `admit`. The board profile is resolved from `HELLO_ACK` and the
  host table for that board id (BVM22); it is not passed in separately.
- **The first drive of an output** follows the port contract's latch before
  direction (BVM14), so a driver that opens an output pin and then writes
  its inactive level does not pulse an active-low load.
- **Diagnostics.** Unplugged is not an error kind: the library reports what
  failed, not a physical cause. That is this document's rule ("avoid
  claiming a physical diagnosis the driver cannot establish"), applied.
- **Outputs.** An output a driver holds is released by the rules of BVM22's
  release table. Whether an output can stay driven across programs is
  BVM26's session-held resources (BVM22 bit 22, `held_resources`), which is
  pending the owner's approval; a load that can cause harm also needs a
  board-side release on link loss (bit 23, `link_loss_release`).

## Qualification evidence

Each board overlay includes a vendor-pinout reference, generated mapping checks, input-only and reservation negative controls, a bus/multiplexing conflict fixture, and a physical report on the exact hardware revision. Accessory qualification is a reusable driver lane with a success case, injectable bus/sensor/display failures, and a timing and memory budget. The first integrated fixture should show text, then render a sampled sensor value from a fake source and from a physical I²C sensor.
