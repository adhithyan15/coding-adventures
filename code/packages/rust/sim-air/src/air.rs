//! The scheduler and the medium (RAD01 sections 4 and 5).
//!
//! # Total order
//!
//! Every event has the key `(time, round, class, tie)`. `round` starts at 0 at
//! each instant; an event made for the current instant goes to the next round.
//!
//! | class | event | tie |
//! |---|---|---|
//! | 0 | script action | entry number |
//! | 1 | end of a transmission | `(sequence, 0, 0)` |
//! | 1 | arrival, or a held frame handed over | `(sequence, copy + 1, receiver)` |
//! | 2 | alarm | `(device, alarm number)` |
//!
//! So nothing depends on the order devices were listed in, or on any hash.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use crate::clock::{DeviceClock, MAX_DRIFT_PPB};
use crate::draw::{draw, happens, purpose};
use crate::port::{Port, RadioEvent};
use crate::power::{beats, linear, sir_db, Levels};
use crate::trace::RECORD_LEN;
use crate::{
    Action, AirError, Channel, Effect, Fault, Limit, Pattern, Profile, Reason, Record, Rule,
    RuleId, TraceEvent, Until, World,
};

/// The tie of a held frame's deadline: above any copy number.
const RELEASE: u64 = 17;
/// Times stay below this.
pub(crate) const MAX_TIME: u64 = 1 << 63;
/// The longest link delay.
const MAX_DELAY_NS: u32 = 10_000_000;
/// A finished transmission older than this can disturb nothing any more: it is
/// more than the longest airtime, delay and turnaround together.
const HORIZON_NS: u64 = 100_000_000;
/// Alarms one device may have set or unread.
const MAX_ALARMS: usize = 8;
/// Stretches of other power looked at for one reception.
pub(crate) const MAX_INTERVALS: u64 = 200_000;

/// Names a device in one [`Air`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DeviceId(pub u16);

/// One direction of a link. A pair with no link hears nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    /// Path loss in hundredths of a dB, at most 20,000.
    pub loss_cdb: u16,
    /// Propagation delay, at most 10 ms.
    pub delay_ns: u32,
}

/// A device to add.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceSpec {
    /// Its radio type. For an interferer only its place in the spectrum
    /// matters, which is `interferer`'s channel.
    pub profile: Profile,
    /// Transmit power, hundredths of a dBm, -10,000 to 3,000.
    pub tx_cdbm: i32,
    /// Where its clock starts.
    pub clock_offset_ns: u64,
    /// Parts per billion, within 500,000 either way.
    pub drift_ppb: i32,
    /// Whether it is handed frames with damaged bytes.
    pub accepts_bad_fcs: bool,
    /// Set for a device that only emits power.
    pub interferer: Option<(Channel, Pattern)>,
}

impl DeviceSpec {
    /// A radio at 0 dBm with a true clock.
    pub const fn radio(profile: Profile) -> Self {
        Self {
            profile,
            tx_cdbm: 0,
            clock_offset_ns: 0,
            drift_ppb: 0,
            accepts_bad_fcs: false,
            interferer: None,
        }
    }

    /// An interferer emitting `pattern` on `channel` at `tx_cdbm`.
    pub const fn interferer(channel: Channel, pattern: Pattern, tx_cdbm: i32) -> Self {
        let mut spec = Self::radio(Profile::ieee802154());
        spec.tx_cdbm = tx_cdbm;
        spec.interferer = Some((channel, pattern));
        spec
    }
}

/// The bounds of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Devices, at most 256.
    pub devices: usize,
    /// Events waiting.
    pub pending_events: usize,
    /// Transmissions remembered.
    pub history: usize,
    /// Rules and actions together.
    pub script: usize,
    /// Unread frames per device.
    pub queue: usize,
    /// Trace records.
    pub trace_records: usize,
    /// Trace bytes, encoded.
    pub trace_bytes: usize,
    /// Events processed in the run.
    pub budget: u64,
    /// Rounds at one instant.
    pub rounds: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            devices: 256,
            pending_events: 10_000,
            history: 10_000,
            script: 10_000,
            queue: 32,
            trace_records: 1_000_000,
            trace_bytes: 64 << 20,
            budget: 10_000_000,
            rounds: 10_000,
        }
    }
}

enum Queued {
    Frame {
        bytes: Vec<u8>,
        rssi: i32,
        fcs_ok: bool,
    },
    TxDone(u64),
    Alarm(u64),
}

struct Device {
    spec: DeviceSpec,
    channel: Option<Channel>,
    /// Tuned to `channel` since this air time.
    since: u64,
    clock: DeviceClock,
    queue: VecDeque<Queued>,
    dropped: u32,
    sent: u64,
    /// A frame is on the air, or its `TxDone` is unread.
    outstanding: bool,
    alarms: usize,
    alarm_number: u64,
}

/// A frame that was put on the air.
struct Transmission {
    sequence: u64,
    sender: u16,
    number: u64,
    /// What it was sent on, whatever the sender does afterwards.
    channel: Channel,
    start: u64,
    end: u64,
    frame: Vec<u8>,
}

/// What is on its way to one radio.
#[derive(Clone)]
struct Arrival {
    sent: Arc<Transmission>,
    receiver: u16,
    rssi: i32,
    delay: u64,
    /// The two were partitioned when it was sent.
    cut: bool,
}

