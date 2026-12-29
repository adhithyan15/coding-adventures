# BVM22a — Feature slots and images: how step 3's cut is built

**Status:** design, 2026-12-29, revised the same day after two reviews (see
[Changes after review](#changes-after-review)); for the owner's confirmation
of the three points under [Owner questions](#owner-questions). Nothing here
is implemented in the Board VM crates. A proof of concept compiles and is
tested in `code/fixtures/board-vm/bvm22-image-poc`; step 3.2 below builds the
real thing and deletes it.
**Amends:** [BVM22](BVM22-static-capability-tables.md) section 2 ("A board
advertises only what its HAL runs"), section 5 (how P4, P8 and P11 are met)
and section 6 (step 3 becomes eight pull requests);
[BVM25](BVM25-fast-form-for-the-live-interpreter.md), the note on
precondition 5. The registry, the wire format, the host's `admit` and every
property of BVM22 stand as written.

## What had to be decided

Step 3 stopped at a green checkpoint (`FeatureRule::UnregisteredBit`,
`FeatureSet::REGISTERED`) with five findings. Each is settled here.

| # | Finding | Decision |
| --- | --- | --- |
| 1 | The Uno R4's abilities are a variant field plus 15 run-time `supports_*` answers, and the firmware crate cannot implement a runtime trait for `UnoR4Board<LocalBackend>` | The variant and the abilities become types in the port. The feature list is not attached to the HAL type at all: it is attached to an **image**, a type of the crate that links the firmware. See [The Uno R4](#the-uno-r4) |
| 2 | About 33 `BoardHal` implementations, some of them fakes that change abilities at run time | One fake HAL per test-support module, implementing every feature trait; one `features!` line per feature set a test needs. Abilities that change at run time are deleted with the code that handled them. Faults stay run-time values. The fakes are consolidated (step 3.1a) and the changing abilities removed (3.1c) before the trait is cut. See [Fakes and fault injection](#fakes-and-fault-injection) |
| 3 | `now_ms` is needed by the device for run budgets | It stays on the base `BoardHal`. `TimeHal` has `sleep_ms` only. A program's `time.now_ms` reads the clock through the time slot, which forwards to the base method |
| 4 | There is no `PORT_LIMITS` yet | Bit 21 (`background_runs`) stays clear. `features!` has no name for it. When BVM27 lands, `image_features` reads it from the port's constant and nothing else changes |
| 5 | The session clients live on `claude/board-vm-ruby-python` | Their change is its own step (3.6), after that branch is on `main`. See [Owner questions](#owner-questions) |

## The design in one page

Three things must say the same about a firmware image:

```text
  the bit in HELLO_ACK      "this board has PWM"
  the validator's test      "a program may call pwm.write"
  the dispatch arm          "pwm.write reaches the HAL's code"
```

BVM22 has a macro write all three. A macro can write them consistently, but
nothing stops code that does not use the macro from writing them
inconsistently, and a macro cannot hide what it expands to. BVM22a instead
writes the fact **once, as a type**, and computes the other two from it.

An **image** has one *slot* per feature. A slot is one of two types:

| Slot type | Has a value | Means |
| --- | --- | --- |
| `Present` | exactly one | the image has the feature |
| `Absent` | none (an `enum` with no variants) | the image does not |

`Present` fits a feature's slot only if the image's HAL implements that
feature's trait. The compiler checks it, through a bound (`sealed::Fits`)
that no other crate can satisfy or get round. An arm can call a feature's
HAL method only by handing over a value of the slot type, a *witness*.
`Absent` has no value. So:

```text
  slot is Present  <=>  the HAL implements the trait    (the Fits bound)
                   <=>  the bit is set                  (image_features)
                   <=>  the arm reaches the HAL         (the witness)
```

The guard is the bound, not any secrecy of the witness. A `Present` value is
handed out for every feature an image has and can be copied; holding one
gives nothing, because all it can do is call a HAL that implements the
feature's trait.

The set is checked against the rules among bits **where it is made**, at
build time. An image that breaks a rule has no set, no witness, no runtime
and no device.

`features!` stays, as the one-line way to declare an image. It is no longer
what the guarantee rests on.

## Trait shapes

All of this is in `board-vm-runtime`. The proof of concept has the same
shapes for four features, compiled; this is the full list.

### The base trait

```rust
pub trait BoardHal {
    const PIN_COUNT: u16;
    /// What the port knows about its hardware. Required, no default.
    const PORT_FACTS: PortFacts;          // { watchdog_latch }

    fn now_ms(&self) -> u32;               // run budgets
    fn fault_stop(&mut self) -> bool;      // the last resort after a failed release
    fn bus_lines(&self, kind: BusKind, bus: u16) -> BusLines;   // one owner per pin
}
```

Everything here is used by the device or the runtime for its own work, on
every board. `capabilities()` and all 45 error-returning defaults are gone.

### One trait per feature, generated from one table

A table macro in the runtime, `hal_features!`, has one entry per feature
that has HAL code. From each entry it generates the HAL trait, the slot
trait and its two implementations, the image's slot, the feature's line in
`image_features`, and the feature's constant in `Witnesses`. Nothing else in
the runtime lists features.

| Trait | Bit | Call methods | Release methods |
| --- | ---: | --- | --- |
| `GpioHal` | 3 | `gpio_open`, `gpio_write`, `gpio_read` | `gpio_close` |
| `TimeHal` | 4 | `sleep_ms`; the slot also forwards the base trait's `now_ms` | |
| `PwmHal` | 5 | `pwm_write` | `pwm_release` |
| `AdcHal` | 6 | `adc_read` | |
| `DacHal` | 7 | `dac_write_u12` | `dac_release` |
| `I2cHal` | 8 | `i2c_open`, `i2c_write_u8`, `i2c_write`, `i2c_read_u8`, `i2c_read`, `i2c_transfer` | `i2c_close` |
| `SpiHal` | 9 | `spi_open`, `spi_transfer` | `spi_close` |
| `UartHal` | 10 | `uart_open`, `uart_write`, `uart_read` | `uart_close` |
| `CanHal` | 11 | `can_open`, `can_write`, `can_read` | `can_close` |
| `RtcHal` | 12 | `rtc_now`, `rtc_set` | |
| `WatchdogHal` | 13 | `watchdog_configure`, `watchdog_kick` | |
| `StorageHal` | 14 | `storage_write`, `storage_read`, `storage_size` | |
| `LedMatrixHal` | 15 | `led_matrix_frame` | `led_matrix_release` |
| `WifiHal` | 16 | `network_wifi_associate`, `_disconnect`, `_status` | |
| `TcpHal` | 17 | `network_tcp_open`, `_write`, `_read`, `_connected`, `_available` | `network_tcp_close` |
| `UdpHal` | 18 | `network_udp_open`, `_write`, `_read`, `_write_bytes`, `_read_bytes`, `_available` | `network_udp_close` |
| `DnsHal` | 19 | `network_dns_resolve`, `network_dns_set_server`; the slot also carries the two pure helpers (below) | |
| `StoredProgramsHal` | 1 | `store_program` (the device's `STORE_PROGRAM` handler, not a call) | |
| `BootloaderHal` | none | `reboot_to_bootloader` (the device's `BOOTLOADER_REBOOT` handler) | |

No method has a default body. `BootloaderHal` has a slot and no bit: it
replaces `supports_bootloader_reboot()` and its error-returning default, and
an image without it answers `UnsupportedMessage`, as today.

For one entry the macro generates (shown for PWM):

```rust
pub trait PwmHal: BoardHal {
    fn pwm_write(&mut self, pin: u16, duty: u16) -> Result<(), HalError>;
    fn pwm_release(&mut self, pin: u16) -> Result<(), HalError>;
}

/// Sealed twice: no other slot type, and no other implementation.
pub trait PwmSlot<H: BoardHal>: sealed::Slot + sealed::Fits<H, tags::Pwm> {
    fn pwm_write(self, hal: &mut H, pin: u16, duty: u16) -> Result<(), HalError>;
    fn pwm_release(self, hal: &mut H, pin: u16) -> Result<(), HalError>;
}

impl<H: PwmHal>   sealed::Fits<H, tags::Pwm> for Present {}   // only with the trait
impl<H: BoardHal> sealed::Fits<H, tags::Pwm> for Absent {}    // always

impl<H: PwmHal> PwmSlot<H> for Present {          // forwards, always inlined
    fn pwm_write(self, hal: &mut H, pin: u16, duty: u16) -> Result<(), HalError> {
        hal.pwm_write(pin, duty)
    }
    // ...
}

impl<H: BoardHal> PwmSlot<H> for Absent {         // cannot be called
    fn pwm_write(self, _: &mut H, _: u16, _: u16) -> Result<(), HalError> {
        match self {}                             // no value, so no case
    }
    // ...
}
```

and, once:

```rust
mod sealed {
    /// Only `Present` and `Absent` implement this.
    pub trait Slot: Copy { const WITNESS: Option<Self>; }
    /// "This slot type may fill feature `Tag`'s slot for HAL `H`."
    pub trait Fits<H, Tag> {}
}
mod tags { pub struct Gpio; pub struct Pwm; /* one per feature */ }

pub struct Present(());                           // private field
pub enum Absent {}
impl sealed::Slot for Present { const WITNESS: Option<Self> = Some(Present(())); }
impl sealed::Slot for Absent  { const WITNESS: Option<Self> = None; }
```

There is no body anywhere that answers "unsupported" for a HAL method.

**Why `Fits` is needed.** `sealed::Slot` stops a new slot type. It does not
stop a new *implementation* for an existing one: Rust lets the crate that
owns `MyHal` write `impl PwmSlot<MyHal> for Present`, because a local type
appears in the trait's parameters, and that does not overlap
`impl<H: PwmHal> PwmSlot<H> for Present` when `MyHal` has no `PwmHal`. In the
first version of this design that compiled, set the PWM bit, and ran the
forged body. Both reviewers reproduced it. With the `Fits` supertrait, every
case is closed:

| The forged implementation | `MyHal` implements `PwmHal`? | Result |
| --- | --- | --- |
| `impl PwmSlot<MyHal> for Present` | no | E0277: `Present: Fits<MyHal, Pwm>` needs `MyHal: PwmHal` |
| `impl PwmSlot<MyHal> for Present` | yes | E0119: collides with the runtime's own |
| `impl PwmSlot<MyHal> for Absent` | either | E0119: `Absent` fits every HAL, so it always collides |
| `impl sealed::Fits<MyHal, ..> for Present` | either | E0603: `sealed` is private |

So for every HAL type and each of the two slot types there is one
implementation of a slot trait, the runtime's, or none.

*The alternative considered* was a required hidden method on each slot trait
that takes a private token type (a forged implementation then fails with
E0046 or E0603). Both work. `Fits` is chosen, alone, for two reasons. It
states the fact the design rests on ("`Present` fits only a HAL with the
trait") as a bound, where the token states only "nobody else may implement
this" and leaves the reason elsewhere. And the token adds to every slot
trait a method that must never be called. With `Fits` in place the token
closes no further case, as the table shows, so keeping both would be two
mechanisms for one guarantee.

Two kinds of slot method forward to something other than the feature's own
trait, so that **every** arm needs its witness to do its work:

| Slot method | Forwards to | Why it is on the slot |
| --- | --- | --- |
| `TimeSlot::now_ms(self, hal: &H) -> u32` | `BoardHal::now_ms`, which every board has | `time.now_ms` is a `time` call. The device and the run budget keep calling the base method directly |
| `DnsSlot::dns_query(self, ..)`, `DnsSlot::dns_response_ipv4(self, ..)` | the runtime's pure encoder and parser; no HAL | They are `dns` calls with no HAL work. As methods of the sealed slot they can be called only with an `I::Dns` witness, and are compiled out of an image without `dns` |

### The image

```rust
pub trait Image {
    type Hal: BoardHal;
    const LIVE_VM: bool;
    /// What is true of this image that no bit records. Required, no default.
    const FACTS: ImageFacts;              // { boot_autorun, image_watchdog_shares_program_timer }
    type Gpio: GpioSlot<Self::Hal>;
    type Time: TimeSlot<Self::Hal>;
    type Pwm: PwmSlot<Self::Hal>;
    // ... one per row of the table above
}

/// Where the dispatch, the device and the fast loop read an image's set
/// and its witnesses.
pub struct Witnesses<I>(PhantomData<I>);
impl<I: Image> Witnesses<I> {
    /// The image's set, or no build: the rules are checked here.
    pub const FEATURES: FeatureSet = {
        let set = /* the slots and LIVE_VM, as bits */;
        match set.first_broken_rule(<I::Hal as BoardHal>::PORT_FACTS, I::FACTS) {
            None => set,
            Some(rule) => panic!("{}", rule.message()),
        }
    };
    pub const PWM: Option<I::Pwm> = {
        let _checked = Self::FEATURES;    // no witness of a broken image
        <I::Pwm as sealed::Slot>::WITNESS
    };
    // ...
}

/// The only way to a firmware image's set.
pub const fn image_features<I: Image>() -> FeatureSet { Witnesses::<I>::FEATURES }
```

`image_features` is a free function, so an image cannot override it. It can
set only bits that have a slot or a flag, so a reserved or unregistered bit
cannot be set at all. The function that turns slots into bits without
checking is private to the runtime and has one caller, the constant above.

### Rules among bits are checked where the set is made

The first version asserted the rules in the device's constructor. A runtime
used with no device (an ejected image, an embedded image, the BVM20 bench)
skipped them, and so did the constant that `HELLO_ACK` sends. Now there is
one checked constant, and everything else reads it:

| Reader | Reads `Witnesses::<I>::FEATURES` through |
| --- | --- |
| `image_features::<I>()` | directly |
| `Runtime::<I, ..>::FEATURES` (the validator's set) | `image_features` |
| `Runtime::new` | its first line reads `Self::FEATURES` |
| every witness, so every arm, release arm and fast-loop arm | the witness constant's first line |
| the device: `HELLO_ACK`, the handlers, `new` | `image_features`, a witness, `Runtime::new` |
| `features!`, at the declaration | `assert_image_rules`, which reads `image_features` |

There is no other public way to a set, and no other way to a runtime or a
device, so no program can run for an image whose set breaks a rule, whether
or not a device exists. The check runs when the compiler evaluates the
constant for a concrete image. It costs nothing at run time, and there is no
panic path in the image.

There is one other way to a *witness*, and it gains nothing. `WITNESS` is a
constant of the sealed supertrait, and a constant of a supertrait can be
read through any type bounded by the slot trait: generic code with
`S: StoredProgramsSlot<H>` can write `S::WITNESS`, and so can code that
names an image's slot (`<I::StoredPrograms>::WITNESS`), without evaluating
the rules. What that yields, for an image that breaks a rule:

| It can | It cannot |
| --- | --- |
| Hold a `Present`, as anyone can from an image that keeps the rules | Build a `Runtime` or a `Device` for the image: both read the checked constant |
| Call the slot's methods on a HAL that implements the feature's trait, which is calling methods that HAL already offers to whoever holds it | Read the image's set, send it in `HELLO_ACK`, validate against it, or reach an arm |

So the rules guard the set, the runtime and the device, which is where a
broken rule would matter. They do not guard the witness value, and need
not: a witness is not a credential (see [What is sealed, and by
what](#what-is-sealed-and-by-what)).

| Image declared by | Fails at | Under |
| --- | --- | --- |
| `features!` over one concrete HAL | the declaration | `cargo check` |
| `features!` in its generic form, or `impl Image` by hand | the first read of its set or a witness, once the image is chosen | `cargo build`, **not** `cargo check` |

The second row is why a firmware crate's `BUILD` must build its image, not
only check it. (Measured: a hand-written image with `stored_programs` and no
`live_vm`, used only through `Runtime::new`, passes `cargo check` and is
refused by `cargo build` with "stored_programs requires live_vm".)

### Port facts and image facts

BVM22's `PortFacts` holds three facts. Two of them are about an image, not
a port: two images of one board can differ in them (a bench image that
never autoruns and a shipping image that does; an image with a watchdog of
its own and one without). They move to the image, so that a port constant
never has to be true of every image built on it.

| Fact | Lives on | Why |
| --- | --- | --- |
| `watchdog_latch` | `BoardHal::PORT_FACTS` | hardware: storage that survives every reset |
| `boot_autorun` | `Image::FACTS` | whether this image's boot path runs a stored program |
| `image_watchdog_shares_program_timer` | `Image::FACTS` | whether this image feeds a watchdog of its own from the timer a program's watchdog would use |

Step 3.2 splits `board_vm_ir::features::PortFacts` into `PortFacts` and
`ImageFacts`, and `first_broken_rule` takes both. The rules do not change.

BVM22 gives `PortFacts` no default because for two facts `false` is the
permissive answer. That stays true of `ImageFacts` written by hand: the
constant is required. In `features!` the two are names like any other, and
each is arranged so that **saying nothing is the careful answer**:

| Name in `features!` | Listed | Not listed |
| --- | --- | --- |
| `boot_autorun` | The image runs a stored program at boot, so the rules require `background_runs` | It does not, and cannot: the device's boot path runs a stored program only `if I::FACTS.boot_autorun`, a constant, so the code is not in the image |
| `own_watchdog_timer` | The program's watchdog has a timer the image's own does not use | The timer is taken to be shared, so listing `watchdog` breaks a rule. The Uno R4's images, which feed the IWDT, simply never list it |

When BVM27's `PORT_LIMITS` lands, its `image_watchdog_ms` is an image's
limit for the same reason and belongs beside `FACTS`. That is BVM27's to
settle; nothing in step 3 depends on it.

Features with no HAL code:

| Bit | Name | Where it comes from |
| ---: | --- | --- |
| 0 | `live_vm` | `Image::LIVE_VM`. A plain flag: it needs nothing of the HAL, and stating it is what puts the upload handlers in the image |
| 2 | `pipelining` | No name yet: the device has no pipelining handlers. It gets one when it does |
| 20, 22, 23 | reserved | No slot, no flag, no name |
| 21 | `background_runs` | No name. Read from the port's `PORT_LIMITS` when BVM27 lands |

The runtime and the device are generic over the image, not the HAL:
`Runtime<I: Image, MAX_STACK, MAX_HANDLES>` holds an `I::Hal`, and
`BoardVmDevice<'a, I, MAX_PROGRAM_BYTES, MAX_STACK, MAX_HANDLES>` holds that
runtime. Neither ever asks for `I::Hal: PwmHal`.

### `features!`

```rust
features!(pub image WifiLive for UnoR4Board<Wifi, ArduinoBackend>:
          live_vm, gpio, time, pwm, adc, dac, i2c, spi, uart, led_matrix);
```

expands to

```rust
pub struct WifiLive(PhantomData<fn() -> ()>);     // never constructed

impl Image for WifiLive {
    type Hal = UnoR4Board<Wifi, ArduinoBackend>;
    const LIVE_VM: bool = true;
    const FACTS: ImageFacts = ImageFacts {
        boot_autorun: false,                          // not listed
        image_watchdog_shares_program_timer: true,    // `own_watchdog_timer` not listed
    };
    type Gpio = Present;
    type Pwm = Present;
    type Can = Absent;                            // not listed
    // ... every slot, Present if listed and Absent if not
}

const _: () = { let _: () = feature_names::live_vm; /* ... one per listed name */ };
const _: () = assert_image_rules::<WifiLive>();   // the rules, at the declaration
```

The names the macro accepts are the constants of one module,
`feature_names`. A name that is not there (`pin_interrupts`, a misspelling)
is E0425, "cannot find value `pin_interrupts` in module `feature_names`",
pointing at the name. A second form declares one image per choice
of type parameters:
`features!(image AnyUnoWithPwm<V, B> for UnoR4Board<V, B> where [V: UnoVariant, B: UnoPwmBackend]: ...)`.

It is a `macro_rules!` macro. No procedural macro and no new dependency.

## Dispatch, release and P4

The runtime keeps its one `match` in `call` and `call_extended`. Every arm
starts by taking its witness:

```rust
CAP_PWM_WRITE => {
    let Some(pwm) = Witnesses::<I>::PWM else {
        return Err(unsupported(ip));
    };
    let duty = self.pop_u16(ip)?;
    let pin = self.pop_u16(ip)?;
    self.record_driven(pin, Output::Pwm, ip)?;
    pwm.pwm_write(&mut self.hal, pin, duty).map_err(|err| hal_error(ip, err))
}
```

`Witnesses::<I>::PWM` is a constant of the image, so when the code is
compiled for one image the test is gone:

| The image | What is compiled for the arm |
| --- | --- |
| has the feature | the arm, with no test |
| lacks the feature | `UnsupportedCapability`, the same code as the default arm, with nothing popped |

This is BVM22's "dispatch by construction" with the compiler doing the
emitting. The spec's sentence "the macro emits the dispatch arms" is
replaced: the arms are written once in the runtime, and compiling the
runtime for an image keeps the listed ones.

**Release arms** take the same witnesses:
`if let Some(pwm) = Witnesses::<I>::PWM { for each driven pin, pwm.pwm_release(..) }`.
A record for an absent feature cannot exist, because only that feature's
call arm sets it, so with no witness there is nothing to release. A listed
feature always has its release, because the release methods are in the
feature's trait with no defaults.

**P4** (accept ⇔ bit ⇔ arm) then holds like this:

- *bit ⇒ arm*: the bit is set only if the slot is `Present`, and then the
  arm's `let ... else` always takes the witness.
- *arm ⇒ bit*: an arm does its work through a slot method, which needs a
  witness, and only a `Present` slot has one. That includes the three arms
  that call no feature HAL method: `time.now_ms` calls
  `time.now_ms(&self.hal)`, and `network.dns_query` and
  `network.dns_response_ipv4` call the DNS slot's two helpers.
- The types leave one thing open: the runtime holds the HAL, and the base
  trait's methods (`now_ms`, `fault_stop`, `bus_lines`) can be called on it
  with no witness. A source test closes it: in `call`, `call_extended`,
  `release_all` and the fast loop's arms, the HAL field appears only as
  `&mut self.hal` or `&self.hal` handed whole to a slot method. The test
  has a negative control (a dispatch that calls `self.hal.now_ms()` must be
  reported). The proof of concept has both.
- The three `dns.exchange_udp*` arms take the DNS and the UDP witness. The
  rule `dns` requires `udp` makes the second always present.
- The validator tests `Runtime::<I, ..>::FEATURES.supports_call(id)`, which
  is `image_features::<I>()`: the same value.

The test is unchanged from BVM22: all 65,536 ids, for every image in the
tree and for generated sets. The proof of concept runs it for five images.

## The device

The device has no rule assertion of its own. It holds a `Runtime<I, ..>`,
which does not build for an image that breaks a rule, and everything it
sends or tests comes from `image_features` or a witness (see [Rules among
bits are checked where the set is made](#rules-among-bits-are-checked-where-the-set-is-made)).

`HELLO_ACK` sends `image_features::<I>().encode()`. `DeviceDescriptor`
loses `supports_store_program` and `capabilities`. Handlers follow the same
pattern as arms: `PROGRAM_BEGIN` tests `I::LIVE_VM`; `STORE_PROGRAM` takes
`Witnesses::<I>::STORED_PROGRAMS` or answers `UnsupportedMessage`.

Validation runs once per upload, at `PROGRAM_END`, with the image's set, and
again when a stored program is loaded (storage outlives the image). `admit_module`, admission before every `RUN`,
`run_admitted_module_slice` and the runtime's own `validate` calls are
deleted, as BVM22 lists, in two steps: the device's admission per `RUN` in
3.1c, and the runtime's own `validate` calls in 3.2, when the witnessed arms
are what answers a call the image lacks (see [Step 3, split](#step-3-split)).

## What is sealed, and by what

BVM22 asks that the trait carrying `FEATURES` be implementable only through
`features!`. A `macro_rules!` macro cannot deliver that: whatever it expands
to, including a hidden token type, can be written by hand in the calling
crate. BVM22a meets the intent without asking anything of the macro.

| What a crate might try | What stops it |
| --- | --- |
| Set a bit for a feature the HAL does not implement | `type Pwm = Present` requires `Present: Fits<Hal, Pwm>`, so `Hal: PwmHal` (E0277) |
| Supply its own slot type | The slot traits require `sealed::Slot`, a trait in a private module (E0277) |
| Implement a slot trait itself for `Present` or `Absent`, with its own HAL type | `sealed::Fits`: E0277 if the HAL lacks the trait, E0119 if it has it |
| State a different set | The set is not stated. `image_features` computes it, and is not overridable |
| Set a reserved or unregistered bit | No slot and no flag sets one |
| Break a rule among bits | The set does not exist: `Witnesses::FEATURES` does not evaluate (E0080), and nothing reaches a set or a witness except through it |
| Use the runtime with no device, to skip the rules | The same constant; `Runtime::new` and `Runtime::FEATURES` read it |
| Copy a witness out of `Witnesses` and call a slot method with it | Allowed, and harmless: the method exists only for a HAL with the feature's trait, and does what calling that HAL directly does. A witness is not a credential. The bound is the guard |
| Construct a `Present` | E0423 (private field). Tidiness only; see the previous row |
| Implement a trait the image does not list | Nothing stops it, and nothing comes of it: no arm reaches the code, and the linker drops it (P8) |
| List a feature whose HAL methods are stubs that fail | Not visible to the compiler. BVM14 port qualification, as in BVM22 |

Every row with an error code is a compile-fail test in the proof of concept
that names the code, and each was also run by hand to confirm that it fails
for the stated reason and not another. The forged implementation is the
reviewers' own attack. An unknown or reserved name in `features!` is E0425
("cannot find value `pin_interrupts` in module `feature_names`"). Writing
`impl Image` by hand, without the macro, is allowed and equally safe.

## The Uno R4

Today: `UnoR4Board<B> { variant: UnoR4Variant, backend: B }`, with
`capabilities()` computed from the variant and the backend's `supports_*` methods (14 for
features, one for the bootloader reboot), and 43 backend methods defaulting
to an error.

| Today (run time) | Step 3.1b (types, in `board-vm-uno-r4`) |
| --- | --- |
| `variant: UnoR4Variant` field | `UnoR4Board<V, B>` with `V: UnoR4Variant`; marker types `Minima` and `Wifi`, each with its `TargetDescriptor`, pin table and bus list as constants |
| `backend.supports_pwm()` | `B: UnoR4PwmBackend` |
| `write_pwm` defaulting to `UnsupportedMode` | no default; a backend without PWM does not implement the trait |
| `target.supports_wifi_module && supports_network_tcp()` | `impl<B: UnoR4TcpBackend> TcpHal for UnoR4Board<Wifi, B>` only |
| `led_matrix_frame` on every variant | `LedMatrixHal for UnoR4Board<Wifi, B>` only |

The port implements each feature's HAL trait once, for every backend that
has that feature's backend trait. It does not say which features an image
has.

**Where `features!` is invoked, and who owns what:**

| Thing | Owner |
| --- | --- |
| `UnoR4Board<V, B>`, the variants, the backend traits, the HAL trait implementations | the port crate, `board-vm-uno-r4` |
| The backend type (`UnoR4WifiPwmBackend`, …) | the firmware crate |
| The image (`features!(image WifiLive for UnoR4Board<Wifi, UnoR4WifiPwmBackend>: ...)`) | the crate that links the firmware: `board-vm-uno-r4-firmware`. A test declares its own |

The orphan rule does not apply, because the image is a new type of the
crate that invokes the macro and `Image` is implemented for *that*. The
proof of concept's `tests/images.rs` does this from a separate crate, and a
compile-fail test shows the alternative (`impl Image for UnoBoard<Wifi,
LocalBackend>`) refused with E0117.

A port may also ship ready-made generic images
(`features!(image UnoR4WifiFull<B> for UnoR4Board<Wifi, B> where [...]: ...)`)
for its common cases. The bench image and the full image of one board are
two images over one HAL type and differ only in their lists, which is
BVM22's "share a board id and a host table and differ only in their feature
bits".

**As built in step 3.1b.** The table above says a backend without PWM does
not implement the trait, and that holds. It is not enough on its own while
`BoardHal` is still one trait: the one implementation for `UnoR4Board<V, B>`
must ask whether `B` has PWM, and stable Rust cannot ask that of a generic
type. So until step 3.2 splits the HAL, `UnoR4Backend` has one associated
type per feature, with no default, filled with `Present` or `Absent`:

```text
type Pwm = Present;   // requires `impl UnoR4PwmBackend`, or does not compile
type Pwm = Absent;    // operations are UnsupportedMode, releases Ok
```

`UnoR4Board::CAPABILITIES` is computed from those types. Step 3.2 deletes the
associated types with the single `BoardHal`, since each feature's HAL trait
is then bounded on its backend trait directly. Two more differences:

- The value that names a board, formerly the enum `UnoR4Variant`, is
  `UnoR4Model`, because `UnoR4Variant` is now the trait of the marker types.
- There is a sixteenth slot, `LedMatrix`. The matrix had no `supports_*`
  method, so the WiFi board advertised it over a backend that could not draw.
  It now needs the variant and the slot. No firmware image changes.

The slot traits are sealed as pairs, as in the proof of concept: a private
`Fits<B, Tag>` per feature, so a backend's crate cannot write its own
`impl PwmSlot<Liar> for Present`. `storage_size` and the TCP and UDP token
calls are refused unless the computed set has the feature.

A backend that implements a feature's trait but declares the slot `Absent`
compiles, and its release for that feature is then never called, by
`fault_stop` or by a close. No backend in the tree does this.

**What step 3.1b's evidence covers.**

| Image | `thumbv7em` at step 3.1b |
| --- | --- |
| The library, `uno-r4-vm-blink-smoke`, `uno-r4-wifi-ejected-blink`, `uno-r4-wifi-raw-blink-probe`, both stream probes, `uno-r4-wifi-uart-server` | Link in **release** |
| `uno-r4-wifi-serialusb-server` with the PWM backend (the Arduino USB link build) | **Type-checked only** (`cargo check` with `--cfg board_vm_uno_r4_arduino_usb_link`): linking needs the Arduino core and `arm-none-eabi-gcc` |
| `uno-r4-wifi-serialusb-server` without the Arduino USB link | **Does not link**, at the base or after this step: undefined `tud_*` symbols |

- The LED backend's `CAPS_REPORT` bytes (WiFi and Minima) are pinned by a host
  test built from the real types, with fixtures captured at the base.
- The PWM backend is compiled only for ARM, so its bytes are not pinned. Its
  set is checked by a compile-time assertion that is evaluated **only when the
  Arduino USB link cfg is type-checked**, which no `BUILD` or CI job does.
  The evidence for that image depends on someone having run that check.
- The debug build of `uno-r4-wifi-uart-server`, which the firmware's `BUILD`
  names, overflowed flash from commit `a882e9654f` on this branch stack,
  before this step. It links again: forced inlining is now release-only
  (BVM03).
- `uno-r4-wifi-ejected-blink` linked to an **empty** image, on `main` too:
  the firmware's `build.rs` did not give it the linker script. It does now,
  and a host test requires every binary to be listed as firmware or as a host
  tool.
- `CAPS_QUERY` on the PWM set does not fit the SerialUSB endpoint's buffers:
  the board answers with an error instead of a report (`invalid frame` on
  `main` at `4937595591`, `response too large for the board` on this stack).
  This was seen on the host, with a stand-in backend of the same set.

`UnoR4Board::into_device` and `uno_r4_device_descriptor_for_capabilities`
are deleted; the firmware crate builds `BoardVmDevice::<WifiLive, ..>::new`.

**The other ports.** (Since BVM28 step E1 the ESP32 port has I2C, ADC and PWM
slots as the Uno R4 does, so its feature set follows the backend; the rest of
this paragraph describes step 3.1c.) The ESP32, Pico and Arduino HALs keep the index of a
pin table chosen at construction (Pico or Pico W; Uno R3, Nano, Mega). Their
feature sets are the same for every table (`gpio`, `time`), so each needs one
image and no variant types. A family whose members differ in features gets
marker types as the Uno R4 does.

## Fakes and fault injection

Two things used to vary at run time in a fake. They are now separated.

| What varies | How | When |
| --- | --- | --- |
| Which features the image has | a `features!` line | build time, as on a real board |
| Which HAL call fails, with which error, how often, before or after driving the pin | fields of the fake | run time, as a fault is |

**The pattern.** Each test-support module has **one** fake HAL (from step
3.1a) that implements every feature trait, records every call, and fails
where told.
A test that needs a board with a given set declares an image over it:

```rust
features!(image Blink for FakeHal: live_vm, gpio, time);
features!(image Full  for FakeHal: live_vm, stored_programs, gpio, time, pwm, /* ... */);

let mut runtime = Runtime::<Blink, 16, 8>::new(FakeHal::failing(Method::GpioWrite, BoardFault, 1));
```

**As built in step 3.1a.** The fake is one source file,
`board-vm-runtime/tests/support/fake_hal.rs`, included with `#[path]` by each
test-support module. A crate could not hold it: the runtime's own unit tests
would then see a second copy of `BoardHal`.

- `FakeHal<M>` is the only fake that records, fails where told and holds the
  `capabilities` field. What a test's board *does* (its pins, tokens and
  traces) is a **model**, `M: HalModel`, which the runtime cannot be handed.
  The models stayed per test, because their assertions read different state.
  So step 3.2 splits one `impl` into feature traits, not one per test.
- The file holds a second `impl`, `BareHal`, which overrides no default. It
  tests the trait's defaults and supplies them to `HalModel`; it goes in 3.2
  with the defaults.
- `board-vm-runtime/tests/hal_implementations.rs` requires the list of
  implementations to be exactly the ports (the loopback board included), the
  two above, and the BVM20 benchmark's two HALs: the device's, and the host's
  reference HAL (`esp32-bench/host/src/recording.rs`), which is part of that
  program and not a test fake. Step 3.2 splits both.

A new feature set costs one line and no HAL. The alternatives were judged:

| Pattern | Verdict |
| --- | --- |
| Const-generic fakes (`FakeHal<const PWM: bool>`) | Rejected: stable Rust cannot choose an associated type from a const parameter without a helper trait per feature, which is an image by another name |
| A profile type parameter on the fake (`FakeHal<P>`) | Rejected: the profile is the image; putting it on the HAL type brings the orphan rule back for every HAL a test does not own |
| One fake, one image per set | Chosen |

**Scenarios deleted** in step 3.1c (the last of them, re-validation in
`run_admitted_module_slice`, in 3.2), because they cannot happen once
abilities are constants (BVM22 already lists the code): a HAL whose abilities change
between upload and run (`device.hal_mut().capabilities = ...` in
`board-vm-device`'s admission tests); a resumed background run refused by
validation because the abilities changed under it (`release_p10.rs`); the
"advertised" list differing from the "supported" set; re-validation in
`run_admitted_module_slice`. The release-on-discard and release-on-fault
tests that used those as a trigger keep their assertions with another
trigger (a fault, `STORE_PROGRAM`, a new `RUN`).

**As built in step 3.1c.**

- The device validates at `PROGRAM_END` only. `STORE_PROGRAM` persists the
  bytes that passed there (`program_len` is nonzero only while they are in the
  buffer), so validating again would check the same bytes against the same
  constant, and the count would not be one per upload.
- `CapabilitySet` went here rather than in 3.4: nothing was left to use it.
- `validate` asks for `udp` as well as `dns` for the `dns.exchange_udp*` calls
  (`FeatureSet::runs_call`), as the deleted type did. Step 3.2 checks the
  rule where each set is computed, and this goes.
- The device still walks the calls itself before `validate`, to name the
  offset of the first refused one in the wire error.
- `run_admitted_module_slice` lost its `admitted_for` argument and never
  validates.
- The device no longer intersects a program's calls with the descriptor's
  list, so a product outside this tree cannot hide a call by sending a
  narrower table: it must narrow `FEATURES`.
- An Uno R4 descriptor cannot be built from a set without `gpio` and `time`,
  which every table starts with; a test enumerates every other combination and
  finds no table offering a call its set lacks. The ESP32, Pico and Arduino
  descriptors send one constant table for one constant set, so there is nothing
  to enumerate.
- A descriptor table now follows the `led_matrix` bit rather than the
  target's matrix, so the Uno R4 bench image's `CAPS_REPORT` no longer lists
  `led_matrix.frame`, a call that image refuses. The LED firmware images'
  bytes are unchanged.
- The loopback simulator's table omits `time.now_ms`, and a qualification
  station's omits `dns.set_server`, `dns.query` and `dns.response_ipv4`; both
  are pinned by tests as they are.

**Fault injection at every layer** still has a place to stand:

| Layer | Fault | Injected by |
| --- | --- | --- |
| Backend (below a port's HAL) | each backend call failing; an open that attaches and then errors; a release that fails | the port's recording backend, unchanged |
| HAL | every method returning each `HalError` at each call; drive then error; a close that fails once, or always | the one fake, unchanged in kind (BVM22's P10 harness) |
| Runtime | a release that keeps failing; `fault_stop` reporting a pin still driven | the fake's `fault_stop` and close script |
| Feature set, board side | a set that breaks a rule; a feature without its trait; a reserved name | compile-fail tests (P11). There is no run-time way to make a real device lie about its set, and that is the point |
| Feature set, on the wire | a board that reports a bit its validator lacks, or fewer bits than it has; `n = 0`, `n = 2`, `n` beyond the payload, trailing bytes; reserved and unregistered bits set; a new `board_nonce` mid-session | a link wrapper between the host and a real device that rewrites the nine bytes of `HELLO_ACK` (step 3.4). A lying board is a fault of bytes, so it is injected on the bytes |
| Validator against dispatch (P1, P4 controls) | one bit cleared in the validator only; an arm missing for a listed feature; an arm for an unlisted one | `validate` takes the set as an argument, so the harness hands it another image's set than the one whose dispatch it runs. The proof of concept does this |
| Board catalog (host) | a catalog with no table for the board id the board reports; a catalog that answers with **another board's** table (fewer pins, other buses, smaller limits) | a fake `BoardCatalog` handed to the client in place of `board-vm-targets`' (the fake arrives in step 3.3, these tests in 3.4 with `admit`). No table: the session ends with `UnknownBoard`, nothing is uploaded, and the same client with the right catalog then connects. Wrong table: `admit` is run against it, a program that fits the real board and not the table is refused on the host with nothing sent, and a program that fits the table and not the board is refused **by the board** (its own validation and its HAL's pin checks do not read the host's table), the session stays usable, and the right catalog then admits and runs the first program |
| Transport | lost, split, repeated and corrupted frames | the scripted streams, unchanged |

Each injected fault keeps BVM22's three assertions: injected, handled,
recovered.

## The BVM25 fast loop and the bridge

The fast loop is a second loop over the same `Runtime<I, ..>`, so it reads
the same witnesses.

- **Dedicated operations** (`gpio.open/write/read/close`, `time.sleep_ms`,
  `time.now_ms`): each fast arm starts with the same `let Some(gpio) =
  Witnesses::<I>::GPIO else { /* TRAP */ }`. In an image with GPIO the test
  is gone and the arm calls `gpio.gpio_write(&mut self.hal, ..)`, which is
  the HAL's method inlined. In an image without GPIO the arm is `TRAP`; the
  translator never emits it, because `validate` refused the call.
- **The bridge** tests `Self::FEATURES.supports_call(id)` and then calls
  the stack interpreter's `call(id, ip)`. The set is a constant, the id is
  not, so this is a real run-time test of a mask, as BVM25 asks. The arm it
  reaches takes its witness as always, so a corrupted image naming an absent
  call gets `UnsupportedCapability` from the arm even if the bridge's test
  were removed.
- **The image key** need not hold the capability set any more: it cannot
  differ between the upload and the run.
- **BVM25's note on precondition 5** said "generated from one table closes
  with BVM22 step 3's generated dispatch". The dispatch is not generated
  from the signature table by this design. Precondition 5 stays met the way
  it is met today: the validator reads the table, and `signature_tests`
  checks every arm against its row. BVM25's note is amended to say so.

## The host side

Three constraints from BVM22, and how the types keep them.

**A host never acts on reserved or unknown bits.** The host asks only
`set.contains(Feature)` and `set.supports_call(id)`, both about registered
features with calls, and never calls `first_broken_rule`. A test in step 3.4
sets each reserved and each unregistered bit in a `HELLO_ACK` and requires
every `admit` verdict to equal the verdict with the bit clear.

**A relay passes the bytes on.** `HelloAck<'a>` keeps the set as the bytes
that arrived (`feature_bytes: &'a [u8]`, the count byte and `8·n` bytes,
length-checked at decode) and offers `features() -> FeatureSet` to read them.
`encode_hello_ack` writes those bytes back. Decoding and re-encoding is then
the identity for every `n`, so a bridge, a recorder or
`board-vm-language-core` cannot drop words above the first by accident.

**Nothing at the client layer knows a specific board.** The layers:

```text
  application boundary   board-vm-cli, the SDKs' builders: assemble a catalog
  board-vm-targets       the one crate that depends on every descriptor crate
  --------------------------------------------------------------------------
  board-vm-session, board-vm-host, board-vm-client:
        take  &dyn BoardCatalog  and plain data ( &BoardTable, FeatureSet )
  --------------------------------------------------------------------------
  descriptor crates      each exports  const TABLE: BoardTable
```

`BoardTable` is plain data (pins and modes, buses, limits, `PIN_COUNT`),
defined once beside the registry. `BoardCatalog` is one method,
`table(&self, board_id: &str) -> Option<&BoardTable>`. `admit(table,
features, module, policy)` takes data.

A new board, or a chip of our own, therefore needs exactly three things, and
no change to any client crate:

| What | Where |
| --- | --- |
| The bottom traits: `BoardHal` and the feature traits the board can run | its port crate |
| One `const TABLE: BoardTable` | its descriptor crate |
| One line adding that table to the registry | `board-vm-targets` |

An application that does not use `board-vm-targets` passes its own
`BoardCatalog` and skips the third.

## Alternatives judged

| Design | P4 | Hot loop | Sealing | Verdict |
| --- | --- | --- | --- | --- |
| **The worker's proposal**: `const FEATURES` on a `FeatureHal` trait guarded by a hidden token, forwarders with default bodies overridden for listed features, arms guarded by `H::FEATURES.contains(..)` | By the macro only: the bit and the forwarder override are two statements. A hand-written `FeatureHal` with a bit and no override reaches a default body | The guard folds away (measured, below) | A `#[doc(hidden)] pub` token is nameable; it is a convention, not a seal. The default forwarder bodies are the 45 error defaults again | Close, and it compiles to the same code. Rejected for the two-statements problem and because `features!(UnoR4Board<LocalBackend>: ..)` cannot be invoked outside the port crate |
| **The macro emits the dispatch** (BVM22's text) | By the macro | Same code | As above | Rejected: the arms use the interpreter's private state (stack, handle table, driven-pin records), so the macro would expand in a port crate and need that state public. It would also have to emit the fast loop's arms. Compiling one `match` per image already does the emitting |
| **Generic associated constants** (`const HAS<F>`) | — | — | — | Not in stable Rust 1.100.0 |
| **`Option<&mut dyn Trait>` per feature** | No: the answer is a run-time value and can differ from the bit, call to call | An indirect call on every HAL call unless the compiler devirtualises, which nothing guarantees | None | Rejected |
| **Associated types defaulting to `Absent`**, with `fn i2c(&mut self) -> Option<&mut Self::I2c>` | Partly: the type is static but the method's answer is not, so `type I2c = Self` with `None` breaks it | A run-time `Option` test per call | Partly | Rejected in this form. (Associated type defaults are also unstable, so the macro must write every slot either way) |
| **Slots with a constant witness** (this document) | By the type checker for every feature method, and by a source test for the base trait's methods | Folded away; compared with a hand-written dispatch | By two private supertraits (`Slot`, `Fits`) and a computed, rule-checked set | Chosen. It is the previous row with the `Option` moved from a method to a constant |

## Evidence

All of it reproduces from `code/fixtures/board-vm/bvm22-image-poc` with no
board; see [Reproducing](#reproducing). Toolchain 1.100.0; the BVM20 bench
images' profile (`opt-level = "s"`, LTO, `panic = "abort"`).

### P4 and the seal (the proof of concept's tests)

17 tests and 15 documentation tests pass on the host. Among them:

- P4 over all 65,536 ids for five images over one fake, and its two controls
  (a set with one bit more reports exactly `pwm.write`, one with a bit fewer
  exactly the two `time` calls);
- every HAL method failing with every `HalError`, then released and
  recovered; a release that fails and a retry that completes it;
- the source test that no arm reaches the HAL except through a witness, and
  its negative control;
- image facts: what `features!` gives when a fact is and is not listed;
- fourteen compile-fail cases, each naming its error code:

| Case | Code |
| --- | --- |
| A feature the HAL does not implement | E0277 |
| An unknown or reserved feature name | E0425 |
| A slot type of one's own | E0277 |
| A slot implementation of one's own for `Present`, HAL without the trait (the reviewers' attack) | E0277 |
| The same, HAL with the trait | E0119 |
| The same, for `Absent` | E0119 |
| Constructing a `Present` | E0423 |
| `impl Image` for the port's HAL type from another crate (the orphan rule) | E0117 |
| `stored_programs` without `live_vm`, at a `features!` declaration | E0080 |
| `stored_programs` with `boot_autorun` and no `background_runs` | E0080 |
| A hand-written image that breaks a rule, through `Runtime::new` with no device | E0080 |
| The same, reading only `Runtime::FEATURES` | E0080 |
| The same, taking only one witness | E0080 |
| The same, asking the device type only for the `HELLO_ACK` bytes | E0080 |

Each was also run by hand, outside the test harness, to read the message: a
compile-fail test passes on any error with the right code.

### P8 on the model: witnessed against hand-written

The proof of concept has the dispatch three ways over one HAL that
implements GPIO, time, PWM and stored programs: `Runtime<image>` with
witnesses, and two runtimes written by hand with ordinary trait bounds, one
with the GPIO and time arms only and one with all three. `p8.sh` links an
image around each and compares the code.

| Target | Image | Code, witnessed | Code, hand-written | Instructions identical |
| --- | --- | ---: | ---: | --- |
| thumbv6m (Pico) | GPIO, time | 922 bytes | 922 bytes | 436 of 440 |
| thumbv6m | GPIO, time, PWM | 1,174 | 1,174 | 558 of 562 |
| thumbv7em (Uno R4) | GPIO, time | 998 | 998 | 397 of 401 |
| thumbv7em | GPIO, time, PWM | 1,264 | 1,264 | 504 of 508 |

The four instructions that differ are, in every row, two compare-and-branch
pairs that spell one unsigned test two ways (`cmp #8; bhi` against
`cmp #9; bhs`), at the same addresses with the same targets. The script
accepts exactly that difference and fails on any other. So the two are not
byte-identical, and they are the same size and the same instruction count.

The GPIO-and-time image keeps `hw_gpio_*` and `hw_timer_*` and no `hw_pwm_*`
or `hw_flash_*` function, although its HAL implements PWM and stored
programs. The full image keeps the PWM functions, which shows the check can
see them.

On the ESP32's Xtensa LX6 the images cannot be linked here, so the
compiler's assembly is compared (`p8_xtensa.sh`). Every function is
identical except `call`: 206 instructions witnessed against 204 hand-written
(211 against 209 with PWM). The same compare is spelt with an 8 in one and a
9 in the other, and on this target the spelling with 8 needs the constant 9
loaded separately for a later, unrelated compare: two `movi.n` instructions.
No instruction in either tests a feature.

### P8 on the real interpreter: with and without the guard

`p8_real_runtime.sh` copies `board-vm-runtime` (at the commit this document
is checked in with), and in one copy makes every one of the 54 arms of
`call` and `call_extended`, and every release arm, begin with a test of a
constant `H::FEATURES`. That is the shape of a witness (a test of a constant
of the type, first thing in the arm) on today's single trait; the witness
form itself needs the trait split and is what the model above compares. A
generated HAL implements all 62 `BoardHal` methods over opaque `hw_*`
functions. `Runtime<_, 16, 8>`, thumbv6m:

| Image | Code | Functions | Hardware functions kept |
| --- | ---: | ---: | --- |
| Today's runtime | 18,364 bytes | 56 | all 17 a call can reach |
| Guarded, every feature bit set | 18,360 | 56 | all 17 |
| Guarded, `live_vm`, `gpio`, `time` | 7,918 | 30 | `hw_clock`, `hw_gpio`, `hw_time` |

Today's runtime against the guarded one with every feature present:

| Function | thumbv6m | Xtensa LX6 (assembly) |
| --- | --- | --- |
| Identical functions | 54 of 56 | 50 of 52 |
| `call` (the GPIO and time dispatch) | identical, 409 instructions | identical, 482 |
| `_start`, which holds the inlined interpreter loop | identical, 1,621 | identical, 1,674 |
| `release_all` | 234 both; 4 touched (two compare-and-branch pairs inverted) | 280 both; 1 touched |
| `call_extended` (every other call) | 3,549 → 3,548; 66 touched | 5,043 → 5,054; 32 touched |

So where the feature is present the guard costs nothing on the path BVM20
measures (the loop and `call` are the same instructions on both
architectures), and the cold `call_extended` is laid out slightly
differently: one instruction shorter on the Pico's core, eleven longer
(0.2%) on the ESP32's. No instruction tests a feature at run time in any of
these images.

Where features are absent (`gpio` and `time` only): `call_extended` is five
instructions that return `UnsupportedCapability`; `call` keeps its 409
instructions with 2 touched (482 with 6 on Xtensa); 26 functions are gone,
among them the DNS query encoder and response parser and the three DNS
exchange functions; and the image is 43% of the size. Today's runtime keeps
all of that in a board with GPIO and time only.

### What this does not show

- No board ran. These are instruction and byte counts, not cycles. BVM22's
  step 0 and step 6 measurements, and a BVM20 run, are what say whether a
  `toggle` lap changed.
- The real-runtime comparison uses the constant-test form, not witnesses.
  The claim that witnesses compile the same rests on the model.
- Stack frames were not measured.
- None of the images is a board's real bench image with its own build
  profile. [What step 3.2 measures again](#what-step-32-measures-again)
  lists what closes these.
- The Xtensa comparison is of assembly before linking, so it says nothing
  about what the ESP32's linker removes. Step 3.2's P8 symbol check on the
  linked bench image does.
- Identical source can still compile to slightly different code after an
  unrelated edit, as the 8-or-9 spelling shows. The comparison is evidence
  that the guard adds no test, not a promise of byte-identical images.

## Step 3, split

BVM22's step 3 is one row. It becomes eight pull requests, each green on its
own: three that prepare (3.1a to 3.1c), the cut (3.2), and four after it.

The worker's four (board side, wire, host, clients and the corpus) are kept
in that order, with these changes:

- Three things are taken out of the board side and land before it, so that
  the cut itself is only the trait change: the fakes (3.1a), the Uno R4's
  types (3.1b), and the removal of abilities that change at run time, with
  the admission code that existed for them (3.1c).
- The host tables move ahead of the wire, because the wire change removes
  the limits `CAPS_REPORT` carried and the host must already have them.
- The corpus moves into the wire step, because its tests run against the
  Rust codec.

No step adds a compatibility path. Until 3.4 the device still answers
`CAPS_QUERY` from the hand-written descriptor tables, which is today's wire,
unchanged. A test added in 3.1c and deleted in 3.4 requires each table still
in use to list exactly the calls its HAL's set supports.

| Step | Content | Deletes | Done when |
| --- | --- | --- | --- |
| **3.1a** One fake per test-support module | Test code only, on today's `BoardHal`. Each test-support module gets one fake HAL that implements every method, records every call and fails where told (BVM22's P10 harness shape); the fakes scattered through `board-vm-runtime`, `board-vm-device`, `board-vm-client`, `board-vm-eject`, the TCP server and the qualification fixtures are replaced by it. Its abilities are still a `capabilities` field, as today | The duplicate fakes | No file outside `src/` of a HAL port implements `BoardHal` except the shared fakes (a test lists the implementations and fails on a new one); every existing test passes with its assertions unchanged; no production file changes |
| **3.1b** Uno R4 abilities become types | `UnoR4Board<V, B>` with `Minima` and `Wifi`; one backend trait per feature with no defaults; the firmware's two backends and the port's test backends implement the ones they have. `BoardHal` is still today's trait; `capabilities()` is computed from the types | The `variant` field; the 15 `supports_*` methods; the 43 defaulted backend methods | `board-vm-uno-r4`, its firmware crate and the qualification fixtures pass unchanged tests, P12 included; `grep supports_` finds nothing in the backend trait; the three firmware images build for `thumbv7em-none-eabihf` and their `CAPS_REPORT` bytes are unchanged |
| **3.1c** Abilities become constants; admission goes | `BoardHal::capabilities()` (a method, so a run-time value) becomes a required `const FEATURES: FeatureSet` on today's trait, stated by hand for this one step and replaced by the computed set in 3.2. `validate` takes a `FeatureSet` and tests the call's bit. The device validates once per upload, at `PROGRAM_END`, and no longer at `STORE_PROGRAM` or before each `RUN`. **The runtime's own entry points (`run_module`, `run_module_slice`) keep their `validate` call**, now against the constant: the ESP32, Pico and Arduino crates, the Uno R4 firmware and tests call them directly, with no device in front. The shared fakes take their set as a constant parameter. P2, P9 and P10 run again, their release assertions kept with another trigger where the old one was a change of abilities | `admit_module` and the device's admission before every `RUN`; the tests of abilities that change between upload and run, and of a resumed run refused by validation; the "advertised" against "supported" split in the device | `grep 'fn capabilities'` finds nothing; the device validates a program exactly once per upload and not at `RUN` (a counting test); a module with a call the HAL's constant lacks is still refused by `run_module` and `run_module_slice` called directly, before any instruction runs (a test per entry point); P2, P9 and P10 pass; every release-on-discard and release-on-fault assertion that existed before still exists; the wire is unchanged except for the Uno R4 bench image's `CAPS_REPORT`, which no longer lists `led_matrix.frame`; each descriptor table is exact for every image in the tree (the two gaps under "As built in step 3.1c" excepted), and never offers more than the set for any set a descriptor can be built from. The Uno R4 WiFi's PWM/SerialUSB image has no `CAPS_REPORT` to compare: its report does not fit that endpoint today (see [The Uno R4](#the-uno-r4)). |
| **3.2** The cut | In `board-vm-runtime`: `hal_features!`, the feature traits, the slots sealed by `Slot` and `Fits`, `Image` with its facts, `Witnesses` with the rule-checked `FEATURES`, `image_features`, `features!`, `assert_image_rules`; `Runtime<I, ..>`; every arm, release arm and fast-loop arm witnessed, `time.now_ms` and the two DNS helpers included. In `board-vm-ir`: `PortFacts` split into `PortFacts` and `ImageFacts`. In `board-vm-device`: `BoardVmDevice<'a, I, ..>`. Every `BoardHal` implementation split into feature traits (ESP32, Pico, Arduino, Uno R4, loopback, the BVM20 bench HAL, the shared fakes); every firmware crate and test declares its images. P4, P8, P11 | The hand-stated `const FEATURES` of 3.1c; the runtime's own `validate` calls and `run_admitted_module_slice`; the HAL's 45 error-returning defaults; `supports_bootloader_reboot`; `UnoR4Board::into_device`; the proof-of-concept fixture | The Board VM crates and fixtures pass. P4 is exhaustive for every image in the tree. P11's compile-fail tests pass, one per rule, each naming its error code. **The forged-implementation cases** (a slot trait implemented outside the runtime for `Present` and for `Absent`, with and without the HAL trait) fail to compile with the codes in this document. **The rules hold on the runtime-only path**: a hand-written image with `stored_programs` and no `live_vm` fails to build through `Runtime::new`, through `Runtime::FEATURES`, through one witness, and through the ejected and embedded entry points, with no device type involved. **A direct caller is still answered**: with the runtime's `validate` gone, a module run through `run_module` directly that names a call the image lacks stops at that call with `UnsupportedCapability`, having reached no HAL code for it, for every call id and every image in the tree (P4's harness, driven through the direct entry points). **No autorun code without the fact**: the linked image of every image that does not list `boot_autorun` contains no boot-autorun function (a symbol check, with a control image that lists it once one can build), and `boot_autorun` with `stored_programs` and no `background_runs` fails to compile (E0080, the existing case). The source test finds no direct HAL use in `call`, `call_extended`, `release_all` or the fast loop, and its negative control fails. Every firmware `BUILD` builds, not only checks, its image. **A stored program is validated at load**: what an image with `boot_autorun` reads from storage was checked by whichever image stored it, and storage outlives the image, so the loading image runs `validate` against its own set before running it. Everything under [What step 3.2 measures again](#what-step-32-measures-again) is recorded and within its bound |
| **3.3** Host tables and the catalog | `BoardTable` and one `const TABLE` per descriptor crate (pins, modes, buses, limits, `PIN_COUNT`); `BoardCatalog`, and a fake one for tests; `board-vm-targets` builds its registry from those constants, one line per board; the per-crate test of table against the feature bits of each image | `board-vm-targets`' hand-written capability name lists; `TargetDescriptor.capabilities` | Each port's HAL pin check and its table agree for every `u16` pin and bus (P12's harness, reading the table); `pwm` set needs a PWM pin, and so on for `adc`, `dac` and each bus kind; no crate above `board-vm-targets` names a board crate; the wire is unchanged and every client test passes The Uno R4 WiFi's PWM/SerialUSB image has no `CAPS_REPORT` to compare: its report does not fit that endpoint today (see [The Uno R4](#the-uno-r4)). |
| **3.4** The wire and `admit` | The set in `HELLO_ACK` (`board-vm-protocol`, with the bytes kept as they arrived); the device sends `image_features`; `board-vm-client` and `board-vm-host` decode it, resolve the table through the catalog and run `admit(table, features, module, policy)` steps 1 and 2 (the subset test, then `validate` with the table's limits); `UnknownBoard`, `NoLiveVm`, `BoardFeatureDisagreement`; re-resolution on a new `board_nonce`; `board-vm-language-core` exposes the set and the table; the loopback board and the CLI follow; the BVM09 corpus regenerated with BVM22's `HELLO_ACK` fixtures; P1; P5 on the wire; BVM22's fault-injection rows for `HELLO_ACK`, through the rewriting link; the catalog faults (no table, another board's table), each injected, handled and recovered | `CAPS_QUERY` / `CAPS_REPORT` and their codecs; `CapabilityDescriptor`; the 27 descriptor tables and step 3.2's test of them; the `0x70xx` feature ids; `CapabilitySet`; `DeviceDescriptor.capabilities` and `supports_store_program` | Message types `0x03` and `0x04` are answered like any unknown type; a decoded and re-encoded `HELLO_ACK` is byte-identical for every `n`; setting any reserved or unregistered bit changes no `admit` verdict; a board that reports a bit its validator lacks ends the session with `BoardFeatureDisagreement`; the Uno R4 WiFi's full `HELLO_ACK` fits its frame by a build-time assertion; `grep CapabilitySet` finds nothing. The own-codec clients cannot talk to a board from here until step 4, as BVM22 accepts That assertion is instantiated for the PWM/SerialUSB image too, against that endpoint's buffers, since its `CAPS_REPORT` does not fit them today. |
| **3.5** Typed pins | `admit` step 3: the forward analysis classifies every pin- and bus-taking call as Proven, Refused or Unknown against the table; the three policies; `admit(.., Shipping)` before `STORE_PROGRAM`; P3 | Nothing: the analysis `native_c` uses for `gpio.open` is moved to where `admit` can call it, not copied | P3 for each port against its own pin check; the test that feeds `admit` modules exhausting each analysis limit and requires none accepted under `Interactive` or `Shipping`; storing a module accepted only under `InteractiveDynamicPins` is refused with nothing sent |
| **3.6** Session clients | `board-vm-session`: `ok caps` becomes `board <id> runtime <id> features <names>`, and `call <name>` is refused before assembly when its bit is clear; the AWK, Lua and Elixir clients where they parse that line; the Ruby and Python SDKs decode the new field. Starts once `claude/board-vm-ruby-python` is on `main` | Their `CapsReport` handling | Each client's suite passes against the loopback board and the BVM09 fixtures; no client names a board; BVM04h's text matches |

**Why 3.1c can come before the cut.** Removing the device's admission per
`RUN` needs only one thing: that a HAL's abilities cannot differ between an
upload and a run. Making them a constant of the HAL type gives that on
today's trait, without splitting it.

3.1c is no weaker than today only because of what it leaves in place:

| Check | 3.1c | 3.2 |
| --- | --- | --- |
| The device's admission before every `RUN` | removed: the upload's validation cannot go stale | |
| `validate` inside the runtime's own entry points | **kept**, against the constant | removed |
| What answers a call the image lacks, for a caller with no device | that `validate`, as today | the witnessed arm, which answers `UnsupportedCapability` |

An earlier draft removed the runtime's own `validate` in 3.1c as well. That
would have left every direct caller of `run_module` (the ESP32, Pico and
Arduino crates, the Uno R4 firmware, tests) with no check at all between
3.1c and 3.2, resting on the error-returning defaults alone. The check goes
only in the step that puts something stronger in its place.

What 3.1c cannot give is the guarantee that the constant is true of the
HAL's code. Until 3.2 it is a hand-written statement, checked as today by
the error-returning defaults and by the test of each descriptor table
against it, where today the same statement is a method. 3.1c needs 3.1a (so there is one fake to give a constant set) and
3.1b (so the Uno R4's set is a constant at all).

**Why 3.2 cannot be split further.** Changing `BoardHal`'s shape breaks
every implementation at once. After the three preparing steps it is
mechanical: move methods into trait blocks, delete defaults, add
`features!` lines. It deletes no behaviour and changes no test's
assertions, which is what makes it reviewable at its size.

Step 4 (the own-codec clients) and later steps of BVM22 are unchanged.

### What step 3.2 measures again

The evidence above is from a model and from a stand-in guard, on images
built for this document. Step 3.2 repeats it on the real change, for **each
board's real bench image, linked, built by the BVM20 bench's own build with
that board's own profile** (ESP32, Pico, Uno R4), before and after the step:

| Measured | How | Bound |
| --- | --- | --- |
| `call` and the interpreter loop, instruction by instruction | disassembly of the two linked images, compared as `p8_compare.py` does | identical, or differing only in ways the comparison names and the pull request lists one by one |
| Stack frames of `call`, `call_extended` and the loop | the frame size each function sets up in the linked image, read from its prologue | none grows |
| The symbol check, per image | the linked image's symbol table against the image's feature list | no HAL or helper function of an unlisted feature is present; every listed feature's is |
| Flash size | section sizes of the linked image | recorded; an image with every feature may not grow by more than 0.5%, and one with fewer features is expected to shrink |
| The ESP32, **linked** | the vendor toolchain's linker, as the bench build uses it; not assembly alone | all of the above, on the linked image |

A BVM20 `toggle` run on the boards is required only if `call`, the loop or
one of the three frames differs. Otherwise the timing runs stay with BVM22's
step 6.

## Owner questions

Only the choices that are the owner's.

1. **The amendment to BVM22's text, and to BVM25's.** BVM22 records
   "`features!` … emits the dispatch arms" and that the trait carrying
   `FEATURES` is implementable only through the macro. BVM22a keeps
   `features!` as the way an image is declared, but the guarantee moves to
   the slot types, the dispatch stays one `match` in the runtime, and
   writing `impl Image` by hand is allowed because it cannot state anything
   false. This also changes **BVM25's note on precondition 5**. That note
   said the precondition's "generated from one table" would close with
   step 3's generated dispatch. No dispatch is generated now, so the note
   says instead that the precondition stays met as it is today: the
   validator reads the signature table, and `signature_tests` checks every
   hand-written arm against its row. Are both amendments accepted?
   *Recommended: yes. For BVM22 it is the stronger form of what the text
   asks, and the macro form cannot be sealed in Rust. For BVM25 the
   precondition is about the validator and the interpreter agreeing on each
   instruction's stack effect, which the table-against-arm test already
   establishes.*
2. **Order against `claude/board-vm-ruby-python`.** That branch is 37
   commits of new packages and touches none of `board-vm-protocol`,
   `-device`, `-runtime`, `-client` or `-host`, but `board-vm-session` reads
   `CapsReport`. Either it lands before step 3.4 and step 3.6 follows as
   written, or step 3.4 lands first and that branch is rebased onto the new
   client before it merges. *Recommended: land it first; it is additive, and
   then no client is ever out of the tree while the wire changes.*
3. **What gates step 3.2 on speed.** The comparison above shows the loop and
   `call` unchanged instruction for instruction, and `call_extended` moving
   by one instruction on the Pico and eleven on the ESP32. Is the list
   under [What step 3.2 measures again](#what-step-32-measures-again),
   on each board's real linked bench image, enough to merge 3.2, with the
   BVM20 runs left to BVM22's step 6? Or must a `toggle` run on the three
   boards pass first, which needs the owner's bench? *Recommended: the list
   gates 3.2; a `toggle` run is added to the gate only if `call`, the loop
   or one of the three stack frames differs.*

Not asked, decided here and easily reversed: `BootloaderHal` gets a slot and
no feature bit (a host learns a board cannot reboot to its bootloader by
asking, as today); `boot_autorun` and
`image_watchdog_shares_program_timer` are facts of the image and
`watchdog_latch` of the port.

## Changes after review

Two reviews of the first version (commits `96ac1acc77` and `1759315b91`)
found the same two holes. Both are closed here and in the proof of concept.

| Finding | Was | Now |
| --- | --- | --- |
| The slot seal could be got round | `impl PwmSlot<MyHal> for Present` compiled in the crate owning `MyHal`, set the bit and ran a forged body | A second sealed supertrait, `Fits<H, Tag>`; see [Why `Fits` is needed](#one-trait-per-feature-generated-from-one-table). The attack is a compile-fail test |
| "A witness cannot be made" overstated the guard | The table gave E0423 as what stops a forged witness | A witness is not a secret and the document says so; the bound is the guard |
| Rules among bits were asserted only in the device's constructor | `Runtime::new`, `Runtime::FEATURES` and the `HELLO_ACK` bytes skipped them | Checked where the set is made; every reader goes through that constant |
| Three arms were covered by a test, not by types | `time.now_ms` and the two pure DNS helpers took a witness by convention | Each does its work through a slot method; a source test covers the base trait's methods; the P4 caveat is gone |
| Step 3.2 carried too much | Fakes, admission removal and the trait change in one step | Steps 3.1a and 3.1c take the first two out. The runtime's own `validate` stays until 3.2, so that direct callers of `run_module` are never unchecked |
| "No other way to a witness" was not quite true | | A slot trait's supertrait constant gives a witness without the rule check; the document says so and why it gains nothing |
| What 3.2 re-measures was one clause | "re-run the comparison" | A list with bounds, on real linked bench images, the ESP32 linked |
| No fault layer for the board catalog | | A fake catalog with no table, and one with another board's table |
| Two image facts sat on the port | `PortFacts` on the HAL held all three | `ImageFacts` on the image, with names in `features!` whose omission is the careful answer |
| The unknown-name case had no error code | a macro "no rules expected" error | E0425, through `feature_names` |

## Reproducing

The real-runtime measurement (`fixtures/board-vm/bvm22-image-poc/real-runtime/`)
runs against a tree from before step 3.1c only: the sources it generates name
`CapabilitySet` and `capabilities()`, which that step removed. Step 3.2 deletes
the fixture.

From `code/fixtures/board-vm/bvm22-image-poc`, with the toolchains and the
`thumbv6m-none-eabi` and `thumbv7em-none-eabihf` targets installed:

```sh
cargo +1.100.0 test --offline --locked     # P4, the seal, fault injection
./p8.sh                                    # the model on two ARM targets
./p8_real_runtime.sh /tmp/bvm22a-work      # the real interpreter, thumbv6m
./p8_xtensa.sh /tmp/bvm22a-work            # both, as Xtensa assembly (bvm-esp)
```

`p8.sh` exits non-zero if a witnessed image differs from its hand-written
twin in anything but the one accepted spelling, if the GPIO-and-time image
keeps a PWM or flash function, or if the full image has lost its PWM
functions. The other two print their comparisons and judge nothing. The
real-runtime script edits a copy of the runtime by text replacement and
asserts that each replacement applied, so it fails on a runtime it no longer
fits.
