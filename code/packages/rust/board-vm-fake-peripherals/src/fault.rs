//! Deterministic fault injection.
//!
//! A [`FaultPlan`] is a short list of rules, "when a transaction *like this*
//! comes by for the *n*th time, do *that*", plus two things that happen at a
//! **time** rather than on a transaction: the part being unplugged (and
//! plugged back) and its power blinking.
//!
//! "Like this" is a [`Selector`]: by address (every plan belongs to one part
//! already) and optionally by register. With the any-register selector the
//! index is simply the part's transaction count.
//!
//! A plan is checked when it is handed to the bus: a fault the part or pin
//! cannot act out is refused. [`crate::FakeBus::took_effect`] then says how
//! often each rule really changed something, so a test can assert that the
//! fault it meant to inject happened. A rule that was overtaken by another (a
//! NACK behind a stuck bus) or that no transaction reached counts zero.
//!
//! | Kind | What the controller sees | What the part sees |
//! | --- | --- | --- |
//! | `AddressNack` | nobody answers | nothing |
//! | `DataNack { after }` | byte `after` of the write is refused | the first `after` bytes |
//! | `ArbitrationLost` | another controller won | nothing |
//! | `StuckBus` | **no response at all**, until recovery | nothing |
//! | `ClockStretch` | every byte takes longer | the same bytes |
//! | `WrongChipId` / `OutOfRange` / `BlankCalibration` / `NeverReady` | wrong data | the same bytes |
//! | `PowerCycle` | success, but configuration is gone | reset, then the transaction |
//! | `BoardReset` | the board restarts mid-transaction | nothing |
//!
//! The two timed events (unplug and power blink) can fall in the middle of a
//! transaction; [`crate::FakeBus`] describes what the controller sees then,
//! which during a read is nothing at all.

/// Which transactions a rule counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selector {
    /// Every transaction of the part.
    Any,
    /// Transactions whose first register is this one.
    Register(u8),
}

/// How many matching transactions a rule affects once it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Count {
    Times(u32),
    Forever,
}

/// A raw-value extreme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extreme {
    Low,
    High,
    /// The part's "no measurement" code, where it has one.
    NoMeasurement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultKind {
    AddressNack,
    /// Counts only transactions that write more than `after` bytes: there is
    /// no byte to refuse in any other.
    DataNack {
        after: u8,
    },
    ArbitrationLost,
    /// SDA held low. `release_after_pulses` is how many SCL clock pulses of
    /// bus recovery free it; `None` means never (only
    /// [`crate::FakeBus::clear_stuck`]).
    StuckBus {
        release_after_pulses: Option<u8>,
    },
    ClockStretch {
        us_per_byte: u32,
    },
    WrongChipId(u8),
    OutOfRange(Extreme),
    BlankCalibration(u8),
    /// The part produces no new result: a BME280 does not finish its
    /// conversion, an LSM6DSOX keeps its old sample and reports nothing new.
    ///
    /// It lasts only for the transactions the rule covers. **A permanently
    /// stuck part needs [`Selector::Any`] with [`Count::Forever`]**; any other
    /// selector or count is a transient fault, over at the first uncovered
    /// transaction. So on an LSM6DSOX a rule on a data register, with status
    /// polls in between, gives mostly live data; and on a BME280 a rule on the
    /// status register lets a driver that ignores the busy bit read a fresh
    /// conversion.
    NeverReady,
    PowerCycle,
    BoardReset,
}

/// The faults that happen at a time, not on a transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimedFault {
    /// [`FaultPlan::unplugged`].
    Unplug,
    /// [`FaultPlan::power_cycle_at`].
    PowerCycle,
}

/// One rule. `from` is the zero-based index, among matching transactions, of
/// the first one affected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaultRule {
    pub select: Selector,
    pub from: u32,
    pub count: Count,
    pub kind: FaultKind,
}

impl FaultRule {
    /// Affect one transaction: the `from`th matching one.
    pub const fn once(select: Selector, from: u32, kind: FaultKind) -> Self {
        Self {
            select,
            from,
            count: Count::Times(1),
            kind,
        }
    }

    /// Affect every matching transaction from the `from`th on.
    pub const fn forever(select: Selector, from: u32, kind: FaultKind) -> Self {
        Self {
            select,
            from,
            count: Count::Forever,
            kind,
        }
    }

    fn matches(&self, register: Option<u8>) -> bool {
        match self.select {
            Selector::Any => true,
            Selector::Register(want) => register == Some(want),
        }
    }

    fn active_at(&self, index: u32) -> bool {
        index >= self.from
            && match self.count {
                Count::Forever => true,
                Count::Times(n) => index - self.from < n,
            }
    }
}

/// The most rules one plan holds.
pub const MAX_RULES: usize = 8;

/// The faults of one part or pin.
#[derive(Debug, Clone, Default)]
pub struct FaultPlan {
    rules: [Option<FaultRule>; MAX_RULES],
    seen: [u32; MAX_RULES],
    took_effect: [u32; MAX_RULES],
    unplug: Option<(u64, Option<u64>)>,
    replugged: bool,
    power_cycle_at: Option<u64>,
    /// Indexed by [`TimedFault`].
    timed_took_effect: [u32; 2],
}

/// The rules that fired for one transaction.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fired {
    kinds: [Option<FaultKind>; MAX_RULES],
}

