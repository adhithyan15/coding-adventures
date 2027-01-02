//! # emu-core: the emulator's contract core (VOS-005, EMU00)
//!
//! Section 4.0 shared vocabulary, the bus map with validator use, bus
//! access, the device trait with static dispatch, and a RAM device. Every
//! operation is total (errors are values) and every transition is by value:
//! a device never borrows its state, and the bus returns its updated self
//! with each reply.
//!
//! Class C (the spine items here follow the same rules, EMU00 3.3): no
//! `unsafe`, no loops except `for i in 0..K`, no division or remainder, no
//! panic path, shifts only by literal amounts, no heap types, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

//! ## 4.0 Shared vocabulary (EMU00)
//!
//! `Tick` is virtual time, the only time there is. Widths are ISA units:
//! bytes in byte-addressed spaces, words in word-addressed ones.

/// A width in ISA units: 1, 2, 4 or 8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Width(u8);

impl Width {
    /// The widths the vocabulary admits. Anything else is not a width.
    pub const fn new(w: u8) -> Option<Width> {
        if w == 1 || w == 2 || w == 4 || w == 8 {
            Some(Width(w))
        } else {
            None
        }
    }

    /// The width in units.
    pub const fn units(self) -> u8 {
        self.0
    }
}

/// What the CPU asks the bus to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Instruction fetch.
    Fetch,
    /// Data read.
    Load,
    /// Data write.
    Store,
    /// Port read.
    In,
    /// Port write.
    Out,
    /// Device-select with pulse bits (PDP-8 IOT).
    Iot,
}

impl Access {
    /// Reads need the range's read permission.
    pub const fn needs_read(self) -> bool {
        match self {
            Access::Fetch | Access::Load | Access::In | Access::Iot => true,
            Access::Store | Access::Out => false,
        }
    }

    /// Writes need the range's write permission.
    pub const fn needs_write(self) -> bool {
        match self {
            Access::Store | Access::Out | Access::Iot => true,
            Access::Fetch | Access::Load | Access::In => false,
        }
    }
}

/// One bus transaction: the CPU's whole question, answered by one reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusRequest {
    /// Index into the board's space lines.
    space: u8,
    /// What to do.
    access: Access,
    /// First unit address.
    addr: u64,
    /// Access width in units.
    width: Width,
    /// Write data (the `Store`/`Out` payload; ignored otherwise).
    data: u64,
}

impl BusRequest {
    /// Pack one request. Every field is checked by [`bus_access`], never
    /// here: the constructor only packs.
    pub const fn new(space: u8, access: Access, addr: u64, width: Width, data: u64) -> BusRequest {
        BusRequest {
            space,
            access,
            addr,
            width,
            data,
        }
    }
}

// ## Bus map (EMU00 4.2)
//
// One sorted range list per space would be the general map; PR#1 keeps a
// single flat list sorted by `(space, base)` with a fixed capacity, which
// the board validator's per-space lists refine without changing the
// lookup contract. Ranges never overlap and never wrap: construction
// checks both, so every later access reasons over a disjoint map.

/// Permissions on one mapped range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Perms {
    /// Reads (`Fetch`, `Load`, `In`) are served.
    read: bool,
    /// Writes (`Store`, `Out`) are served. `Iot` needs both.
    write: bool,
}

impl Perms {
    /// Pack one permission pair.
    pub const fn new(read: bool, write: bool) -> Perms {
        Perms { read, write }
    }
}

/// One mapped range: which device owns `[base, base + size)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusRange {
    /// Index into the board's space lines.
    space: u8,
    /// First unit address.
    base: u64,
    /// Range length in units; always positive.
    size: u64,
    /// Index into the bus's device array.
    device: u8,
    /// What this range serves.
    perms: Perms,
}

impl BusRange {
    /// Make one range. Every field is validated by [`BusMap::admit`], never
    /// here: the constructor only packs.
    pub const fn new(space: u8, base: u64, size: u64, device: u8, perms: Perms) -> BusRange {
        BusRange {
            space,
            base,
            size,
            device,
            perms,
        }
    }
}

