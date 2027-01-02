# RAD01: the simulated air

| Field | Value |
|---|---|
| Subject | a deterministic, seeded simulated radio medium shared by every radio stack |
| Issue | [#23360](https://github.com/adhithyan15/coding-adventures/issues/23360). Trace conformance: [#23401](https://github.com/adhithyan15/coding-adventures/issues/23401) |
| Builds on | [NET08](NET08-network-simulation.md), [DIO00](DIO00-fault-plan-and-device-link.md), [DIO01](DIO01-mono-clock.md), [VER00](VER00-verified-shipping-program.md) section 6 |
| Companion | [RAD00](RAD00-radio-stacks.md), the stacks it tests |
| Crate | `sim-air` (`no_std + alloc`, capabilities `[]`), test and tool builds only |
| Status | **Specification only** |

## 1. What and why

A radio test on real hardware cannot be repeated. A packet is lost because a
neighbour's microwave was on, and tomorrow it is not. The simulated air replaces
the room, the antennas and the neighbours with arithmetic:

> The same seed, the same devices and the same script give the same bytes, at
> the same times, in the same order, on every machine.

So a failure found once is replayed forever, recovery can be asserted rather
than hoped for, and a whole mesh of devices runs in one test with no hardware.

It is a **model**, not a measurement. Its loss and collision numbers are
plausible, chosen to exercise code. A stack that works here is not thereby shown
to work at any range in any room.

## 2. Relationship to NET08

[NET08](NET08-network-simulation.md) already defines the hard part of a
replayable link: virtual integer ticks, an explicit impairment record per send,
a stable delivery order, atomic limits and a trace. The air keeps those rules
and adds what a radio needs.

| | NET08 | The simulated air |
|---|---|---|
| Shape | two endpoints, two independent directions | many radios sharing one medium |
| Impairment | supplied by the caller per send | produced by the medium model and fault scripts, then applied as the same record |
| Randomness | none | seeded, and only through the draws of section 6 |
| Time | abstract ticks | ticks are nanoseconds |
| Delivery order | `(delivery_tick, send_sequence, copy_index)` | the same key, then receiver id |
| Limits | checked before any state change | the same rule |

NET08 is not changed. Its non-goals (physical medium, random impairment) are
exactly this spec's subject.

The event queue underneath the air has a **link mode** with no medium: two
endpoints and caller-supplied impairments. In that mode it must pass every case
in `fixtures/network-simulation-v1/` unchanged, mapping one NET08 tick to one
nanosecond (property AIR-P8). The Rust crate reads those fixtures; it does not
depend on the Python implementation.

## 3. Shape

```text
   device A                  device B                  interferer
   stack (sans-I/O)          stack (sans-I/O)
      | radio port               | radio port               |
   fake radio <- fault plan   fake radio <- fault plan      |
      |                          |                          |
  ====+==========================+==========================+=====  medium
      positions / link table, channel overlap, path loss, noise,
      collisions, propagation delay
                               |
                    event queue (NET08 rules)  ->  trace
                               |
                    seed, script, virtual clock
```

| Part | Does |
|---|---|
| scheduler | owns virtual time and the event queue |
| medium | decides, for each transmission and each radio, whether and what is heard |
| PHY profile | airtime, channel frequencies, turnaround times, error model for one radio type |
| fake radios | implement the RAD00 ports over the medium |
| fake controllers | an HCI controller, full-MAC and 802.11 Wi-Fi fakes, built on the fake radios |
| script | timed or triggered faults and world changes |
| trace | an ordered record of everything that happened |

### 3.1 Fidelity levels

| Level | Unit on the air | Used for | When |
|---|---|---|---|
| frame | a whole frame with its airtime | every stack in RAD00 | v1 |
| IQ samples | complex samples at a stated rate | software-defined radio ([#23405](https://github.com/adhithyan15/coding-adventures/issues/23405)) | later, section 15 |

## 4. Time

- Air time is a `u64` count of nanoseconds from the start of the run. It only
  increases. Nothing reads a real clock.
- Each device has its **own clock**, piecewise linear from its last change
  point `(t0, L0)`:
  `local(t) = L0 + floor((t - t0) * (10^9 + drift_ppb) / 10^9)`,
  computed in `i128`, with `drift_ppb` within plus or minus 500,000 (500 ppm).
  A `DriftChange` or `ClockJump` first sets `L0 = local(t)` (a jump then adds a
  non-negative amount) and `t0 = t`, so local time **never moves backwards**.
  The first change point is `(0, offset)` with `offset >= 0`. Each device clock
  implements [`MonoClock`](DIO01-mono-clock.md) by returning `local / 1000`
  microseconds. Pending timers are converted again after a change.
- Timers are set in device time. The scheduler converts to the earliest air time
  at which the device clock has reached the deadline, so a deadline is never
  early.
- **Propagation delay** is `distance_mm * 1,000,000 / 299,792,458` nanoseconds,
  rounded down, or the value given in a link table.

### 4.1 Who runs when

Stacks are sans-I/O state machines ([RAD00](RAD00-radio-stacks.md) section 3.1),
so no thread is needed. Each device is registered with the runner as an actor:

```rust
pub trait Actor {
    /// Handle everything available at `now`, then say when to be woken again.
    fn step(&mut self, now: Ticks) -> Option<Ticks>;
}
```

The runner is given `(DeviceId, actor)` pairs: at most one actor per device,
none for an interferer; an unknown or repeated id is refused. It takes the
earliest event, advances time, applies it, and steps the affected actors in
device-id order until none has more to do. A blocking trait
wrapper over a stack is given a pump that runs this same loop, so
`Wait::Until` means exactly what [DIO00](DIO00-fault-plan-and-device-link.md)
says it means.

**Total order.** Every event has the key `(time, round, class, tie)`. `round`
starts at 0 for each instant; an event created at the current instant goes into
the next round, after everything already queued. Within a round:

| class | event | tie |
|---|---|---|
| 0 | script action | script entry index |
| 1 | delivery or transmission end | `(sequence, copy_index, receiver id)` |
| 2 | timer | `(device id, timer number for that device)` |

So a script action at an instant takes effect before a delivery or timer at the
same instant.

A transmission end sorts before the deliveries of the same `sequence`, which
matters when the propagation delay is zero.

Stepping that produces work without time advancing is capped (default 10,000
rounds); past the cap the run ends with `Livelock`, which is a test failure.

## 5. The world

### 5.1 Devices and places

A device has an id, a position in integer millimetres (x, y, z), one or more
radios, a transmit power in hundredths of a dBm, a receiver sensitivity per PHY,
and a clock.

The loss between two radios comes from one of two sources, chosen per run:

| Source | Meaning |
|---|---|
| positions | log-distance path loss with an integer logarithm table, a loss exponent given in thousandths, plus named walls that add attenuation |
| link table | an explicit loss and delay per **directed** pair; may be asymmetric; a missing pair hears nothing |

`rssi = tx_power - path_loss - walls`, all integers. No floating point is used
anywhere in the crate.

### 5.2 Hearing a frame

A radio is **in range** of a transmission when their channels overlap and the
signal reaches it above the noise floor. Each radio in range either receives the
frame or has the reason recorded; a radio out of range gets no record. It
receives only if **all** of these hold.

1. It is powered on and listening on an overlapping channel for the whole
   preamble (`NotListening`).
2. It is not itself transmitting at any part of that time: radios are half
   duplex, with the PHY's turnaround time (`Deaf`).
3. `rssi` is at or above its sensitivity (`TooWeak`).
4. The signal beats the sum of overlapping signals and noise by the PHY's
   capture margin for the whole frame (`Collision`).
5. The error model leaves it decodable (`BitErrors`). A frame with bit errors is
   delivered with its flipped bits only to a radio configured to accept a bad
   frame check sequence; otherwise it is dropped.

**Power arithmetic** uses no floating point. A level in hundredths of a dBm is
turned into linear power, a `u128` count of yoctowatts (`10^-24` W), with a
committed table of `10^(k / 1000)` for `k` in 0 to 999 in fixed point, scaled by
whole decades. Then:

- the noise floor is a per-profile level, added to every sum;
- an emitter overlapping only part of the receiver's channel contributes
  `floor(power * overlap_kHz / emitter_width_kHz)`;
- the sum is taken over each segment between the starts and ends of overlapping
  emissions, with half-open intervals `[start, end)`, so back-to-back frames do
  not collide;
- the capture margin must hold in every segment:
  `signal >= sum * linear(margin)`;
- the signal-to-interference ratio in whole dB is the largest `k` with
  `signal >= sum * linear(k)`, so no logarithm is computed. Each byte uses the
  ratio of the segment in which it starts.

Clear-channel assessment uses the same sum.

Two consequences need no special code. **Hidden nodes** appear because a
sender's clear-channel assessment uses the power at the *sender*: two radios
that cannot hear each other can both find the channel clear and collide at a
third. **Capture** appears because the much stronger of two overlapping frames
can still be received.

### 5.3 PHY profiles

Data, not code. v1 and the planned additions:

| Profile | Channels (centre frequency) | Airtime of an `n`-byte frame | When |
|---|---|---|---|
| IEEE 802.15.4 O-QPSK, 2.4 GHz | 11 to 26: `2405 + 5 * (k - 11)` MHz | `(6 + n) * 32` microseconds | v1 |
| Bluetooth LE 1M | 40 channels of 2 MHz, 2402 to 2480 MHz; advertising on 2402, 2426, 2480 | `(10 + n) * 8` microseconds, `n` = PDU payload | v1 |
| Bluetooth LE 2M | as above | `(11 + n) * 4` microseconds | v1 |
| Wi-Fi OFDM (802.11a/g rates), 2.4 and 5 GHz | 20 MHz; `2407 + 5 * ch` (channels 1 to 13) or `5000 + 5 * ch` MHz | 20 microseconds plus `4 * ceil((22 + 8n) / NDBPS)`; on 2.4 GHz (ERP-OFDM) plus a 6 microsecond signal extension | v1 |
| sub-GHz long range | per region profile | the modulation's published formula | with [#23420](https://github.com/adhithyan15/coding-adventures/issues/23420) |
| IQ samples | any | sample count over rate | with [#23405](https://github.com/adhithyan15/coding-adventures/issues/23405) |

Each profile also states turnaround and inter-frame times, sensitivity, capture
margin and an error table. Channel overlap is computed from frequency and width,
so Bluetooth, Wi-Fi and 802.15.4 at 2.4 GHz disturb one another without pairwise
special cases.

The error table maps signal-to-interference ratio (in whole dB) to a
probability, in parts per billion, that one byte is damaged. The shipped tables
are labelled as illustrative. Every constant above is checked against its
standard before the profile is called implemented.

Classic Bluetooth frequency hopping is **not** modelled at frame level in v1:
Classic is tested at the HCI port with a fake controller.

### 5.4 Interference

An interferer is a device that emits power without speaking a protocol:
constant, periodic (on for `a` of every `b` microseconds), bursty (seeded) or
reactive (starts after detecting a transmission). It takes part in the sum of
rule 4 and in clear-channel assessment.

### 5.5 Churn and partitions

Scripts may, at a time or on a trigger:

- power a device off or on; a **reboot loses all volatile state** and keeps only
  what its injected store committed;
- reset only a radio or controller (the host survives, the epoch ends);
- move a device, or change a link or wall;
- partition devices into groups that cannot hear one another, and heal it;
- remove a device for good.

## 6. Randomness

All randomness comes from one `u64` run seed. There is no other source.

Physical draws are **counter based**. With all arithmetic wrapping on `u64`:

```text
mix(z):  z = z + 0x9E3779B97F4A7C15
         z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9
         z = (z ^ (z >> 27)) * 0x94D049BB133111EB
         return z ^ (z >> 31)

draw:    h = mix(seed)
         for w in [purpose, sender_id, sender_tx_number, receiver_id, index]:
             h = mix(h ^ w)          // each w is one u64; unused words are 0
```

`purpose` is a number from a fixed table that is only ever appended to. An event
of probability `p` parts per billion happens when
`((h as u128 * 1_000_000_000) >> 64) < p`. Golden values pin all of this. There
is no shared stream to disturb, so adding a device, or a new purpose, does not
change the draws of existing links.

[`fault-plan`](DIO00-fault-plan-and-device-link.md)'s random mode is seeded
per port from `(seed, "plan", device id, port)`. The crate is not a source of
cryptographic randomness: tests that need an `Entropy` port get a clearly named
`InsecureSeededEntropy`, which is one reason the air never ships.

## 7. Faults

Two different things, kept apart so a trace says which happened:

| Kind | Where | Examples |
|---|---|---|
| **physical** | medium | weak signal, collision, bit errors, interference, partition |
| **injected** | a port or a named point, through `fault-plan` or a script | exactly this frame dropped, delayed, duplicated, reordered, truncated, altered; controller reset; queue full |

The injected effects and the RAD00 catalogue they cover:

| Effect | RAD00 |
|---|---|
| `Drop`, `Delay(d)`, `Copies(k)` (NET08's record) | X1, X2, X4 |
| `Reorder(n)`: hold until `n` later frames passed, or a deadline | X3 |
| `FlipBits(offsets)`, `Truncate(len)`, `Replace(bytes)` | X5, X6 |
| `Replay(trace index, after)` | X4 |
| `ResetRadio`, `PowerCut` | X7 |
| `FillQueue(until)`, `NoCredits(until)` | X8 |
| `Silence(until)` (no answer) | X9 |
| `Inject(frame)` from an adversary radio | X10 |
| `ClockJump` (forward only), `DriftChange` | X12 |
| `EntropyFail(until)`, `EntropyStuck(value, until)` (same bytes repeated) | X12 |
| `StoreFail(until)`, `StoreTorn(after n bytes)` (with a power cut), `StoreRollback(generations)` | X7, X12 |
| `StoreCorrupt(offset, until)` (damages the stored record at that offset; clearing restores it) | X12 |

`until` is a duration, `cleared` (ends at a matching `Clear(effect)` action) or
`forever`. It must be written; a script that omits it is refused.

Key rotation (X11) is driven by the protocol under test; the script triggers it
and may fault the exchange.

### 7.1 Scripts

A script is data: a bounded list of `(trigger, action)`.

```text
at 2 s                     : partition {A} | {B, C}
after B receives 3 frames  : reset-radio B
on transmit from A, nth 5  : drop
at 9 s                     : heal
```

Triggers are an air time, or a count of a named event at a named device. A
script is stored as versioned JSON with a schema and golden cases, like the
NET08 fixtures. A script that names an unknown device, field or action is
**refused**. A script action that never fired is reported when the run ends, and
the harness treats it as a failure unless the test marked it optional: a test
must not pass because its fault never happened.

## 8. Trace

Append only, in execution order. One record:

```rust
pub struct Record {
    pub at: u64,            // air time, ns
    pub sequence: u64,      // transmission number, as in NET08
    pub device: DeviceId,
    pub event: Event,       // Tx, Rx, Lost(reason), Fault(effect), World(change), Note
    pub channel: Channel,
    pub rssi: Option<i32>,
    pub bytes: Bytes,       // present for Tx and Rx
}
```

The canonical encoding is binary, fixed width and little-endian, with a magic
and a version; a text dump is derived from it. The header records the seed,
crate version, profile table version and script digest, which together with the
world description are what a replay needs.

A trace can hold handshakes and therefore secrets derived in them. Traces of
synthetic runs with test keys may be committed; a trace from real hardware is
treated as a secret until reviewed.

## 9. Replay against real hardware

A fake is only as honest as its last comparison with a real radio
([#23401](https://github.com/adhithyan15/coding-adventures/issues/23401)).

```text
 real chip --(record at the port: HCI log, 802.15.4 or 802.11 capture)--> fixture
                                                                            |
 same inputs ---> fake at the same port ---> outputs ---> compare <---------+
```

- Recording is done by the same kind of tracing wrapper as
  [BT03](BT03-bluetooth-debugging.md), at the port, plus import of btsnoop and
  packet-capture files.
- Comparison is on the order and content of port events. Timing is compared only
  within a stated tolerance. Fields that legitimately differ (random values,
  addresses, counters) are masked by an **explicit list per fixture**; an
  unlisted difference fails.
- A comparison that matched zero events, or masked every byte of an event,
  fails.
- A divergence fails the fake, not the hardware. The fixture records chip,
  firmware version and date.
- Committed fixtures are reviewed for secrets and identifiers first, with
  addresses and names replaced.

## 10. Bounds

Checked before any state changes; exceeding one is a typed error and the run is
unchanged, as in NET08.

| Resource | Limit |
|---|---|
| devices, including interferers | 256 |
| radios per device | 4 |
| frame bytes (link mode) | 1 MiB (NET08) |
| frame bytes (a PHY profile) | the profile's maximum |
| pending deliveries | 100,000 |
| pending frame bytes | 64 MiB |
| script entries | 10,000 |
| trace records | 1,000,000, then the run fails with `TraceFull` |
| trace bytes, encoded | 64 MiB, then the run fails with `TraceFull` |
| events processed per run | a caller-set budget, default 10,000,000 |
| zero-time rounds | 10,000 |
| air time | below `2^63` ns |

A run that hits the event budget fails. It never returns a partial "pass".

## 11. What it must never do

- **AIR-N1** read a wall clock or any real timer;
- **AIR-N2** use ambient randomness (operating system, hardware, address
  layout, hash seeds);
- **AIR-N3** start a thread or depend on scheduling order;
- **AIR-N4** use floating point, or iterate a collection with unspecified order;
- **AIR-N5** open a socket, file or device, or touch a real radio; the caller
  reads fixtures and writes traces;
- **AIR-N6** be linked into a shipped program. There is no runtime switch that
  selects it ([VER00](VER00-verified-shipping-program.md) section 6.1);
- **AIR-N7** deliver a byte that was not transmitted, unless the trace records
  the corruption or injection that produced it;
- **AIR-N8** hide a loss: every transmission is accounted for at every radio in
  range, as received or lost with a reason.

## 12. Fail-closed rules

| Id | Rule |
|---|---|
| AIR-F1 | an invalid world, profile, script or fixture is refused whole; nothing is defaulted or skipped |
| AIR-F2 | a missing link-table entry means nothing is heard, never a perfect link |
| AIR-F3 | a limit, budget, livelock or full trace ends the run as a failure |
| AIR-F4 | a fault that never fired, or a comparison that matched nothing, fails |
| AIR-F5 | a port asked for something its model does not cover returns `Unsupported`; it never pretends success |
| AIR-F6 | arithmetic that would overflow is an error, not a wrap |

### 12.1 Rule, test, mutant

| Id | Test (passes when) | Mutant it must kill |
|---|---|---|
| AIR-N1 | source check finds no real clock or timer; two runs a real second apart give one trace | timestamp from the host |
| AIR-N2 | source check finds no ambient random source; repeated processes give one trace | hash-seeded choice |
| AIR-N3 | source check finds no thread use | delivery from a worker thread |
| AIR-N4 | lint forbids float types and unordered maps; golden traces match across platforms | `f64` path loss |
| AIR-N5 | crate builds without `std` and declares `[]` | writes the trace to a file itself |
| AIR-N6 | a dependency check finds `sim-air` in no shipped target | normal (not test) dependency from a shipped crate |
| AIR-N7 | every received byte string equals a sent one or a recorded change | unrecorded alteration |
| AIR-N8 | each transmission has one record per radio in range | loss path without a record |
| AIR-F1 | each bad world, profile, script and fixture is refused whole | unknown field ignored |
| AIR-F2 | missing link entry delivers nothing | zero loss by default |
| AIR-F3 | each limit and budget fails the run | returns success with a partial trace |
| AIR-F4 | unfired fault and empty comparison fail | counted as pass |
| AIR-F5 | unmodelled call returns `Unsupported` | returns success |
| AIR-F6 | overflowing times and powers are errors | wrapping arithmetic |

## 13. API sketch

```rust
pub struct Air { /* scheduler, medium, devices, script, trace */ }

impl Air {
    pub fn new(seed: u64, world: World, limits: Limits) -> Result<Air, AirError>;
    pub fn add_device(&mut self, spec: DeviceSpec) -> Result<DeviceId, AirError>;
    pub fn clock(&self, d: DeviceId) -> DeviceClock;                 // MonoClock
    pub fn ieee802154(&mut self, d: DeviceId) -> Result<FakeRadio154, AirError>;
    pub fn hci(&mut self, d: DeviceId, faults: PortPlan) -> Result<FakeController, AirError>;
    pub fn wifi_full_mac(&mut self, d: DeviceId, faults: PortPlan) -> Result<FakeWifiChip, AirError>;
    pub fn phy(&mut self, d: DeviceId) -> Result<FakeRadioPhy, AirError>;
    pub fn script(&mut self, script: Script) -> Result<(), AirError>;
    pub fn run_until(&mut self, actors: &mut [(DeviceId, &mut dyn Actor)], t: u64)
        -> Result<Stop, AirError>;
    pub fn trace(&self) -> &[Record];
    pub fn unfired(&self) -> Vec<ScriptId>;
}
```

The fake ports and the air share state through `Rc`, so everything stays on one
thread. `FakeController` is the fault-injecting controller of
[#23361](https://github.com/adhithyan15/coding-adventures/issues/23361); its
link-layer behaviour is a model of what a controller reports, not our link
layer.

## 14. Properties and tests

| Id | Property | Mutant it kills |
|---|---|---|
| AIR-P1 | same seed, world, script and actors give a byte-identical trace | a draw from a shared stream in hash-map order |
| AIR-P2 | the golden traces are identical on every supported platform | a `usize`-dependent or float computation |
| AIR-P3 | adding a silent device out of everyone's range changes no existing record | draws taken from one global sequence |
| AIR-P4 | no radio receives a frame it was not listening for, or while transmitting | missing half-duplex check |
| AIR-P5 | reception time is at least start + airtime + propagation delay | delivery at transmission start |
| AIR-P6 | every received byte string equals the transmitted one unless the trace names why not | a silent in-place change |
| AIR-P7 | two equal-power overlapping frames are both lost at a radio that hears both | first one wins |
| AIR-P8 | link mode passes every `network-simulation-v1` case, valid and invalid | reorders equal-tick deliveries |
| AIR-P9 | no delivery crosses a partition, and delivery resumes after healing | checked only at transmit time |
| AIR-P10 | a device timer never fires before its device clock reaches the deadline, for any allowed drift | rounds the conversion down |
| AIR-P11 | a rejected operation changes nothing | limit checked after insert |
| AIR-P12 | a script action that did not fire is reported | unfired actions forgotten |
| AIR-P13 | every transmission is accounted for at every radio in range | a loss path with no record |
| AIR-P14 | device local time never decreases across any sequence of `DriftChange` and `ClockJump` | clock recomputed as `offset + t + t * drift` |
| AIR-P15 | events at one instant run in the key order of section 4.1, whatever order actors are listed in; with zero propagation delay, a transmission end runs before the deliveries of the same sequence | ties broken by insertion into a hash map; delivery handled before its transmission end |
| AIR-P16 | golden values of the draw, the dB table, partial overlap, back-to-back frames and airtime with the 2.4 GHz signal extension | words mixed in another order; closed intervals |
| AIR-P17 | after `until` or `Clear`, the port behaves normally again; an effect without `until` is refused | effect never cleared |
| AIR-P18 | `EntropyStuck` and a torn, corrupt or rolled-back store are visible to the code under test | fake returns fresh bytes, or the newest record |
| AIR-P19 | an actor list with an unknown or repeated device id is refused | last entry wins |

- E3: each property as a seeded `check_property` test with `num_tests > 0` and
  its mutant failing. AIR-P2 uses committed golden traces.
- E4: fuzz the script and fixture parsers and byte-decoded operation sequences.
- E5 candidates: airtime, overlap and clock-conversion arithmetic over bounded
  inputs; the rest is `not-yet-provable` (stateful).
- Hostile: maximum distances and powers, drift at both limits, zero-length
  frames, scripts that reboot forever, actors that never stop asking to be
  woken.
- Coverage 95%.

## 15. Phases

| Step | Delivers |
|---|---|
| A1 | event queue, link mode, NET08 fixtures, trace, seed |
| A2 | medium, 802.15.4 profile, fake 802.15.4 radio, scripts |
| A3 | Bluetooth LE profile, fake HCI controller |
| A4 | Wi-Fi profile, fake chips and a fake access point |
| A5 | trace replay against hardware ([#23401](https://github.com/adhithyan15/coding-adventures/issues/23401)) |
| A6 | long-range profiles |
| A7 | IQ level: samples, noise, frequency offset, multipath. Its determinism rule stays; integer or fixed-point arithmetic only |

## 16. Divergences and open questions

**Divergences**

1. [D24](D24-ieee802154.md) places a simulated radio medium in an
   `ieee802154-sim` package. This crate serves that role for all radios.
2. [BT00](BT00-bluetooth-overview.md) lists a `FakeRadio` inside `bt-fake`. It
   joins two halves above the controller; `bt-fake` should build it on this
   crate once it exists rather than keep a second medium.
3. NET08 ticks are abstract; here a tick is a nanosecond, and `MonoClock` views
   are microseconds.
4. [VER00](VER00-verified-shipping-program.md) section 6 describes one simulated
   host behind the capability wrappers. That host is not built; this is a
   domain simulator that could later be one of its backends.

**Open questions**

| Question | Default until decided |
|---|---|
| how close must the error model be to measured radios | illustrative tables; calibrate one profile from captures when boards exist |
| model Classic frequency hopping at frame level | no; HCI-level fake only |
| is a link-layer-accurate LE connection (anchor points, window widening) needed before our own link layer | no; it arrives with [#23404](https://github.com/adhithyan15/coding-adventures/issues/23404) |
| long runs: should the trace be streamed to an injected sink instead of held | held and bounded in v1 |