impl Fired {
    /// `(rule number, kind)` of each rule that fired.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (usize, FaultKind)> + '_ {
        self.kinds
            .iter()
            .enumerate()
            .filter_map(|(rule, kind)| kind.map(|kind| (rule, kind)))
    }
}

impl FaultPlan {
    /// A plan with no faults.
    pub const fn new() -> Self {
        Self {
            rules: [None; MAX_RULES],
            seen: [0; MAX_RULES],
            took_effect: [0; MAX_RULES],
            unplug: None,
            replugged: false,
            power_cycle_at: None,
            timed_took_effect: [0; 2],
        }
    }

    /// Add a rule.
    ///
    /// # Panics
    ///
    /// With more than [`MAX_RULES`] rules. A silently dropped fault would make
    /// a test pass without testing anything.
    pub fn with(mut self, rule: FaultRule) -> Self {
        let slot = self.rules.iter_mut().find(|slot| slot.is_none());
        *slot.expect("FaultPlan is full") = Some(rule);
        self
    }

    /// Unplug at `from_us`; plug back (freshly powered) at `until_us`, or
    /// never with `None`.
    ///
    /// # Panics
    ///
    /// If `until_us` is not after `from_us`: the part would never be gone,
    /// and a test would pass without testing anything.
    pub fn unplugged(mut self, from_us: u64, until_us: Option<u64>) -> Self {
        assert!(
            until_us.is_none_or(|until| until > from_us),
            "empty unplug window"
        );
        self.unplug = Some((from_us, until_us));
        self.replugged = false;
        self
    }

    /// Blink the power at `at_us`.
    pub fn power_cycle_at(mut self, at_us: u64) -> Self {
        self.power_cycle_at = Some(at_us);
        self
    }

    /// Is the part connected at `now_us`?
    pub(crate) fn present(&self, now_us: u64) -> bool {
        match self.unplug {
            Some((from, until)) => now_us < from || until.is_some_and(|end| now_us >= end),
            None => true,
        }
    }

    /// Did the part lose its wires or power after `start_us`, up to and
    /// including `now_us`? (At `start_us` itself the transaction never began.)
    pub(crate) fn interrupted(&self, start_us: u64, now_us: u64) -> Option<TimedFault> {
        let during = |at: u64| at > start_us && at <= now_us;
        if self.unplug.is_some_and(|(from, _)| during(from)) {
            Some(TimedFault::Unplug)
        } else {
            self.power_cycle_at
                .is_some_and(during)
                .then_some(TimedFault::PowerCycle)
        }
    }

    /// A timed power-on that has come due (reported once), with its time. One
    /// that no transaction has seen yet is counted as taking effect now: the
    /// part has lost its configuration.
    pub(crate) fn due_power_on(&mut self, now_us: u64) -> Option<u64> {
        let mut due = None;
        if let Some(at) = self.power_cycle_at.filter(|&at| now_us >= at) {
            self.power_cycle_at = None;
            due = Some(at);
            self.count_if_unseen(TimedFault::PowerCycle);
        }
        if let Some((_, Some(end))) = self.unplug {
            if !self.replugged && now_us >= end {
                self.replugged = true;
                due = Some(due.map_or(end, |at: u64| at.max(end)));
                self.count_if_unseen(TimedFault::Unplug);
            }
        }
        due
    }

    fn count_if_unseen(&mut self, cause: TimedFault) {
        if self.timed_effects_of(cause) == 0 {
            self.record_timed(cause);
        }
    }

    pub(crate) fn record_timed(&mut self, cause: TimedFault) {
        let count = &mut self.timed_took_effect[cause as usize];
        *count = count.saturating_add(1);
    }

    pub(crate) fn timed_effects_of(&self, cause: TimedFault) -> u32 {
        self.timed_took_effect[cause as usize]
    }

    pub(crate) fn rules(&self) -> impl Iterator<Item = FaultRule> + '_ {
        self.rules.iter().flatten().copied()
    }

    /// No rules and no timed events.
    pub(crate) fn is_empty(&self) -> bool {
        self.rules().next().is_none() && self.unplug.is_none() && self.power_cycle_at.is_none()
    }

    pub(crate) fn has_unplug(&self) -> bool {
        self.unplug.is_some()
    }

    pub(crate) fn has_timed_power_cycle(&self) -> bool {
        self.power_cycle_at.is_some()
    }

    /// Note that rule number `rule` changed something.
    pub(crate) fn record(&mut self, rule: usize) {
        self.took_effect[rule] = self.took_effect[rule].saturating_add(1);
    }

    pub(crate) fn effects_of(&self, rule: usize) -> u32 {
        self.took_effect.get(rule).copied().unwrap_or(0)
    }

    /// Count one transaction and report which rules apply to it. Rules whose
    /// kind cannot happen in this kind of transaction (`applies` is false) do
    /// not count it.
    pub(crate) fn fire(
        &mut self,
        register: Option<u8>,
        applies: impl Fn(FaultKind) -> bool,
    ) -> Fired {
        let mut fired = Fired::default();
        for (slot, rule) in self.rules.iter().enumerate() {
            let Some(rule) = rule.filter(|rule| rule.matches(register) && applies(rule.kind))
            else {
                continue;
            };
            if rule.active_at(self.seen[slot]) {
                fired.kinds[slot] = Some(rule.kind);
            }
            self.seen[slot] = self.seen[slot].saturating_add(1);
        }
        fired
    }
}