/// Fixed capacity: the map never grows after construction.
pub const MAX_RANGES: usize = 64;
/// Fixed capacity: the device array never grows after construction.
pub const MAX_DEVICES: usize = 8;

/// Why a range is not admitted. Construction fails closed; the failure
/// names the first bad range, never a trap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapError {
    /// A range arrives before the previous one in `(space, base)` order.
    Unsorted,
    /// A range starts before the previous range of its space ends.
    Overlap,
    /// `base + size` wraps past the addressable end.
    Wrap,
    /// A range covers no address.
    ZeroSize,
    /// The map already holds `MAX_RANGES` ranges.
    Full,
    /// A range names a device slot past the device array.
    UnknownDevice,
    /// A range is longer than the device's storage: offsets `[0, size)`
    /// would reach past the device, so no access through it can serve.
    Oversized,
}

/// A validated, sorted, disjoint range list. Built only from a board the
/// validator accepted; admission re-checks the disjointness half of
/// `bus_disjoint` so the lookup below reasons over a checked map. Ranges
/// are admitted one at a time, in `(space, base)` order; the map carries
/// the previous range's end so each admission is a neighbour check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusMap {
    ranges: [BusRange; MAX_RANGES],
    len: u8,
    last_space: u8,
    last_end: u64,
    has_last: bool,
}

impl BusMap {
    /// The empty map. An empty map routes nothing: every access is
    /// `Unmapped`, which is a valid answer, not a missing check.
    pub const fn empty() -> BusMap {
        BusMap {
            ranges: [BusRange {
                space: 0,
                base: 0,
                size: 0,
                device: 0,
                perms: Perms {
                    read: false,
                    write: false,
                },
            }; MAX_RANGES],
            len: 0,
            last_space: 0,
            last_end: 0,
            has_last: false,
        }
    }

    /// The number of admitted ranges.
    pub const fn len(self) -> u8 {
        self.len
    }

    /// Whether the map holds no ranges. An empty map routes nothing:
    /// every access is `Unmapped`.
    pub const fn is_empty(self) -> bool {
        self.len == 0
    }

    /// Whether `addr` is inside `range`: `base <= addr < base + size`.
    /// The build guarantees the end computes; the subtraction cannot wrap
    /// past a smaller base because the base check runs first. Also used
    /// by board validators, which check containment without a map.
    pub const fn contains(range: BusRange, addr: u64) -> bool {
        if addr < range.base {
            return false;
        }
        let offset = addr.wrapping_sub(range.base);
        offset < range.size
    }

    /// Admit one range at the end of the order. The range must follow the
    /// previously admitted one in `(space, base)` order with a strictly
    /// positive size; a neighbour in one space must not start before the
    /// previous end (equal starts overlap, since sizes are positive); the
    /// end must compute without wrapping; the map must have room.
    pub fn admit(map: BusMap, range: BusRange) -> Result<BusMap, MapError> {
        if range.size == 0 {
            return Err(MapError::ZeroSize);
        }
        let end = match range.base.checked_add(range.size) {
            Some(end) => end,
            None => return Err(MapError::Wrap),
        };
        if map.has_last && range.space < map.last_space {
            return Err(MapError::Unsorted);
        }
        if map.has_last && range.space == map.last_space && range.base < map.last_end {
            return Err(MapError::Overlap);
        }
        if map.len >= MAX_RANGES as u8 {
            return Err(MapError::Full);
        }
        let mut ranges = map.ranges;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..MAX_RANGES {
            if (i as u8) == map.len {
                ranges[i] = range;
            }
        }
        // Guarded above: `len` is at most 63, so the increment is exact.
        // `wrapping_add` states the closed form; `+` would trip the
        // arithmetic-side-effects deny, and `checked_add` would leave a
        // `None` arm no test can reach.
        let len = map.len.wrapping_add(1);
        Ok(BusMap {
            ranges,
            len,
            last_space: range.space,
            last_end: end,
            has_last: true,
        })
    }