/// A frame that the air delivered, on its way through the rules.
#[derive(Clone)]
struct Handover {
    sent: Arc<Transmission>,
    receiver: u16,
    center_khz: u32,
    rssi: i32,
    fcs_ok: bool,
    bytes: Vec<u8>,
}

enum Event {
    Script(usize),
    End { sender: u16, sequence: u64 },
    Arrive(Arrival),
    Hand(Handover),
    Release(u64),
    Alarm { device: u16, deadline_us: u64 },
}

type Key = (u64, u32, u8, [u64; 3]);

struct Held {
    id: u64,
    after: u8,
    frame: Handover,
    /// How late, and how many times, to hand it over once released.
    delay: u64,
    copies: u8,
    /// Rules that have fired only when it is released.
    pending: Vec<usize>,
}

/// Stretches `(start, end, power)`, and how many were looked at for them.
type Stretches = (Vec<(u64, u64, u128)>, u64);

/// One effect really done to a frame: by which rule, what the trace calls it,
/// and the bit, for a flip.
type Done = (usize, Fault, Option<usize>);

struct RuleState {
    rule: Rule,
    seen: u32,
    fired: bool,
    cleared: bool,
}

/// The medium's verdict: the bytes and whether they are undamaged, or why not;
/// then the frequency.
type Heard = (Result<(Vec<u8>, bool), Reason>, u32);

/// The medium, its devices and everything that will happen.
pub struct Air {
    seed: u64,
    limits: Limits,
    now: u64,
    round: u32,
    processed: u64,
    failed: Option<AirError>,
    devices: Vec<Device>,
    links: BTreeMap<(u16, u16), Link>,
    queue: BTreeMap<Key, Event>,
    history: Vec<Arc<Transmission>>,
    sequence: u64,
    rules: Vec<RuleState>,
    actions: Vec<(Action, bool)>,
    /// Devices on the far side of a partition.
    apart: Vec<u16>,
    held: Vec<Held>,
    held_count: u64,
    trace: Vec<Record>,
    trace_bytes: usize,
    #[cfg(test)]
    drawn: u64,
}

impl Air {
    /// An empty air. `seed` is the only source of chance.
    pub fn new(seed: u64, limits: Limits) -> Self {
        Self {
            seed,
            limits,
            now: 0,
            round: 0,
            processed: 0,
            failed: None,
            devices: Vec::new(),
            links: BTreeMap::new(),
            queue: BTreeMap::new(),
            history: Vec::new(),
            sequence: 0,
            rules: Vec::new(),
            actions: Vec::new(),
            apart: Vec::new(),
            held: Vec::new(),
            held_count: 0,
            trace: Vec::new(),
            trace_bytes: 0,
            #[cfg(test)]
            drawn: 0,
        }
    }

    /// Air time, in nanoseconds.
    pub fn now(&self) -> u64 {
        self.now
    }

    /// Everything that happened so far.
    pub fn trace(&self) -> &[Record] {
        &self.trace
    }

    /// The seed, for [`crate::encode_trace`].
    pub fn seed(&self) -> u64 {
        self.seed
    }

    fn healthy(&self) -> Result<(), AirError> {
        self.failed.map_or(Ok(()), Err)
    }

    /// Record a failure that ends the run.
    fn fail(&mut self, error: AirError) -> AirError {
        self.failed = Some(error);
        error
    }

    fn known(&self, d: DeviceId) -> Result<usize, AirError> {
        let at = usize::from(d.0);
        match at < self.devices.len() {
            true => Ok(at),
            false => Err(AirError::UnknownDevice),
        }
    }

    fn radio(&self, d: DeviceId) -> Result<usize, AirError> {
        let at = self.known(d)?;
        match self.devices[at].spec.interferer {
            None => Ok(at),
            Some(_) => Err(AirError::UnknownDevice),
        }
    }

    /// Add a device. It has no links and, if a radio, is switched off.
    pub fn add_device(&mut self, spec: DeviceSpec) -> Result<DeviceId, AirError> {
        self.healthy()?;
        if self.devices.len() >= self.limits.devices.min(256) {
            return Err(AirError::LimitReached(Limit::Devices));
        }
        spec.profile.check()?;
        if let Some((_, pattern)) = spec.interferer {
            pattern.check()?;
        }
        let sound = (-10_000..=3_000).contains(&spec.tx_cdbm)
            && (-MAX_DRIFT_PPB..=MAX_DRIFT_PPB).contains(&spec.drift_ppb)
            && spec.clock_offset_ns < MAX_TIME;
        if !sound {
            return Err(AirError::InvalidValue);
        }
        let id = DeviceId(self.devices.len() as u16);
        self.devices.push(Device {
            spec,
            channel: None,
            since: 0,
            clock: DeviceClock::new(spec.clock_offset_ns, spec.drift_ppb),
            queue: VecDeque::new(),
            dropped: 0,
            sent: 0,
            outstanding: false,
            alarms: 0,
            alarm_number: 0,
        });
        Ok(id)
    }

    fn check_link(&self, from: DeviceId, to: DeviceId, link: Option<Link>) -> Result<(), AirError> {
        self.known(from)?;
        self.known(to)?;
        let sound =
            from != to && link.is_none_or(|l| l.loss_cdb <= 20_000 && l.delay_ns <= MAX_DELAY_NS);
        match sound {
            true => Ok(()),
            false => Err(AirError::InvalidValue),
        }
    }

