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
    NeverReady,
    PowerCycle,
    BoardReset,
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
    unplug: Option<(u64, Option<u64>)>,
    replugged: bool,
    power_cycle_at: Option<u64>,
}

/// The rules that fired for one transaction.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fired {
    kinds: [Option<FaultKind>; MAX_RULES],
}

impl Fired {
    pub(crate) fn iter(&self) -> impl Iterator<Item = FaultKind> + '_ {
        self.kinds.iter().flatten().copied()
    }
}

impl FaultPlan {
    /// A plan with no faults.
    pub const fn new() -> Self {
        Self {
            rules: [None; MAX_RULES],
            seen: [0; MAX_RULES],
            unplug: None,
            replugged: false,
            power_cycle_at: None,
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
    pub fn unplugged(mut self, from_us: u64, until_us: Option<u64>) -> Self {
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

    /// Did the part lose power or its wires after `start_us`, up to and
    /// including `now_us`? (At `start_us` itself the transaction never began.)
    pub(crate) fn interrupted(&self, start_us: u64, now_us: u64) -> bool {
        let during = |at: u64| at > start_us && at <= now_us;
        self.unplug.is_some_and(|(from, _)| during(from)) || self.power_cycle_at.is_some_and(during)
    }

    /// A timed power-on that has come due (reported once), with its time.
    pub(crate) fn due_power_on(&mut self, now_us: u64) -> Option<u64> {
        let mut due = None;
        if let Some(at) = self.power_cycle_at.filter(|&at| now_us >= at) {
            self.power_cycle_at = None;
            due = Some(at);
        }
        if let Some((_, Some(end))) = self.unplug {
            if !self.replugged && now_us >= end {
                self.replugged = true;
                due = Some(due.map_or(end, |at: u64| at.max(end)));
            }
        }
        due
    }

    /// Count one transaction and report which rules apply to it.
    pub(crate) fn fire(&mut self, register: Option<u8>) -> Fired {
        let mut fired = Fired::default();
        for (slot, rule) in self.rules.iter().enumerate() {
            let Some(rule) = rule.filter(|rule| rule.matches(register)) else {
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