    /// The range that owns `(space, addr)`, if any: the last range whose
    /// base is at or below the address. Containment is checked by the
    /// caller with [`BusMap::contains`]: a probe between two bases belongs
    /// to the earlier range exactly when it contains it.
    fn route(self, space: u8, addr: u64) -> Option<BusRange> {
        let mut found: Option<BusRange> = None;
        for i in 0..MAX_RANGES {
            if (i as u8) >= self.len {
                break;
            }
            let r = self.ranges[i];
            if r.space != space {
                continue;
            }
            if r.base > addr {
                break;
            }
            found = Some(r);
        }
        found
    }
}

/// Why a request has no data answer. Every case is a value, never a trap:
/// the bus reports and the CPU adapter maps the fault to the ISA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusFault {
    /// No range contains the address.
    Unmapped,
    /// The range denies the access class.
    ReadOnly,
    /// The address is not a multiple of the width.
    Misaligned,
    /// The access spans two ranges and reaches neither.
    Straddle,
    /// The device did not declare the width.
    WidthUnsupported,
    /// The device refused with its own code.
    DeviceRefused(u8),
}

/// The bus's whole answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusReply {
    /// Data and the PDP-8 IOT skip bit.
    Done {
        /// Read data (little-endian composition of the unit accesses).
        data: u64,
        /// The PDP-8 IOT skip: the bridge applies it after the step.
        skip: bool,
    },
    /// No data; the reason travels with it.
    Fault(BusFault),
}

// ## Devices (EMU00 4.2, 4.5)
//
// A device is a total function of its state: one unit access in, one unit
// reply and the next state out. The bus decomposes a multi-unit request
// into unit accesses and composes the reply little-endian, so a device
// only ever sees one unit at a time and the endianness rule lives in one
// place. Dispatch is static: the bus is generic over the device, and a
// board's closed device set is an enum in the board crate (follow-up).

/// One unit access: the bus's question to exactly one device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitReq {
    /// Offset into the device's storage, in units.
    offset: u64,
    /// `Some` byte to store; `None` reads.
    put: Option<u8>,
}

impl UnitReq {
    /// Pack one unit access.
    pub const fn new(offset: u64, put: Option<u8>) -> UnitReq {
        UnitReq { offset, put }
    }

    /// The storage offset.
    pub const fn offset(self) -> u64 {
        self.offset
    }

    /// The byte to store, if this access writes.
    pub const fn put(self) -> Option<u8> {
        self.put
    }
}

/// One unit reply: the device's whole answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitReply {
    /// The stored byte (after a write, the byte written).
    data: u8,
    /// The device asks the bridge to skip the next instruction (IOT).
    skip: bool,
    /// The device refused with its own code; `data` and `skip` are void.
    refused: Option<u8>,
}

impl UnitReply {
    /// Pack one unit reply.
    pub const fn new(data: u8, skip: bool, refused: Option<u8>) -> UnitReply {
        UnitReply {
            data,
            skip,
            refused,
        }
    }

    /// The stored byte.
    pub const fn data(self) -> u8 {
        self.data
    }

    /// Whether the device asks the bridge to skip.
    pub const fn skip(self) -> bool {
        self.skip
    }

    /// The refusal code, if the device refused.
    pub const fn refused(self) -> Option<u8> {
        self.refused
    }
}

/// What a device is: a closed state type with total transitions. No
/// borrowing, no heap, no effects beyond the returned state: the machine
/// owns every state and threads it by value.
pub trait Device {
    /// The device's whole state. Fixed capacity, owned by the machine.
    type State: Copy;
    /// Storage size in units; offsets at or above it are refused.
    fn size() -> u64;
    /// The blank state.
    fn init() -> Self::State;
    /// Whether the device declares an access width. The bus asks first;
    /// a device asked directly answers `WidthUnsupported` by refusing.
    fn supports_width(width: Width) -> bool;
    /// One unit access. Total: every offset and payload gets a reply and
    /// a next state, out-of-range offsets included (refused, unchanged).
    fn access(state: Self::State, req: UnitReq, tick: u64) -> (UnitReply, Self::State);
}

/// Byte-addressed RAM: the null bus's memory and every test's device.
/// Capacity is fixed at construction time by the item below.
pub const RAM_BYTES: usize = 256;

