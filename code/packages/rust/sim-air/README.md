# sim-air

A deterministic, seeded simulated radio medium, for testing radio stacks with no
radio. It follows the specification
RAD01, "Simulated air", in part (see "Not implemented").
`no_std` with `alloc`, no dependencies, no authority.

**Test and tool builds only.** It is a model, not a measurement. Its radio
constants are illustrative and have not been checked against any standard. A
pass here says nothing about a real radio, and nothing has been run on
hardware.

## Where it fits

```text
  radio stack under test
        |  FrameRadioPort   (provisional, see below)
     sim-air : devices, links, channels, faults, script, clock, trace
```

## Use

```rust
use coding_adventures_sim_air::port::FrameRadioPort;
use coding_adventures_sim_air::{
    Air, Channel, DeviceSpec, Effect, Limits, Link, Profile, Rule, Until,
};

let mut air = Air::new(42, Limits::default());
let a = air.add_device(DeviceSpec::radio(Profile::ieee802154())).unwrap();
let b = air.add_device(DeviceSpec::radio(Profile::ieee802154())).unwrap();
air.set_link(a, b, Some(Link { loss_cdb: 6000, delay_ns: 100 })).unwrap();
for d in [a, b] {
    air.port(d).set_channel(Channel::ieee802154(11)).unwrap();
}

// Lose everything sent in the first millisecond.
let rule = Rule { until: Until::At(1_000_000), ..Rule::always(Effect::Drop) };
air.add_rule(rule).unwrap();

air.port(a).transmit(b"first").unwrap();
air.run_until(5_000_000).unwrap();
let mut buf = [0; 127];
assert_eq!(air.port(b).next_event(&mut buf).unwrap(), None);

air.finish().unwrap(); // fails if a fault never happened
```

## What it models

| | |
|---|---|
| Links | one direction at a time: loss and delay. A pair with no link hears nothing |
| Reception | tuned for the whole frame, not sending (half duplex with turnaround), above sensitivity, above the sum of everything else by the capture margin for the whole frame, no damaged byte |
| Collisions, hidden nodes, capture | from adding up power on overlapping channels, in integers |
| Interferers | constant, periodic, bursty (seeded) |
| Damage | per byte, by signal to interference ratio; delivered with `fcs_ok: false` only to a radio that asks |
| Injected faults | drop, delay, copies, reorder, flip a bit, truncate; per direction, by time, after `skip` frames, by seeded chance |
| Script | partition, heal, change link, retune or switch off, clock jump, drift change, end a rule |
| Device clock | offset and drift within 500 ppm, alarms never early |
| Trace | every transmission, delivery, loss with its reason, injected change and world change; canonical bytes |

## Determinism

One `u64` seed is the only source of chance. A draw is a hash of the seed and
of what it is about (purpose, sender, that sender's frame number, receiver,
index), so adding a device or a fault does not shift the draws of other links.
Events are processed in a fixed total order. There is no clock, thread, float,
hash map or I/O. The same seed, devices and calls give the same trace bytes.

This has been run on one host architecture. The code is built, not run, for a
32-bit embedded target. Golden and pinned values are there so that another
platform can be checked by running the tests.

## Bounds

Every collection has a limit (`Limits`, and fixed ones: 256 devices, 8 alarms
per device, frames of at most 4,096 bytes). A refused call changes nothing. A
full trace, a spent event budget, work without end at one instant, a queue
that fills while handing frames over, or a reception under too much
interference ends the run: every later call returns the
same error, so a cut run cannot pass.

**Interference.** For one reception at one radio at most 200,000 stretches of
other power are looked at (other frames, and every period or slot of each
interferer that the frame's airtime touches). More ends the run with
`LimitReached(Intervals)`. They are summed by one sweep over their sorted
edges, and each counts as one event against `budget`. A period or slot is at
least 10,000 ns and below 2^63 ns.

## When a fault has fired

`finish` reports every rule that is not `optional` and never did anything. A
rule that matched a frame but changed nothing has not fired: a `Drop` beside it
won, a later `Copies` or `Reorder` replaced it, a `Truncate` cut nothing, a
flipped bit was cut off or flipped back. A frame held by `Reorder` still gets
its `Delay` and `Copies`, and those rules fire when it is released.

## The port is provisional

RAD02 specifies the radio ports (`Ieee802154RadioPort`, `Wifi80211Port`, HCI),
and their frame and event shapes are stable: the revision in progress touches
only its section 6.4. But the `radio-ports` crate does not exist, so there is
nothing to implement yet. `port::FrameRadioPort` is the smallest pulled port
the air needs, shaped after RAD02 section 5:

```text
set_channel(Option<Channel>)   transmit(&[u8]) -> id   channel_clear()
now_us()   set_alarm(deadline_us)
next_event(&mut [u8]) -> Received | TxDone | Alarm | Overflow
```

One frame outstanding, exactly one `TxDone` per accepted frame, a short buffer
loses nothing, overflow is counted. It should be replaced by adapters that
implement the real traits, one per kind of radio.

## Where it differs from RAD01

- A radio decodes only frames of an equal profile on its own channel. Partial
  overlap only interferes.
- A loss is recorded for radios tuned to the frame's channel when it was sent.
  A radio that is off or elsewhere then gets no record.
- One radio per device. Links are given; there are no positions or path loss.
- Default `pending_events` is 10,000, which also bounds the bytes waiting.
- Periods and slots of interferers are at least 10 microseconds.

## Not implemented

NET08 link mode, positions and walls, the fake radios for RAD00 and RAD02
ports (HCI, Wi-Fi, 802.15.4), the shared clock and fault-plan crates (not on
this branch), scripts stored as data, triggers on counted events, the reactive
interferer, entropy, storage, queue, credit, silence, inject and replay faults,
and replaying a hardware capture. No automatic check keeps it out of release
dependency graphs.

A trace holds every frame. One made with real keys is a secret.

## Tests

Fault matrix (inject, assert, recover) in `src/scenario_tests.rs`. Numbered
RAD01 properties, each with a defect that must falsify it, and bounded fuzzing
of operation sequences in `src/property_tests.rs`. AIR-P2 is the golden and
pinned traces; P8, P18 and P19 belong to parts not implemented.

```sh
cargo test -p coding_adventures_sim_air
```