    /// Set or remove what `to` hears of `from`.
    pub fn set_link(
        &mut self,
        from: DeviceId,
        to: DeviceId,
        link: Option<Link>,
    ) -> Result<(), AirError> {
        self.healthy()?;
        self.check_link(from, to, link)?;
        match link {
            Some(link) => self.links.insert((from.0, to.0), link),
            None => self.links.remove(&(from.0, to.0)),
        };
        Ok(())
    }

    /// One device's port.
    pub fn port(&mut self, device: DeviceId) -> Port<'_> {
        Port { air: self, device }
    }

    fn scripted(&self) -> Result<(), AirError> {
        match self.rules.len() + self.actions.len() < self.limits.script {
            true => Ok(()),
            false => Err(AirError::LimitReached(Limit::Script)),
        }
    }

    /// Put a fault rule in force.
    pub fn add_rule(&mut self, rule: Rule) -> Result<RuleId, AirError> {
        self.healthy()?;
        self.scripted()?;
        for device in [rule.from, rule.to].into_iter().flatten() {
            self.known(device)?;
        }
        if !rule.sound() {
            return Err(AirError::InvalidValue);
        }
        self.rules.push(RuleState {
            rule,
            seen: 0,
            fired: false,
            cleared: false,
        });
        Ok(RuleId(self.rules.len() - 1))
    }

    /// End a rule now.
    pub fn clear(&mut self, rule: RuleId) -> Result<(), AirError> {
        self.healthy()?;
        let state = self.rules.get_mut(rule.0).ok_or(AirError::InvalidValue)?;
        state.cleared = !flawed!(clear_ignored);
        Ok(())
    }

    fn check_action(&self, action: &Action) -> Result<(), AirError> {
        let radio = |d: DeviceId| self.radio(d).map(|_| ());
        match action {
            Action::Partition(side) if side.len() > self.devices.len() => {
                Err(AirError::InvalidValue)
            }
            Action::Partition(side) => side.iter().try_for_each(|&d| self.known(d).map(|_| ())),
            Action::Heal => Ok(()),
            Action::Clear(rule) => match rule.0 < self.rules.len() {
                true => Ok(()),
                false => Err(AirError::InvalidValue),
            },
            Action::SetLink(from, to, link) => self.check_link(*from, *to, *link),
            Action::Listen(d, _) => radio(*d),
            Action::Jump(d, ns) => {
                radio(*d)?;
                match *ns < MAX_TIME {
                    true => Ok(()),
                    false => Err(AirError::InvalidValue),
                }
            }
            Action::Drift(d, ppb) => {
                radio(*d)?;
                match (-MAX_DRIFT_PPB..=MAX_DRIFT_PPB).contains(ppb) {
                    true => Ok(()),
                    false => Err(AirError::InvalidValue),
                }
            }
        }
    }

    /// Schedule a change of the world at air time `at`, not in the past.
    pub fn at(&mut self, at: u64, action: Action) -> Result<(), AirError> {
        self.healthy()?;
        self.scripted()?;
        self.check_action(&action)?;
        if at < self.now || at >= MAX_TIME {
            return Err(AirError::InvalidValue);
        }
        self.room(1)?;
        let entry = self.actions.len();
        self.actions.push((action, false));
        self.push(at, 0, [entry as u64, 0, 0], Event::Script(entry))
    }

    fn room(&self, events: usize) -> Result<(), AirError> {
        match self.queue.len() + events <= self.limits.pending_events {
            true => Ok(()),
            false => Err(AirError::LimitReached(Limit::PendingEvents)),
        }
    }

    /// Queue an event, in a later round if it is for this instant.
    fn push(&mut self, at: u64, class: u8, tie: [u64; 3], event: Event) -> Result<(), AirError> {
        if at >= MAX_TIME {
            return Err(self.fail(AirError::TimeOverflow));
        }
        let at = at.max(self.now);
        let round = if at == self.now { self.round + 1 } else { 0 };
        if round > self.limits.rounds {
            return Err(self.fail(AirError::Livelock));
        }
        if self.queue.len() >= self.limits.pending_events {
            return Err(self.fail(AirError::LimitReached(Limit::PendingEvents)));
        }
        self.queue.insert((at, round, class, tie), event);
        Ok(())
    }

    fn record(&mut self, record: Record) -> Result<(), AirError> {
        let bytes = self.trace_bytes + RECORD_LEN + record.bytes.len();
        if self.trace.len() >= self.limits.trace_records || bytes > self.limits.trace_bytes {
            return Err(self.fail(AirError::TraceFull));
        }
        self.trace_bytes = bytes;
        self.trace.push(record);
        Ok(())
    }

    fn note(
        &mut self,
        frame: (u64, u16, u32, i32),
        event: TraceEvent,
        bytes: Vec<u8>,
    ) -> Result<(), AirError> {
        let (sequence, device, center_khz, rssi) = frame;
        self.record(Record {
            at: self.now,
            sequence,
            device,
            event,
            center_khz,
            rssi: Some(rssi),
            bytes,
        })
    }

    fn world(&mut self, device: u16, change: World) -> Result<(), AirError> {
        self.record(Record {
            at: self.now,
            sequence: 0,
            device,
            event: TraceEvent::World(change),
            center_khz: 0,
            rssi: None,
            bytes: Vec::new(),
        })
    }

    fn cut(&self, a: u16, b: u16) -> bool {
        self.apart.contains(&a) != self.apart.contains(&b)
    }

    pub(crate) fn chance(&mut self, words: [u64; 5], ppb: u32) -> bool {
        #[cfg(test)]
        let words = self.spoil(words);
        happens(draw(self.seed, words), ppb)
    }

    /// The defects of a shared random stream.
    #[cfg(test)]
    fn spoil(&mut self, mut words: [u64; 5]) -> [u64; 5] {
        self.drawn += 1;
        if flawed!(draws_in_sequence) {
            words[4] ^= self.drawn << 32;
        }
        if flawed!(draws_from_outside_the_run) {
            words[4] ^= crate::flaws::next_outside() << 32;
        }
        words
    }

    pub(crate) fn set_channel(
        &mut self,
        d: DeviceId,
        channel: Option<Channel>,
    ) -> Result<(), AirError> {
        self.healthy()?;
        let at = self.radio(d)?;
        let now = self.now;
        let device = &mut self.devices[at];
        if device.channel != channel {
            device.channel = channel;
            device.since = now;
        }
        if channel.is_none() {
            // A radio switched off keeps only the completion it owes.
            device.queue.retain(|q| matches!(q, Queued::TxDone(_)));
            device.alarms = 0;
            device.dropped = 0;
            self.queue
                .retain(|_, e| !matches!(e, Event::Alarm { device, .. } if *device == d.0));
        }
        Ok(())
    }

    pub(crate) fn local_us(&mut self, d: DeviceId) -> Result<u64, AirError> {
        self.healthy()?;
        let at = self.radio(d)?;
        Ok(self.devices[at].clock.local(self.now) / 1_000)
    }

    pub(crate) fn set_alarm(&mut self, d: DeviceId, deadline_us: u64) -> Result<(), AirError> {
        self.healthy()?;
        let at = self.radio(d)?;
        if self.devices[at].alarms >= MAX_ALARMS {
            return Err(AirError::LimitReached(Limit::Alarms));
        }
        let target = deadline_us
            .checked_mul(1_000)
            .ok_or(AirError::InvalidValue)?;
        let due = self.devices[at].clock.air_time_for(target).max(self.now);
        if due >= MAX_TIME {
            return Err(AirError::InvalidValue);
        }
        self.room(1)?;
        let device = &mut self.devices[at];
        device.alarms += 1;
        device.alarm_number += 1;
        let tie = [u64::from(d.0), device.alarm_number, 0];
        self.push(
            due,
            2,
            tie,
            Event::Alarm {
                device: d.0,
                deadline_us,
            },
        )
    }

    /// Alarms were placed with the old clock: place them again.
    fn replace_alarms(&mut self, device: u16) -> Result<(), AirError> {
        let found: Vec<(Key, u64)> = self
            .queue
            .iter()
            .filter_map(|(key, event)| match event {
                Event::Alarm {
                    device: d,
                    deadline_us,
                } if *d == device => Some((*key, *deadline_us)),
                _ => None,
            })
            .collect();
        for (key, deadline_us) in found {
            self.queue.remove(&key);
            let clock = self.devices[usize::from(device)].clock;
            let due = clock.air_time_for(deadline_us.saturating_mul(1_000));
            let event = Event::Alarm {
                device,
                deadline_us,
            };
            self.push(due, 2, key.3, event)?;
        }
        Ok(())
    }

    pub(crate) fn transmit(&mut self, d: DeviceId, frame: &[u8]) -> Result<u64, AirError> {
        self.healthy()?;
        let at = self.radio(d)?;
        let sender = &self.devices[at];
        let channel = sender.channel.ok_or(AirError::Off)?;
        let profile = sender.spec.profile;
        if frame.is_empty() || frame.len() > usize::from(profile.max_frame) {
            return Err(AirError::BadLength);
        }
        if sender.outstanding {
            return Err(AirError::Busy);
        }
        let start = self.now;
        let end = start + profile.airtime.of(frame.len());

        let sent = Arc::new(Transmission {
            sequence: self.sequence + 1,
            sender: d.0,
            number: self.devices[at].sent + 1,
            channel,
            start,
            end,
            frame: frame.to_vec(),
        });

        // Who is in range: on this channel with this radio type, and reached
        // above the noise.
        let mut arrivals = Vec::new();
        for (i, device) in self.devices.iter().enumerate() {
            let receiver = i as u16;
            let tuned = device.spec.interferer.is_none()
                && device.spec.profile == profile
                && device.channel == Some(channel);
            let Some(link) = self.links.get(&(d.0, receiver)) else {
                continue;
            };
            let rssi = self.devices[at].spec.tx_cdbm - i32::from(link.loss_cdb);
            if tuned && rssi > profile.noise_cdbm {
                arrivals.push(Arrival {
                    sent: Arc::clone(&sent),
                    receiver,
                    rssi,
                    delay: u64::from(link.delay_ns),
                    cut: self.cut(d.0, receiver),
                });
            }
        }

        // Every limit, before anything changes.
        self.history.retain(|t| t.end + HORIZON_NS >= start);
        let full = self.history.len() >= self.limits.history;
        if full && !flawed!(limit_checked_late) {
            return Err(AirError::LimitReached(Limit::History));
        }
        self.room(arrivals.len() + 1)?;
        if end >= MAX_TIME {
            return Err(AirError::InvalidValue);
        }

        self.sequence += 1;
        let sequence = self.sequence;
        self.record(Record {
            at: start,
            sequence,
            device: d.0,
            event: TraceEvent::Tx,
            center_khz: channel.center_khz,
            rssi: None,
            bytes: frame.to_vec(),
        })?;
        let device = &mut self.devices[at];
        device.outstanding = true;
        device.sent += 1;
        self.history.push(sent);
        if full {
            return Err(AirError::LimitReached(Limit::History));
        }
        let end_tie = if flawed!(end_after_arrivals) {
            [sequence, u64::MAX, u64::MAX]
        } else {
            [sequence, 0, 0]
        };
        self.push(
            end,
            1,
            end_tie,
            Event::End {
                sender: d.0,
                sequence,
            },
        )?;
        for arrival in arrivals {
            let mut due = end + arrival.delay;
            if flawed!(delivered_at_start) {
                due = start;
            }
            let tie = [sequence, 1, u64::from(arrival.receiver)];
            self.push(due, 1, tie, Event::Arrive(arrival))?;
        }
        Ok(sequence)
    }

    /// The channel of a transmission or interferer, and its power at `at`.
    fn level_at(&self, from: u16, at: u16) -> Option<(u128, u64)> {
        let link = self.links.get(&(from, at))?;
        if self.cut(from, at) {
            return None;
        }
        let rssi = self.devices[usize::from(from)].spec.tx_cdbm - i32::from(link.loss_cdb);
        Some((linear(rssi), u64::from(link.delay_ns)))
    }

    /// The part of `power` on `emitted` that falls in `heard`.
    fn share(power: u128, emitted: Channel, heard: Channel) -> u128 {
        power * u128::from(emitted.overlap_khz(heard)) / u128::from(emitted.width_khz.max(1))
    }

    /// Refuse, and end the run, when one reception would look at too many
    /// stretches.
    fn bounded(&mut self, looked: u64) -> Result<(), AirError> {
        match (looked <= MAX_INTERVALS) | flawed!(uncapped_reception) {
            true => Ok(()),
            false => Err(self.fail(AirError::LimitReached(Limit::Intervals))),
        }
    }

    /// Everything else heard by `receiver` on `channel` during `[from, to)`,
    /// as intervals of constant power; and how many were looked at.
    fn others(
        &mut self,
        receiver: u16,
        channel: Channel,
        from: u64,
        to: u64,
        except: u64,
    ) -> Result<Stretches, AirError> {
        let mut found = Vec::new();
        let mut looked = 0u64;
        for t in &self.history {
            let Some((power, delay)) = self.level_at(t.sender, receiver) else {
                continue;
            };
            if t.sequence == except {
                continue;
            }
            if flawed!(first_one_wins) && t.sequence > except {
                continue;
            }
            let emitted = t.channel;
            let (start, end) = (t.start + delay, t.end + delay);
            let touches = if flawed!(closed_intervals) {
                start <= to && from <= end
            } else {
                start < to && from < end
            };
            if touches {
                looked += 1;
                found.push((start, end, Self::share(power, emitted, channel)));
            }
        }
        for i in 0..self.devices.len() {
            let Some((emitted, pattern)) = self.devices[i].spec.interferer else {
                continue;
            };
            let Some((power, delay)) = self.level_at(i as u16, receiver) else {
                continue;
            };
            let power = Self::share(power, emitted, channel);
            let (from, to) = (from.saturating_sub(delay), to.saturating_sub(delay));
            // How many there are is known, and bounded, before any is made.
            let slots = match pattern {
                Pattern::Constant => 1,
                Pattern::Periodic { period_ns: ns, .. } | Pattern::Bursty { slot_ns: ns, .. } => {
                    to / ns - from / ns + 1
                }
            };
            looked = looked.saturating_add(slots);
            self.bounded(looked)?;
            let begins = |k: u64, ns: u64| k.saturating_mul(ns).saturating_add(delay);
            match pattern {
                Pattern::Constant => found.push((0, MAX_TIME, power)),
                Pattern::Periodic { on_ns, period_ns } => {
                    for k in from / period_ns..=to / period_ns {
                        let start = begins(k, period_ns);
                        found.push((start, start.saturating_add(on_ns), power));
                    }
                }
                Pattern::Bursty { slot_ns, on_ppb } => {
                    for k in from / slot_ns..=to / slot_ns {
                        if self.chance([purpose::BURST, i as u64, k, 0, 0], on_ppb) {
                            let start = begins(k, slot_ns);
                            found.push((start, start.saturating_add(slot_ns), power));
                        }
                    }
                }
            }
        }
        self.bounded(looked)?;
        Ok((found, looked))
    }

    /// Why the medium does not give this arrival to its radio, or the bytes it
    /// gives and whether they are undamaged.
    fn hear(&mut self, arrival: &Arrival) -> Result<Heard, AirError> {
        let sent = &arrival.sent;
        let (sequence, sender, number) = (sent.sequence, sent.sender, sent.number);
        let (sent_at, channel) = (sent.start, sent.channel);
        let frame = sent.frame.clone();
        let device = &self.devices[usize::from(arrival.receiver)];
        let profile = device.spec.profile;
        let accepts_bad = device.spec.accepts_bad_fcs;
        let start = sent_at + arrival.delay;
        let end = start + profile.airtime.of(frame.len());
        let khz = channel.center_khz;
        let lost = |reason| Ok((Err(reason), khz));

        if arrival.cut && !flawed!(partition_at_transmit_only) {
            return lost(Reason::Partitioned);
        }
        let partitioned = if flawed!(partition_at_transmit_only) {
            arrival.cut
        } else {
            self.cut(sender, arrival.receiver)
        };
        if partitioned {
            return lost(Reason::Partitioned);
        }
        if device.channel != Some(channel) || device.since > start {
            return lost(Reason::NotListening);
        }
        // Half duplex: it sent, or was still turning back from sending, while
        // the frame arrived.
        let turn = u64::from(profile.turnaround_ns);
        let deaf = self
            .history
            .iter()
            .any(|t| t.sender == arrival.receiver && t.start < end && start < t.end + turn);
        if deaf && !flawed!(no_half_duplex) {
            return lost(Reason::Deaf);
        }
        if arrival.rssi < profile.sensitivity_cdbm {
            return lost(Reason::TooWeak);
        }
        let (others, looked) = self.others(arrival.receiver, channel, start, end, sequence)?;
        // The work counts as events do, so a run's budget bounds it all.
        if !flawed!(work_not_counted) {
            self.processed = self.processed.saturating_add(looked);
        }
        if self.processed > self.limits.budget {
            return Err(self.fail(AirError::BudgetExhausted));
        }
        let (signal, noise) = (linear(arrival.rssi), linear(profile.noise_cdbm));
        let levels = Levels::new(&others, noise);
        if !levels.all(start, end, |sum| beats(signal, sum, profile.capture_cdb)) {
            return lost(Reason::Collision);
        }

        let mut bytes = frame;
        let mut damaged = false;
        let words = |purpose, i| {
            [
                purpose,
                u64::from(sender),
                number,
                u64::from(arrival.receiver),
                i,
            ]
        };
        for (i, byte) in bytes.iter_mut().enumerate() {
            let t = start + profile.airtime.byte_start(i);
            let ratio = sir_db(signal, levels.at(t));
            let ppb = profile
                .errors
                .iter()
                .find(|(bound, _)| ratio < *bound)
                .map_or(0, |(_, ppb)| *ppb);
            if ppb > 0 && self.chance(words(purpose::BYTE_DAMAGE, i as u64), ppb) {
                let which = draw(self.seed, words(purpose::WHICH_BIT, i as u64));
                *byte ^= 1 << (which % 8);
                damaged = true;
            }
        }
        match damaged && !accepts_bad {
            true => lost(Reason::BitErrors),
            false => Ok((Ok((bytes, !damaged)), khz)),
        }
    }

    fn arrive(&mut self, arrival: Arrival) -> Result<(), AirError> {
        let (heard, khz) = self.hear(&arrival)?;
        let tag = (arrival.sent.sequence, arrival.receiver, khz, arrival.rssi);
        let (bytes, fcs_ok) = match heard {
            Ok(heard) => heard,
            Err(_) if flawed!(loss_without_record) => return Ok(()),
            Err(reason) => return self.note(tag, TraceEvent::Lost(reason), Vec::new()),
        };
        if !fcs_ok {
            self.note(tag, TraceEvent::Fault(Fault::BitErrors), Vec::new())?;
        }
        let frame = Handover {
            sent: arrival.sent,
            receiver: arrival.receiver,
            center_khz: khz,
            rssi: arrival.rssi,
            fcs_ok,
            bytes,
        };
        self.apply_rules(frame)
    }

    /// Which rules match this frame, in the order they were added. Matching is
    /// not yet firing.
    fn firing(&mut self, frame: &Handover) -> Vec<(usize, Effect)> {
        let sent = &frame.sent;
        let (sent_at, number, sender) = (sent.start, sent.number, sent.sender);
        let mut effects = Vec::new();
        for i in 0..self.rules.len() {
            let state = &mut self.rules[i];
            let rule = state.rule;
            let in_time = sent_at >= rule.from_ns
                && match rule.until {
                    Until::At(end) => sent_at < end,
                    Until::Cleared | Until::Forever => true,
                };
            let link = rule.from.is_none_or(|d| d.0 == sender)
                && rule.to.is_none_or(|d| d.0 == frame.receiver);
            if state.cleared || !in_time || !link {
                continue;
            }
            state.seen = state.seen.saturating_add(1);
            if state.seen <= rule.skip {
                continue;
            }
            let words = [
                purpose::RULE,
                u64::from(sender),
                number,
                u64::from(frame.receiver),
                i as u64,
            ];
            if self.chance(words, rule.chance_ppb) {
                // The defect of SA-2: matching taken for doing.
                self.rules[i].fired |= flawed!(fires_without_effect);
                effects.push((i, rule.effect));
            }
        }
        effects
    }

    fn fired(&mut self, rules: &[usize]) {
        for &i in rules {
            self.rules[i].fired = true;
        }
    }

    fn apply_rules(&mut self, mut frame: Handover) -> Result<(), AirError> {
        let sequence = frame.sent.sequence;
        let tag = (sequence, frame.receiver, frame.center_khz, frame.rssi);
        let matched = self.firing(&frame);
        // A lost frame shows no other effect.
        if let Some(&(i, _)) = matched.iter().find(|(_, e)| *e == Effect::Drop) {
            self.fired(&[i]);
            return self.note(tag, TraceEvent::Lost(Reason::Injected), Vec::new());
        }
        // Of several `Copies` or `Reorder`, the last one added decides.
        let last = |wanted: fn(&Effect) -> bool| {
            let found = matched.iter().rev().find(|(_, e)| wanted(e));
            found.map(|(i, _)| *i)
        };
        let last_copies = last(|e| matches!(e, Effect::Copies(_)));
        let last_reorder = last(|e| matches!(e, Effect::Reorder { .. }));
        let (mut delay, mut copies, mut reorder) = (0u64, 1u8, None);
        let mut done: Vec<Done> = Vec::new();
        for &(i, effect) in &matched {
            match effect {
                Effect::Drop => {}
                Effect::Delay(ns) => {
                    delay = delay.saturating_add(ns);
                    done.push((i, Fault::Delay, None));
                }
                Effect::Copies(k) => {
                    if Some(i) == last_copies {
                        copies = k;
                        done.push((i, Fault::Copies, None));
                    }
                }
                Effect::Reorder { after, deadline_ns } => {
                    if Some(i) == last_reorder {
                        reorder = Some((i, after, deadline_ns));
                        done.push((i, Fault::Reorder, None));
                    }
                }
                Effect::FlipBit(offset) => {
                    // A delivered frame is never empty unless cut to nothing.
                    let bits = frame.bytes.len() * 8;
                    if bits == 0 {
                        continue;
                    }
                    let bit = offset as usize % bits;
                    if let Some(byte) = frame.bytes.get_mut(bit / 8) {
                        *byte ^= 1 << (bit % 8);
                    }
                    // A second flip of a bit undoes the first: neither is left.
                    match done.iter().position(|d| d.2 == Some(bit)) {
                        Some(earlier) => {
                            done.remove(earlier);
                        }
                        None => done.push((i, Fault::FlipBit, Some(bit))),
                    }
                }
                Effect::Truncate(len) => {
                    let len = usize::from(len);
                    if len < frame.bytes.len() {
                        frame.bytes.truncate(len);
                        // Flips in what was cut off are gone with it.
                        done.retain(|d| d.2.is_none_or(|bit| bit / 8 < len));
                        done.push((i, Fault::Truncate, None));
                    }
                }
            }
        }
        if !flawed!(silent_alteration) {
            for &(_, fault, _) in &done {
                self.note(tag, TraceEvent::Fault(fault), Vec::new())?;
            }
        }
        if let Some((rule, after, deadline_ns)) = reorder {
            // Holding is done now; the rest only when the frame is let go.
            self.fired(&[rule]);
            let pending = done.iter().map(|d| d.0).filter(|&i| i != rule).collect();
            self.held_count += 1;
            let id = self.held_count;
            let due = self.now.saturating_add(deadline_ns);
            self.held.push(Held {
                id,
                after,
                frame,
                delay,
                copies,
                pending,
            });
            // After every copy number, so it never shares a key.
            let tie = [tag.0, RELEASE, u64::from(tag.1)];
            return self.push(due, 1, tie, Event::Release(id));
        }
        let rules: Vec<usize> = done.iter().map(|d| d.0).collect();
        self.fired(&rules);
        self.schedule(&frame, delay, copies)
    }

    /// Queue the handing over of a frame, `copies` times, `delay` from now.
    fn schedule(&mut self, frame: &Handover, delay: u64, copies: u8) -> Result<(), AirError> {
        for copy in 0..copies {
            let due = self.now.saturating_add(delay);
            let tie = [
                frame.sent.sequence,
                u64::from(copy) + 1,
                u64::from(frame.receiver),
            ];
            self.push(due, 1, tie, Event::Hand(frame.clone()))?;
        }
        Ok(())
    }

    /// Give a frame to its radio, and count it against frames held back on the
    /// same link.
    fn hand(&mut self, frame: Handover) -> Result<(), AirError> {
        let sequence = frame.sent.sequence;
        let tag = (sequence, frame.receiver, frame.center_khz, frame.rssi);
        let link = (frame.sent.sender, frame.receiver);
        let queue = self.limits.queue;
        let device = &mut self.devices[usize::from(frame.receiver)];
        if device.channel.is_none() {
            return self.note(tag, TraceEvent::Lost(Reason::NotListening), Vec::new());
        }
        let frames = device
            .queue
            .iter()
            .filter(|q| matches!(q, Queued::Frame { .. }))
            .count();
        if frames >= queue {
            device.dropped = device.dropped.saturating_add(1);
            return self.note(tag, TraceEvent::Lost(Reason::Overflow), Vec::new());
        }
        device.queue.push_back(Queued::Frame {
            bytes: frame.bytes.clone(),
            rssi: frame.rssi,
            fcs_ok: frame.fcs_ok,
        });
        self.note(tag, TraceEvent::Rx, frame.bytes)?;
        let mut freed = Vec::new();
        self.held.retain_mut(|held| {
            let same = (held.frame.sent.sender, held.frame.receiver) == link;
            if same && held.frame.sent.sequence < tag.0 {
                held.after -= 1;
            }
            let keep = held.after > 0;
            if !keep {
                let pending = core::mem::take(&mut held.pending);
                freed.push((held.frame.clone(), held.delay, held.copies, pending));
            }
            keep
        });
        // Frames held only for later ones count frames sent after them.
        for (frame, delay, copies, pending) in freed {
            self.fired(&pending);
            self.schedule(&frame, delay, copies)?;
        }
        Ok(())
    }

    fn perform(&mut self, entry: usize) -> Result<(), AirError> {
        self.actions[entry].1 = true;
        match self.actions[entry].0.clone() {
            Action::Partition(side) => {
                self.apart = side.iter().map(|d| d.0).collect();
                self.world(0, World::Partition)
            }
            Action::Heal => {
                self.apart = vec![];
                self.world(0, World::Heal)
            }
            Action::Clear(rule) => {
                self.clear(rule)?;
                self.world(0, World::Clear)
            }
            Action::SetLink(from, to, link) => {
                self.set_link(from, to, link)?;
                self.world(to.0, World::Link)
            }
            Action::Listen(d, channel) => {
                self.set_channel(d, channel)?;
                self.world(d.0, World::Listen)
            }
            Action::Jump(d, ns) => {
                let now = self.now;
                self.devices[usize::from(d.0)].clock.change(now, ns, None);
                self.replace_alarms(d.0)?;
                self.world(d.0, World::Jump)
            }
            Action::Drift(d, ppb) => {
                let now = self.now;
                let clock = &mut self.devices[usize::from(d.0)].clock;
                clock.change(now, 0, Some(ppb));
                self.replace_alarms(d.0)?;
                self.world(d.0, World::Drift)
            }
        }
    }

    /// Do the next event. `false` when there is none.
    pub fn step(&mut self) -> Result<bool, AirError> {
        self.healthy()?;
        let Some(((at, round, _, _), event)) = self.queue.pop_first() else {
            return Ok(false);
        };
        self.processed += 1;
        if self.processed > self.limits.budget {
            return Err(self.fail(AirError::BudgetExhausted));
        }
        self.now = at;
        self.round = round;
        match event {
            Event::Script(entry) => self.perform(entry)?,
            Event::End { sender, sequence } => {
                let device = &mut self.devices[usize::from(sender)];
                device.queue.push_back(Queued::TxDone(sequence));
            }
            Event::Arrive(arrival) => self.arrive(arrival)?,
            Event::Hand(frame) => self.hand(frame)?,
            Event::Release(id) => {
                if let Some(i) = self.held.iter().position(|h| h.id == id) {
                    let held = self.held.remove(i);
                    self.fired(&held.pending);
                    match held.delay == 0 && held.copies == 1 {
                        true => self.hand(held.frame)?,
                        false => self.schedule(&held.frame, held.delay, held.copies)?,
                    }
                }
            }
            Event::Alarm {
                device,
                deadline_us,
            } => {
                let device = &mut self.devices[usize::from(device)];
                device.queue.push_back(Queued::Alarm(deadline_us));
            }
        }
        Ok(true)
    }

    /// Do every event up to and including air time `t`, then stand at `t`.
    pub fn run_until(&mut self, t: u64) -> Result<(), AirError> {
        self.healthy()?;
        if t >= MAX_TIME || t < self.now {
            return Err(AirError::InvalidValue);
        }
        while self.queue.keys().next().is_some_and(|k| k.0 <= t) {
            self.step()?;
        }
        if t > self.now {
            self.now = t;
            self.round = 0;
        }
        Ok(())
    }

    /// Rules and actions, not optional, that never happened.
    pub fn unfired(&self) -> usize {
        if flawed!(forgets_unfired) {
            return 0;
        }
        let rules = self
            .rules
            .iter()
            .filter(|r| !r.fired && !r.rule.optional)
            .count();
        rules + self.actions.iter().filter(|a| !a.1).count()
    }

    /// The end of a run: an error if it failed, or if a fault never happened.
    /// A test must not pass because its fault never did.
    pub fn finish(&self) -> Result<(), AirError> {
        self.healthy()?;
        match self.unfired() {
            0 => Ok(()),
            count => Err(AirError::Unfired { count }),
        }
    }

    pub(crate) fn channel_clear(&mut self, d: DeviceId) -> Result<bool, AirError> {
        self.healthy()?;
        let at = self.radio(d)?;
        let device = &self.devices[at];
        let channel = device.channel.ok_or(AirError::Off)?;
        let profile = device.spec.profile;
        let now = self.now;
        let (others, _) = self.others(d.0, channel, now, now + 1, 0)?;
        let sum = Levels::new(&others, linear(profile.noise_cdbm)).at(now);
        Ok(sum < linear(profile.cca_cdbm))
    }

    pub(crate) fn next_event(
        &mut self,
        d: DeviceId,
        buf: &mut [u8],
    ) -> Result<Option<RadioEvent>, AirError> {
        self.healthy()?;
        let at = self.radio(d)?;
        let device = &mut self.devices[at];
        if device.dropped > 0 {
            let dropped = core::mem::take(&mut device.dropped);
            return Ok(Some(RadioEvent::Overflow { dropped }));
        }
        if let Some(Queued::Frame { bytes, .. }) = device.queue.front() {
            if bytes.len() > buf.len() {
                return Err(AirError::BufferTooSmall {
                    needed: bytes.len(),
                });
            }
        }
        Ok(device.queue.pop_front().map(|queued| match queued {
            Queued::Frame {
                bytes,
                rssi,
                fcs_ok,
            } => {
                buf[..bytes.len()].copy_from_slice(&bytes);
                RadioEvent::Received {
                    len: bytes.len(),
                    rssi,
                    fcs_ok,
                }
            }
            Queued::TxDone(id) => {
                device.outstanding = false;
                RadioEvent::TxDone { id }
            }
            Queued::Alarm(deadline_us) => {
                device.alarms -= 1;
                RadioEvent::Alarm { deadline_us }
            }
        }))
    }
}