/// Byte-addressed RAM state. The field is private: only `RamDevice`
/// makes or changes it (VOS02 rule 2, via the trait).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RamState {
    bytes: [u8; RAM_BYTES],
}

/// Byte-addressed RAM. Declares every width; refuses only out-of-range
/// offsets, leaving state unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RamDevice;

impl Device for RamDevice {
    type State = RamState;

    fn size() -> u64 {
        RAM_BYTES as u64
    }

    fn init() -> RamState {
        RamState {
            bytes: [0; RAM_BYTES],
        }
    }

    fn supports_width(_width: Width) -> bool {
        true
    }

    fn access(state: RamState, req: UnitReq, _tick: u64) -> (UnitReply, RamState) {
        if req.offset() >= RAM_BYTES as u64 {
            return (
                UnitReply {
                    data: 0,
                    skip: false,
                    refused: Some(0xF0),
                },
                state,
            );
        }
        // The read/write split lives outside the scan: a `match` inside the
        // loop confuses the shape checker's shadow analysis, while the bare
        // loop with loop-variable indexing is exactly the allowed shape.
        match req.put() {
            Some(b) => RamDevice::store(state, req.offset(), b),
            None => RamDevice::load(state, req.offset()),
        }
    }
}

impl RamDevice {
    /// Store one byte at a checked offset. The caller guarantees the
    /// offset is in range; the scan still guards, so a caller bug stores
    /// nowhere instead of trapping.
    fn store(state: RamState, offset: u64, b: u8) -> (UnitReply, RamState) {
        let mut bytes = state.bytes;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..RAM_BYTES {
            if (i as u64) == offset {
                bytes[i] = b;
            }
        }
        (
            UnitReply {
                data: b,
                skip: false,
                refused: None,
            },
            RamState { bytes },
        )
    }

    /// Load one byte at a checked offset, same guard discipline as store.
    fn load(state: RamState, offset: u64) -> (UnitReply, RamState) {
        let mut data: u8 = 0;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..RAM_BYTES {
            if (i as u64) == offset {
                data = state.bytes[i];
            }
        }
        (
            UnitReply {
                data,
                skip: false,
                refused: None,
            },
            state,
        )
    }
}

// ## Bus access (EMU00 4.2)
//
// One map plus a fixed device array. An access routes, checks
// permissions, width and alignment, decomposes into unit accesses against
// one device, and composes the reply little-endian. The bus returns its
// updated self with the reply: state threads by value, and an access
// changes only the addressed device's slot.

/// The bus's own out-of-bounds code: a range that names storage past the
/// device's size, or a device id past the array. Never a device code.
pub const BUS_OOB: u8 = 0xFF;

/// One map plus a fixed device array. Slots the map never names still
/// hold valid states, so routing decides and the array never bounds-checks
/// a different question than the map already answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bus<D: Device> {
    map: BusMap,
    states: [D::State; MAX_DEVICES],
}

impl<D: Device> Bus<D> {
    /// Install the map with a full device array. Callers pad unused slots
    /// with `D::init()`: every slot is a valid state by construction.
    pub const fn new(map: BusMap, states: [D::State; MAX_DEVICES]) -> Bus<D> {
        Bus { map, states }
    }

    /// Read one unit of the device in `slot`, threading state by value.
    /// The slot whose turn it is copies back; every other slot is
    /// bit-identical afterwards (`bus_frame`).
    fn unit(
        states: [D::State; MAX_DEVICES],
        slot: u8,
        req: UnitReq,
        tick: u64,
    ) -> ([D::State; MAX_DEVICES], UnitReply) {
        let mut next = states;
        let mut reply = UnitReply {
            data: 0,
            skip: false,
            refused: Some(BUS_OOB),
        };
        for i in 0..MAX_DEVICES {
            if (i as u8) == slot {
                let (r, s) = D::access(states[i], req, tick);
                next[i] = s;
                reply = r;
            }
        }
        (next, reply)
    }
}

/// Answer one request. The checks run in report order: routing and range
/// containment (`Unmapped`, then `Straddle`), permissions, alignment,
/// declared width, device bounds; then the device sees only in-range
/// unit accesses. A request that spans two ranges reaches neither; a
/// request whose start is in no range is `Unmapped`.
pub fn bus_access<D: Device>(bus: Bus<D>, req: BusRequest, tick: u64) -> (Bus<D>, BusReply) {
    let range = match bus.map.route(req.space, req.addr) {
        Some(range) => range,
        None => return (bus, BusReply::Fault(BusFault::Unmapped)),
    };
    if !BusMap::contains(range, req.addr) {
        return (bus, BusReply::Fault(BusFault::Unmapped));
    }
    let units = req.width.units() as u64;
    let last = match req.addr.checked_add(units.wrapping_sub(1)) {
        Some(last) => last,
        None => return (bus, BusReply::Fault(BusFault::Straddle)),
    };
    if !BusMap::contains(range, last) {
        return (bus, BusReply::Fault(BusFault::Straddle));
    }
    if req.access.needs_read() && !range.perms.read {
        return (bus, BusReply::Fault(BusFault::ReadOnly));
    }
    if req.access.needs_write() && !range.perms.write {
        return (bus, BusReply::Fault(BusFault::ReadOnly));
    }
    let mask = units.wrapping_sub(1);
    if req.addr & mask != 0 {
        return (bus, BusReply::Fault(BusFault::Misaligned));
    }
    if !D::supports_width(req.width) {
        return (bus, BusReply::Fault(BusFault::WidthUnsupported));
    }
    let base_offset = req.addr.wrapping_sub(range.base);
    // Exact, not checked: containment above gives `last < end`, so
    // `offset + units = last + 1 - base <= end - base = size`, and the
    // build guarantees `end` computes. A `checked_add` here would leave
    // a `None` arm no access can reach.
    let past_end = base_offset.wrapping_add(units);
    if past_end > D::size() {
        return (bus, BusReply::Fault(BusFault::DeviceRefused(BUS_OOB)));
    }
    let slot = range.device;
    if bus.states.get(slot as usize).is_none() {
        return (bus, BusReply::Fault(BusFault::DeviceRefused(BUS_OOB)));
    }
    let payload = req.data.to_le_bytes();
    let mut bytes = [0u8; 8];
    let mut skip = false;
    let mut states = bus.states;
    for i in 0..8 {
        if (i as u64) >= units {
            break;
        }
        let put = match req.access.needs_write() {
            true => Some(payload[i]),
            false => None,
        };
        let unit_req = UnitReq {
            offset: base_offset.wrapping_add(i as u64),
            put,
        };
        let (next_states, unit_reply) = Bus::<D>::unit(states, slot, unit_req, tick);
        states = next_states;
        match unit_reply.refused {
            Some(code) => {
                return (
                    Bus {
                        map: bus.map,
                        states,
                    },
                    BusReply::Fault(BusFault::DeviceRefused(code)),
                )
            }
            None => {
                bytes[i] = unit_reply.data;
                skip = skip || unit_reply.skip;
            }
        }
    }
    let data = match req.access.needs_write() {
        true => req.data,
        false => u64::from_le_bytes(bytes),
    };
    (
        Bus {
            map: bus.map,
            states,
        },
        BusReply::Done { data, skip },
    )
}

// ## Machine loop (VOS-005 PR#2)
//
// One CPU state plus one bus plus a logical tick, all threaded by value.
// The tick is machine state advanced by the loop, never a clock read
// (VOS04 rule 7): the same machine stepped twice takes the same path,
// so traces reproduce exactly and a test controls time by construction.

/// What one CPU step says. `Continue` runs the next step; `Halt` stops
/// the run with the machine intact. A CPU that needs to report a fault
/// encodes it in its own state and halts: the loop carries no error
/// channel beyond the halt itself (fault transport is PR#3 or later).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    Continue,
    Halt,
}

/// What a CPU is: a closed state type with a total step. The step takes
/// the bus by value and returns it: a CPU that never touches the bus
/// returns it unchanged, and the type system proves it. The device type
/// rides along as an associated type so a machine names one parameter.
pub trait Cpu {
    /// The bus's device. One machine, one bus, one device type. The
    /// device type itself is `Copy`: it names the hardware and its static
    /// configuration; every mutable payload lives in `State`.
    type Device: Device + Copy;
    /// The CPU's whole state. Fixed capacity, owned by the machine.
    type State: Copy;
    /// The blank state. Halts at the first step: a forgotten CPU never
    /// spins, it stops (fail-closed by construction).
    fn init() -> Self::State;
    /// One step at `tick`. Total: every state, bus, and tick gets a next
    /// state, a bus, and an outcome.
    fn step(
        cpu: Self::State,
        bus: Bus<Self::Device>,
        tick: u64,
    ) -> (Self::State, Bus<Self::Device>, StepOutcome);
}

/// One CPU plus one bus plus the logical tick. Fields are private: only
/// [`machine_step`] advances the loop, so no caller can desynchronise
/// the tick from the steps taken.
#[derive(Clone, Copy)]
pub struct Machine<C: Cpu> {
    cpu: C::State,
    bus: Bus<C::Device>,
    tick: u64,
}

impl<C: Cpu> Machine<C> {
    /// Park a CPU state on a bus at tick zero.
    pub const fn new(cpu: C::State, bus: Bus<C::Device>) -> Machine<C> {
        Machine { cpu, bus, tick: 0 }
    }

    /// Resume a snapshot at its recorded tick.
    pub const fn with_tick(cpu: C::State, bus: Bus<C::Device>, tick: u64) -> Machine<C> {
        Machine { cpu, bus, tick }
    }

    /// The CPU state. Takes the machine by value: the machine is `Copy`,
    /// so observing never moves.
    pub const fn cpu(self) -> C::State {
        self.cpu
    }

    /// The bus. Takes the machine by value: the machine is `Copy`, so
    /// observing never moves.
    pub const fn bus(self) -> Bus<C::Device> {
        self.bus
    }

    /// Invocations so far, including a final halting one: the tick of the
    /// next step that would run.
    pub const fn tick(self) -> u64 {
        self.tick
    }
}

/// One step: the tick goes to the CPU, then advances. Tick exhaustion
/// halts the machine with everything intact: the counter never wraps,
/// so a trace can never silently restart time.
pub fn machine_step<C: Cpu>(m: Machine<C>) -> (Machine<C>, StepOutcome) {
    let (cpu, bus, outcome) = C::step(m.cpu, m.bus, m.tick);
    match m.tick.checked_add(1) {
        Some(tick) => (Machine { cpu, bus, tick }, outcome),
        None => (
            Machine {
                cpu,
                bus,
                tick: m.tick,
            },
            StepOutcome::Halt,
        ),
    }
}

// A bounded run is repetition with a runtime bound, and class C admits
// no loops, no recursion, and no closures (SH4, SH5, SH6): even a budget
// cannot be counted down in this crate. Repetition is composition, and it
// lives one layer up — the board or scheduler crate steps this machine
// until it halts or its own budget runs out (VOS-005 PR#3 or the first
// board). What this crate guarantees is that every step is total and the
// tick never wraps, so any outer loop is fail-closed by construction.

// ## Recording bus (VOS-005 PR#3)
//
// An access log for evidence: every access appends one event, and the
// log saturates instead of growing — the machine never stops for the
// observer, and a saturated log reads as truncated, never as complete.
// Fixed capacity, no heap, everything by value like the rest of the
// crate.

/// Bus events kept per log. Sized for a short evidence window, not a
/// whole run: long traces sample by draining the log and starting a new
/// one (the board harness owns that policy).
pub const MAX_EVENTS: usize = 256;

/// One recorded access: when it happened, what was asked, what answered.
/// Fields are private (VOS02 rule 2, like every other state here); the
/// getters below read them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusEvent {
    tick: u64,
    req: BusRequest,
    reply: BusReply,
}

impl BusEvent {
    /// The machine tick of the access.
    pub const fn tick(self) -> u64 {
        self.tick
    }

    /// The request as issued.
    pub const fn req(self) -> BusRequest {
        self.req
    }

    /// The reply as returned.
    pub const fn reply(self) -> BusReply {
        self.reply
    }
}

/// A fixed-capacity access log. `saturated` latches on the first dropped
/// event and never clears: a log that saw more than it kept says so.
#[derive(Clone, Copy)]
pub struct BusLog {
    events: [BusEvent; MAX_EVENTS],
    len: u16,
    saturated: bool,
}

impl BusLog {
    /// The blank log: nothing recorded, nothing dropped.
    pub const fn new() -> BusLog {
        BusLog {
            events: [BusEvent {
                tick: 0,
                req: BusRequest::new(0, Access::Load, 0, Width(1), 0),
                reply: BusReply::Fault(BusFault::Unmapped),
            }; MAX_EVENTS],
            len: 0,
            saturated: false,
        }
    }

    /// Events recorded so far.
    pub const fn len(self) -> u16 {
        self.len
    }

    /// Whether the log holds nothing.
    pub const fn is_empty(self) -> bool {
        self.len == 0
    }

    /// Whether any access was dropped for lack of room. Latches.
    pub const fn saturated(self) -> bool {
        self.saturated
    }

    /// The `i`-th event. `None` past the recorded prefix: the padding is
    /// not an event.
    pub fn event(self, i: u16) -> Option<BusEvent> {
        if i < self.len {
            self.events.get(i as usize).copied()
        } else {
            None
        }
    }
}

impl Default for BusLog {
    /// The blank log: [`BusLog::new`] as the default.
    fn default() -> BusLog {
        BusLog::new()
    }
}

/// One recorded access: run it, then append the event. A full log still
/// executes the access and reports saturation instead of recording.
/// The append loop is `for k in 0..MAX_EVENTS`, the only loop shape the
/// crate admits (SH6), and the write indexes by its variable (SH8).
pub fn recording_bus_access<D: Device + Copy>(
    bus: Bus<D>,
    log: BusLog,
    req: BusRequest,
    tick: u64,
) -> (Bus<D>, BusLog, BusReply) {
    let (bus, reply) = bus_access(bus, req, tick);
    let event = BusEvent { tick, req, reply };
    if log.len as usize >= MAX_EVENTS {
        let log = BusLog {
            saturated: true,
            ..log
        };
        return (bus, log, reply);
    }
    let mut events = log.events;
    // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
    #[allow(clippy::needless_range_loop)]
    for k in 0..MAX_EVENTS {
        if k == log.len as usize {
            events[k] = event;
        }
    }
    let log = BusLog {
        events,
        len: log.len.saturating_add(1),
        saturated: log.saturated,
    };
    (bus, log, reply)
}

// ## Board validator (VOS-005 PR#4)
//
// One call from a board's range list to a `BusMap`: the ranges arrive
// in `(space, base)` order and each names a device slot whose storage
// covers the whole range. The first bad range fails the build with its
// reason; a board that validates reasons over a disjoint map with
// total device ids (EMU00 `board_disjoint`, `board_total_ids`).
// Order, overlap, wrap, zero-size and capacity ride on
// [`BusMap::admit`]; the validator adds the two board-level checks
// admission cannot see. Content runs before position: a range that
// names nothing is bad regardless of where it sits.

/// Validate a board's used prefix of ranges into a map. The array
/// travels by value like every other state here (SH10): the board
/// owns the packing and the validator consumes the copy.
pub fn validate_board<D: Device>(
    ranges: [BusRange; MAX_RANGES],
    len: u8,
) -> Result<BusMap, MapError> {
    let mut map = BusMap::empty();
    // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
    #[allow(clippy::needless_range_loop)]
    for i in 0..MAX_RANGES {
        if (i as u8) >= len {
            break;
        }
        let range = ranges[i];
        if range.device >= MAX_DEVICES as u8 {
            return Err(MapError::UnknownDevice);
        }
        if range.size > D::size() {
            return Err(MapError::Oversized);
        }
        map = BusMap::admit(map, range)?;
    }
    Ok(map)
}
