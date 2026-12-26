//! The rotating store (RAD02 6.4): one record, rewritten across `N` slots so
//! that a power cut at any step leaves the old record or the new one.
//!
//! The idea in one paragraph. Never write over the only good copy. Write the
//! new record into a different slot, check it, and only then programme a
//! small **COMMIT** mark; after that, erase the others and programme **SEAL**.
//! Before touching any other slot, mark the current record **BUSY**, so that a
//! later run knows the other slots may be half erased. The generation number
//! of a record also fixes which slot it lives in (`g mod N`), so two valid
//! records can never claim the same generation.

use coding_adventures_zeroize::zeroize_bytes;
use mono_clock::Wait;

use crate::flash::{FlashError, FlashRegion};
use crate::layout::{crc32, Config, ConfigError, Layout, CHUNK, CRC_LEN, FORMAT, HEADER, MAGIC};
use crate::layout::{PAIRS_MIN, SLOTS_MAX};
use crate::mutant::mutant;

/// What an open that returned a record says about it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Report {
    /// This open rewrote the record, or the record carries the doubt flag:
    /// it came out of a recovery that no caller has written over since.
    pub recovered: bool,
    /// Every other slot (bar a fallback) was erased and verified blank.
    pub sealed: bool,
}

/// The answer of [`RotatingStore::open`].
#[derive(PartialEq, Eq)]
pub enum Opened<'a> {
    /// The current record, possibly empty.
    Current {
        /// The payload.
        record: &'a [u8],
        /// How it was obtained.
        report: Report,
    },
    /// Every slot is blank. Never the same as an empty record.
    Unformatted,
    /// Every slot was read, none is valid and not all are blank.
    Corrupt,
    /// The store will not say which record is current.
    Unknown,
}

/// Never prints the record.
impl core::fmt::Debug for Opened<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Opened::Current { record, report } => f
                .debug_struct("Current")
                .field("len", &record.len())
                .field("report", report)
                .finish(),
            Opened::Unformatted => f.write_str("Unformatted"),
            Opened::Corrupt => f.write_str("Corrupt"),
            Opened::Unknown => f.write_str("Unknown"),
        }
    }
}

/// A write, reset, format or forced reset that took effect.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Written {
    /// The new record is current. With `sealed: false` an older record may
    /// still be at rest and the handle is closed.
    Committed {
        /// Whether the other slots were erased and verified blank.
        sealed: bool,
    },
}

/// Why a write or reset did not commit (RAD02 6.4.8).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WriteError {
    /// Payload too long or generation exhausted. No flash operation.
    Full,
    /// The previous record stays current.
    Failed(FlashError),
    /// Either record may be current at the next open.
    Unknown,
    /// Not open, or closed after `Unknown` or `sealed: false`. No flash
    /// operation.
    Closed,
}

/// Why a format did not happen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FormatError {
    /// A slot reads valid: reset the store instead.
    HasRecord,
    /// A slot cannot be read, or the device went away.
    Unknown,
    /// An erase or program failed.
    Failed(FlashError),
}

/// A valid record as one scan read it.
#[derive(Clone, Copy)]
struct Rec {
    generation: u64,
    len: u16,
    crc: u32,
    doubt: bool,
    sealed: bool,
    busy: bool,
    proven: bool,
}

/// What a slot read as.
#[derive(Clone, Copy)]
enum Slot {
    Blank,
    Invalid,
    Unreadable,
    Valid(Rec),
}

/// One mark, judged from two reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Set,
    Clear,
    Torn,
}

/// How an attempt (RAD02 6.4.4) ended.
enum Attempt {
    Committed { sealed: bool },
    Failed(FlashError),
    Blocked,
    Full,
    Unknown,
}

/// Where an attempt takes its payload from.
enum Payload<'p> {
    Current(usize),
    Given(&'p [u8]),
}

/// The inputs of one attempt.
struct Plan {
    source: u8,
    doubt: bool,
    keep: bool,
    forced: bool,
}

/// The device went away: the caller gets `Unknown`.
pub(crate) struct Gone;

/// A stack buffer that holds record bytes, wiped when the guard goes, so that
/// an early return wipes it like any other.
struct Wiped<'a> {
    buf: &'a mut [u8; CHUNK],
    /// Only a test's defect sets this.
    skip: bool,
}

impl Drop for Wiped<'_> {
    fn drop(&mut self) {
        if !self.skip {
            zeroize_bytes(self.buf);
        }
    }
}

/// The rotating store over one flash region.
pub struct RotatingStore<'a, F: FlashRegion> {
    flash: F,
    layout: Layout,
    config: Config,
    /// The current record's body.
    top: &'a mut [u8],
    /// Where records are encoded and scanned.
    scratch: &'a mut [u8],
    scan: [Slot; SLOTS_MAX as usize],
    /// Slots erased and verified blank by this handle and not programmed
    /// since. Reading as erased is never enough.
    known_blank: u32,
    current: Option<u8>,
    /// Set after `Unknown` or `sealed: false`: no further writes until an open.
    closed: bool,
    #[cfg(test)]
    pub(crate) mutants: u64,
}

impl<F: FlashRegion> Drop for RotatingStore<'_, F> {
    /// Records may hold secrets: clear the buffers when the handle goes.
    fn drop(&mut self) {
        zeroize_bytes(self.top);
        zeroize_bytes(self.scratch);
    }
}

fn bit(slot: u8) -> u32 {
    1u32 << slot
}

impl<'a, F: FlashRegion> RotatingStore<'a, F> {
    /// A handle on `flash`, using `workspace` (at least
    /// [`Config::workspace_len`] bytes) for record buffers. Nothing is read.
    pub fn new(flash: F, config: Config, workspace: &'a mut [u8]) -> Result<Self, ConfigError> {
        Self::with_pairs(flash, config, workspace, PAIRS_MIN)
    }

    /// `new` with the BUSY pair minimum chosen by the caller, so that the
    /// crate's explorer can use very small slots.
    pub(crate) fn with_pairs(
        flash: F,
        config: Config,
        workspace: &'a mut [u8],
        pairs_min: u32,
    ) -> Result<Self, ConfigError> {
        let geometry = flash.geometry();
        let layout = Layout::new(&config, &geometry, pairs_min)?;
        if workspace.len() < config.workspace_len(&geometry) {
            return Err(ConfigError::Buffer);
        }
        let (top, rest) = workspace.split_at_mut(layout.body_cap as usize);
        let scratch = &mut rest[..layout.body_cap as usize];
        Ok(RotatingStore {
            flash,
            layout,
            config,
            top,
            scratch,
            scan: [Slot::Invalid; SLOTS_MAX as usize],
            known_blank: 0,
            current: None,
            closed: false,
            #[cfg(test)]
            mutants: 0,
        })
    }

    #[cfg(test)]
    pub(crate) fn flash_mut(&mut self) -> &mut F {
        &mut self.flash
    }

    /// The store's parameters.
    pub fn config(&self) -> Config {
        self.config
    }

    /// The current payload, if this handle knows one.
    pub fn current(&self) -> Option<&[u8]> {
        let Some(Slot::Valid(rec)) = self.current.map(|i| self.scan[usize::from(i)]) else {
            return None;
        };
        Some(&self.top[HEADER..HEADER + usize::from(rec.len)])
    }

    // ----- reading ---------------------------------------------------------

    /// Turns a flash result into "value", "unreadable" or "gone".
    fn read_at(&mut self, offset: u32, buf: &mut [u8], wait: Wait) -> Result<bool, Gone> {
        match self.flash.read(offset, buf, wait) {
            Ok(()) => Ok(true),
            Err(FlashError::Disconnected) => Err(Gone),
            Err(_) => Ok(false),
        }
    }

    /// Reads `units` mark units twice and hands each one's judgement to `see`.
    /// `Ok(false)` means a read failed.
    fn read_marks(
        &mut self,
        offset: u32,
        units: u32,
        wait: Wait,
        see: &mut dyn FnMut(u32, Mark),
    ) -> Result<bool, Gone> {
        let unit = self.layout.unit as usize;
        let per_chunk = (CHUNK / unit) as u32;
        let (mut first, mut second) = ([0u8; CHUNK], [0u8; CHUNK]);
        let mut done = 0;
        while done < units {
            let n = per_chunk.min(units - done);
            let len = n as usize * unit;
            let at = offset + done * self.layout.unit;
            if !self.read_at(at, &mut first[..len], wait)?
                || !self.read_at(at, &mut second[..len], wait)?
            {
                return Ok(false);
            }
            for k in 0..n as usize {
                let a = &first[k * unit..(k + 1) * unit];
                let b = &second[k * unit..(k + 1) * unit];
                let set = |m: &[u8]| {
                    m.iter()
                        .enumerate()
                        .all(|(i, &x)| x == self.layout.mark_byte(i))
                };
                let clear = |m: &[u8]| m.iter().all(|&x| x == self.layout.erased);
                let mut mark = if set(a) && set(b) {
                    Mark::Set
                } else if clear(a) && clear(b) {
                    Mark::Clear
                } else {
                    Mark::Torn
                };
                if mutant!(self.mutants, TornMarkIsSet) && mark == Mark::Torn {
                    mark = Mark::Set;
                }
                if mutant!(self.mutants, WholeSlot) && a != b {
                    return Ok(false);
                }
                see(done + k as u32, mark);
            }
            done += n;
        }
        Ok(true)
    }

    /// Reads `len` bytes at `done` into `scratch` and once more to compare.
    /// `Ok(None)` is unreadable, `Ok(Some(false))` two different answers.
    /// `again` is left cleared, on every path.
    pub(crate) fn read_twice(
        &mut self,
        base: u32,
        done: usize,
        len: usize,
        again: &mut [u8; CHUNK],
        wait: Wait,
    ) -> Result<Option<bool>, Gone> {
        let at = base + done as u32;
        let again = Wiped {
            buf: again,
            skip: mutant!(self.mutants, SkipWipeOnError),
        };
        // Taken out so that `self` can be borrowed for the read.
        let scratch = core::mem::take(&mut self.scratch);
        let first = self.read_at(at, &mut scratch[done..done + len], wait);
        self.scratch = scratch;
        let both = first? && self.read_at(at, &mut again.buf[..len], wait)?;
        let same = self.scratch[done..done + len] == again.buf[..len];
        Ok(both.then_some(same))
    }

    /// Reads the body and COMMIT of slot `i` twice each into `scratch`.
    /// `Ok(Ok(None))` is invalid, `Ok(Err(()))` unreadable.
    #[allow(clippy::type_complexity)]
    fn read_record(&mut self, i: u8, wait: Wait) -> Result<Result<Option<Rec>, ()>, Gone> {
        let base = self.layout.base(i);
        let cap = self.layout.body_cap as usize;
        let mut again = [0u8; CHUNK];
        // The first chunk holds the header, which says how much more to read.
        let step = CHUNK / self.layout.unit as usize * self.layout.unit as usize;
        match self.read_twice(base, 0, step.min(cap), &mut again, wait)? {
            None => return Ok(Err(())),
            Some(false) => return Ok(Ok(None)),
            Some(true) => {}
        }
        let (generation, len, doubt) = match self.parse_header(i) {
            Some(found) => found,
            None => return Ok(Ok(None)),
        };
        let end = self.layout.body_len(usize::from(len)) as usize;
        let mut done = step.min(cap).min(end);
        while done < end {
            let n = (end - done).min(step);
            match self.read_twice(base, done, n, &mut again, wait)? {
                None => return Ok(Err(())),
                Some(false) => return Ok(Ok(None)),
                Some(true) => done += n,
            }
        }
        let crc_at = HEADER + usize::from(len);
        let mut stored = [0u8; CRC_LEN];
        stored.copy_from_slice(&self.scratch[crc_at..crc_at + CRC_LEN]);
        let crc = u32::from_le_bytes(stored);
        if crc != crc32(&self.scratch[..crc_at]) && !mutant!(self.mutants, NoCrc) {
            return Ok(Ok(None));
        }
        let mut commit = Mark::Clear;
        if !self.read_marks(base + self.layout.commit(), 1, wait, &mut |_, m| commit = m)? {
            return Ok(Err(()));
        }
        if commit != Mark::Set {
            return Ok(Ok(None));
        }
        Ok(Ok(Some(Rec {
            generation,
            len,
            crc,
            doubt,
            sealed: false,
            busy: false,
            proven: false,
        })))
    }

    /// Checks the header now in `scratch`: `(generation, length, doubt)`.
    fn parse_header(&self, i: u8) -> Option<(u64, u16, bool)> {
        let head = &self.scratch[..HEADER];
        let flags = head[6];
        if head[..4] != MAGIC || head[4] != FORMAT || head[5] != self.config.kind || flags > 1 {
            return None;
        }
        let mut generation = [0u8; 8];
        generation.copy_from_slice(&head[7..15]);
        let generation = u64::from_le_bytes(generation);
        let len = u16::from_le_bytes([head[15], head[16]]);
        let placed = generation % u64::from(self.layout.slots) == u64::from(i);
        if len > self.config.payload_max || !(placed || mutant!(self.mutants, NoPositionCheck)) {
            return None;
        }
        Some((generation, len, flags == 1))
    }

    /// Whether the whole slot reads erased, both times. `None` is unreadable.
    fn slot_blank(&mut self, i: u8, wait: Wait) -> Result<Option<bool>, Gone> {
        let (base, len) = (self.layout.base(i), self.layout.slot_len);
        let mut both = true;
        for _ in 0..2 {
            match self.flash.blank_check(base, len, wait) {
                Ok(blank) => both &= blank,
                Err(FlashError::Disconnected) => return Err(Gone),
                Err(_) => return Ok(None),
            }
        }
        Ok(Some(both))
    }

    /// Reads one slot (RAD02 6.4.2).
    fn scan_slot(&mut self, i: u8, wait: Wait) -> Result<Slot, Gone> {
        let unreadable =
            if mutant!(self.mutants, ReadFailAsInvalid) || mutant!(self.mutants, WholeSlot) {
                Slot::Invalid
            } else {
                Slot::Unreadable
            };
        match self.slot_blank(i, wait)? {
            None => return Ok(unreadable),
            Some(true) => return Ok(Slot::Blank),
            Some(false) => {}
        }
        let mut rec = match self.read_record(i, wait)? {
            Err(()) => return Ok(unreadable),
            Ok(None) => return Ok(Slot::Invalid),
            Ok(Some(rec)) => rec,
        };
        let base = self.layout.base(i);
        let mut sealed = false;
        if !self.read_marks(base + self.layout.seal(), 1, wait, &mut |_, m| {
            sealed = m == Mark::Set;
        })? {
            return Ok(unreadable);
        }
        let (mut busy, mut proven, mut struck) = (false, false, false);
        let pairs = self.layout.pairs;
        if !self.read_marks(
            base + self.layout.strike(0),
            2 * pairs,
            wait,
            &mut |k, m| {
                busy |= m != Mark::Clear;
                if k % 2 == 0 {
                    struck = m == Mark::Set;
                } else {
                    proven |= struck && m != Mark::Clear;
                }
            },
        )? {
            return Ok(unreadable);
        }
        (rec.sealed, rec.busy, rec.proven) = (sealed, busy, proven);
        Ok(Slot::Valid(rec))
    }

    /// Scans every slot, keeping the body of the highest generation in `top`.
    fn scan_all(&mut self, wait: Wait) -> Result<(), Gone> {
        self.current = None;
        self.closed = false;
        self.known_blank = 0;
        let mut best: Option<(u64, u8)> = None;
        for i in 0..self.layout.slots {
            let slot = self.scan_slot(i, wait)?;
            self.scan[usize::from(i)] = slot;
            if mutant!(self.mutants, TrustBlank) && matches!(slot, Slot::Blank) {
                self.known_blank |= bit(i);
            }
            if let Slot::Valid(rec) = slot {
                if best.is_none_or(|(g, _)| rec.generation > g) {
                    best = Some((rec.generation, i));
                    self.top.copy_from_slice(self.scratch);
                }
            }
        }
        self.current = best.map(|(_, i)| i);
        Ok(())
    }

    fn rec(&self, i: u8) -> Option<Rec> {
        match self.scan[usize::from(i)] {
            Slot::Valid(rec) => Some(rec),
            _ => None,
        }
    }

    // ----- open ------------------------------------------------------------

    /// Scans, and if the store is not clean, recovers it (RAD02 6.4.5). A
    /// clean open programs and erases nothing.
    pub fn open(&mut self, wait: Wait) -> Opened<'_> {
        if self.scan_all(wait).is_err() {
            self.current = None;
            return Opened::Unknown;
        }
        let newest = self.current.and_then(|i| self.rec(i).map(|rec| (i, rec)));
        let Some((top, rec)) = newest else {
            let all = &self.scan[..usize::from(self.layout.slots)];
            let blank = all.iter().all(|s| matches!(s, Slot::Blank));
            if blank && mutant!(self.mutants, BlankAsEmpty) {
                return Opened::Current {
                    record: &[],
                    report: Report {
                        recovered: false,
                        sealed: true,
                    },
                };
            }
            return if blank {
                Opened::Unformatted
            } else if all.iter().any(|s| matches!(s, Slot::Unreadable)) {
                Opened::Unknown
            } else {
                Opened::Corrupt
            };
        };
        if self.is_clean(top, rec) && !mutant!(self.mutants, ScrubAlways) {
            return self.answer(false, true);
        }
        if mutant!(self.mutants, ReturnEarly) {
            return self.answer(true, false);
        }
        self.recover(top, rec, wait)
    }

    /// Step 4 of 6.4.5: sealed, not busy, and nothing else at rest.
    fn is_clean(&self, top: u8, rec: Rec) -> bool {
        let sealed = rec.sealed || mutant!(self.mutants, NoSeal);
        let busy = rec.busy && !mutant!(self.mutants, NoBusy);
        let mut fallbacks = 0;
        for i in 0..self.layout.slots {
            match self.scan[usize::from(i)] {
                _ if i == top => {}
                Slot::Blank => {}
                // Older by construction: `top` is the highest generation, and
                // a record's position fixes its generation's remainder.
                Slot::Valid(_) if self.config.keep_fallback => {
                    fallbacks += 1;
                }
                _ => return false,
            }
        }
        sealed && !busy && fallbacks <= 1
    }

    /// The `Current` answer for the handle's record.
    fn answer(&mut self, scrubbed: bool, sealed: bool) -> Opened<'_> {
        match self.current.and_then(|i| self.rec(i)) {
            None => Opened::Unknown,
            Some(rec) => {
                let recovered = (scrubbed || rec.doubt) && !mutant!(self.mutants, NoRecovered);
                Opened::Current {
                    record: &self.top[HEADER..HEADER + usize::from(rec.len)],
                    report: Report { recovered, sealed },
                }
            }
        }
    }

    /// Step 5 of 6.4.5: scrub the top record into another slot.
    fn recover(&mut self, top: u8, rec: Rec, wait: Wait) -> Opened<'_> {
        // Which slots read valid and older before anything was touched.
        let mut older = 0u32;
        for i in 0..self.layout.slots {
            if self
                .rec(i)
                .is_some_and(|other| other.generation <= rec.generation)
            {
                older |= bit(i);
            }
        }
        let mut tried = 0u32;
        loop {
            let plan = Plan {
                source: top,
                doubt: !(mutant!(self.mutants, NoDoubt)
                    || (mutant!(self.mutants, ScrubCopiesDoubt) && !rec.doubt)),
                keep: self.config.keep_fallback,
                forced: false,
            };
            let len = usize::from(rec.len);
            let outcome = self.attempt(plan, Payload::Current(len), &mut tried, wait);
            match outcome {
                Attempt::Committed { sealed: true } => return self.answer(true, true),
                Attempt::Committed { sealed: false } => {
                    // Every slot not erased must be known to be older, or one
                    // of them could outrank the new record later.
                    let target = self.current.unwrap_or(top);
                    let left = (0..self.layout.slots)
                        .filter(|&i| i != target && self.known_blank & bit(i) == 0)
                        .fold(0u32, |set, i| set | bit(i));
                    if left & !older == 0 {
                        self.closed = !mutant!(self.mutants, NoClose);
                        let sealed = mutant!(self.mutants, UnsealedOpenIsSealed);
                        return self.answer(true, sealed);
                    }
                    self.current = None;
                    return Opened::Unknown;
                }
                // Rolled back: try the next target, each once.
                Attempt::Failed(_) if tried != 0 => {}
                Attempt::Blocked if mutant!(self.mutants, BlockedErases) => {
                    let lowest = (0..self.layout.slots)
                        .filter(|&i| i != top)
                        .filter_map(|i| self.rec(i).map(|r| (r.generation, i)))
                        .min();
                    let _ = lowest.map(|(_, i)| self.erase_slot(i, wait).is_ok());
                    self.current = None;
                    return Opened::Unknown;
                }
                _ => {
                    self.current = None;
                    return Opened::Unknown;
                }
            }
        }
    }

    // ----- the attempt ------------------------------------------------------

    /// A0: a slot E1 allows, preferring invalid then blank, in order after the
    /// source.
    fn choose_target(&self, plan: &Plan, tried: u32) -> Option<u8> {
        let n = self.layout.slots;
        let order = || (1..n).map(move |k| (plan.source + k) % n);
        // `order` never yields the source.
        let free = |i: &u8| tried & bit(*i) == 0;
        let invalid = order()
            .filter(free)
            .find(|&i| matches!(self.scan[usize::from(i)], Slot::Invalid));
        let blank = || {
            order().filter(free).find(|&i| {
                matches!(self.scan[usize::from(i)], Slot::Blank) || self.known_blank & bit(i) != 0
            })
        };
        let found = invalid.or_else(blank);
        // The forced reset, and only it, may take the oldest valid slot.
        let force = (plan.forced && tried == 0) || mutant!(self.mutants, EraseValid);
        found.or_else(|| {
            if !force {
                return None;
            }
            order()
                .filter(free)
                .filter_map(|i| self.rec(i).map(|r| (r.generation, i)))
                .min()
                .map(|(_, i)| i)
        })
    }

    /// The smallest generation above every valid one that belongs in `target`.
    fn next_generation(&self, target: u8) -> Option<u64> {
        let highest = (0..self.layout.slots)
            .filter_map(|i| self.rec(i).map(|r| r.generation))
            .max()
            .unwrap_or(0);
        let n = u64::from(self.layout.slots);
        let next = if mutant!(self.mutants, WrapGen) {
            highest.wrapping_add(1)
        } else {
            highest.checked_add(1)?
        };
        let want = u64::from(target);
        let step = (want + n - next % n) % n;
        if mutant!(self.mutants, WrapGen) {
            return Some(next.wrapping_add(step));
        }
        next.checked_add(step)
    }

    /// Writes the record image into `scratch`; returns the CRC.
    fn encode(&mut self, generation: u64, doubt: bool, payload: &Payload<'_>) -> (u16, u32) {
        self.scratch.fill(self.layout.erased);
        let len = match payload {
            Payload::Current(len) => {
                self.scratch[HEADER..HEADER + len].copy_from_slice(&self.top[HEADER..HEADER + len]);
                *len
            }
            Payload::Given(bytes) => {
                self.scratch[HEADER..HEADER + bytes.len()].copy_from_slice(bytes);
                bytes.len()
            }
        };
        self.scratch[..4].copy_from_slice(&MAGIC);
        self.scratch[4] = FORMAT;
        self.scratch[5] = self.config.kind;
        self.scratch[6] = u8::from(doubt);
        self.scratch[7..15].copy_from_slice(&generation.to_le_bytes());
        // `len` is at most `payload_max`, which is a `u16`.
        self.scratch[15..17].copy_from_slice(&(len as u16).to_le_bytes());
        let crc = crc32(&self.scratch[..HEADER + len]);
        self.scratch[HEADER + len..HEADER + len + CRC_LEN].copy_from_slice(&crc.to_le_bytes());
        (len as u16, crc)
    }

    /// Erase, sync, blank check, up to three times (RAD02 6.4.3).
    fn erase_slot(&mut self, i: u8, wait: Wait) -> Result<(), FlashError> {
        self.known_blank &= !bit(i);
        let base = self.layout.base(i);
        let first_block = u16::from(i) * self.layout.blocks_per_slot;
        let mut cause = FlashError::VerifyFailed;
        for _ in 0..3 {
            let mut result = Ok(());
            for block in first_block..first_block + self.layout.blocks_per_slot {
                result = result.and_then(|()| self.flash.erase(block, wait));
            }
            result = result.and_then(|()| self.flash.sync(wait));
            let blank =
                result.and_then(|()| self.flash.blank_check(base, self.layout.slot_len, wait));
            match blank {
                Ok(true) => {
                    self.known_blank |= bit(i);
                    self.scan[usize::from(i)] = Slot::Blank;
                    return Ok(());
                }
                Ok(false) => cause = FlashError::VerifyFailed,
                Err(e) => cause = e,
            }
            if cause == FlashError::Disconnected {
                break;
            }
        }
        self.scan[usize::from(i)] = Slot::Invalid;
        Err(cause)
    }

    /// Whether the medium holds `data` at `offset`, read twice. `back` is
    /// left cleared, on every path.
    pub(crate) fn verify(
        &mut self,
        offset: u32,
        len: usize,
        back: &mut [u8; CHUNK],
        wait: Wait,
    ) -> Result<(), FlashError> {
        let back = Wiped {
            buf: back,
            skip: mutant!(self.mutants, SkipWipeOnError),
        };
        let step = CHUNK / self.layout.unit as usize * self.layout.unit as usize;
        for _ in 0..2 {
            let mut done = 0;
            while done < len {
                let n = (len - done).min(step);
                self.flash
                    .read(offset + done as u32, &mut back.buf[..n], wait)?;
                if back.buf[..n] != self.scratch[done..done + n] {
                    return Err(FlashError::VerifyFailed);
                }
                done += n;
            }
        }
        Ok(())
    }

    /// Programs the first `len` bytes of `scratch`, syncs and reads back.
    fn program_body(&mut self, offset: u32, len: usize, wait: Wait) -> Result<(), FlashError> {
        let result = self.flash.program(offset, &self.scratch[..len], wait);
        let result = result.and_then(|()| self.flash.sync(wait));
        if mutant!(self.mutants, IgnoreErrors) {
            return Ok(());
        }
        result?;
        if mutant!(self.mutants, SkipVerify) {
            return Ok(());
        }
        self.verify(offset, len, &mut [0; CHUNK], wait)
    }

    /// Programs one mark unit, syncs and reads it back.
    fn program_mark(&mut self, offset: u32, wait: Wait) -> Result<(), FlashError> {
        let unit = self.layout.unit as usize;
        let mut mark = [0u8; CHUNK];
        for (i, byte) in mark[..unit].iter_mut().enumerate() {
            *byte = self.layout.mark_byte(i);
        }
        let result = self.flash.program(offset, &mark[..unit], wait);
        let result = result.and_then(|()| self.flash.sync(wait));
        if mutant!(self.mutants, IgnoreErrors) {
            return Ok(());
        }
        result?;
        if mutant!(self.mutants, SkipVerify) {
            return Ok(());
        }
        for _ in 0..2 {
            let mut back = [0u8; CHUNK];
            self.flash.read(offset, &mut back[..unit], wait)?;
            if back[..unit] != mark[..unit] {
                return Err(FlashError::VerifyFailed);
            }
        }
        Ok(())
    }

    /// A1: complete a BUSY pair on the source. `Ok(false)`: none reads clear.
    fn mark_busy(&mut self, source: u8, wait: Wait) -> Result<bool, FlashError> {
        let base = self.layout.base(source);
        let pairs = self.layout.pairs;
        let mut clear_strike = false;
        let mut free = None;
        let read = self.read_marks(
            base + self.layout.strike(0),
            2 * pairs,
            wait,
            &mut |k, m| {
                if k % 2 == 0 {
                    clear_strike = m == Mark::Clear;
                } else if free.is_none() && clear_strike && m == Mark::Clear {
                    free = Some(k / 2);
                }
            },
        );
        match read {
            Err(Gone) => return Err(FlashError::Disconnected),
            Ok(false) => return Err(FlashError::ReadFailed),
            Ok(true) => {}
        }
        let Some(pair) = free else {
            return Ok(false);
        };
        let strike = base + self.layout.strike(pair);
        self.program_mark(strike, wait)?;
        if !mutant!(self.mutants, NoAck) {
            self.program_mark(strike + self.layout.unit, wait)?;
        }
        Ok(true)
    }

    /// The source still reads as it did and nothing reads valid above it.
    fn source_holds(&mut self, source: u8, before: Rec, wait: Wait) -> Result<bool, Gone> {
        if mutant!(self.mutants, NoSourceReread) {
            return Ok(true);
        }
        let now = self.read_record(source, wait)?.ok().flatten();
        if now.map(|n| (n.generation, n.crc)) != Some((before.generation, before.crc)) {
            return Ok(false);
        }
        for i in 0..self.layout.slots {
            if i == source {
                continue;
            }
            if let Ok(Some(other)) = self.read_record(i, wait)? {
                if other.generation > before.generation {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// fail-A: erase the target, then prove the source is still current.
    fn fail_commit(
        &mut self,
        target: u8,
        source: Option<(u8, Rec)>,
        cause: FlashError,
        wait: Wait,
    ) -> Attempt {
        if cause == FlashError::Disconnected {
            return Attempt::Unknown;
        }
        if mutant!(self.mutants, NoFailAErase) {
            return Attempt::Failed(cause);
        }
        if mutant!(self.mutants, FailAErasesSource) {
            let _ = source.map(|(i, _)| self.erase_slot(i, wait).is_ok());
        }
        if self.erase_slot(target, wait).is_err() {
            return Attempt::Unknown;
        }
        match source {
            None => Attempt::Failed(cause),
            Some((i, before)) => match self.source_holds(i, before, wait) {
                Ok(true) => Attempt::Failed(cause),
                _ => Attempt::Unknown,
            },
        }
    }

    /// RAD02 6.4.4, steps A0 to A6.
    fn attempt(
        &mut self,
        plan: Plan,
        payload: Payload<'_>,
        tried: &mut u32,
        wait: Wait,
    ) -> Attempt {
        let mut source = match self.rec(plan.source) {
            Some(rec) => rec,
            None => return Attempt::Unknown,
        };
        let before = (self.scan, self.current);
        // A0 and A2: pick a target and erase it; a target that will not erase
        // is given up for the next one.
        let mut marked = false;
        let mut refused: Option<FlashError> = None;
        let (target, generation) = loop {
            let Some(target) = self.choose_target(&plan, *tried) else {
                return match refused {
                    None => Attempt::Blocked,
                    Some(cause) => match self.source_holds(plan.source, source, wait) {
                        Ok(true) => Attempt::Failed(cause),
                        _ => Attempt::Unknown,
                    },
                };
            };
            let Some(generation) = self.next_generation(target) else {
                return Attempt::Full;
            };
            // A1: make the source BUSY before anything else is touched.
            let trusted = if mutant!(self.mutants, TrustBusy) {
                source.busy
            } else {
                source.proven || marked
            };
            if !trusted && !mutant!(self.mutants, NoBusy) {
                match self.mark_busy(plan.source, wait) {
                    Ok(true) => {
                        (source.busy, source.proven) = (true, true);
                        self.scan[usize::from(plan.source)] = Slot::Valid(source);
                        marked = true;
                    }
                    Ok(false) if plan.forced => {}
                    Ok(false) => return Attempt::Blocked,
                    Err(FlashError::Disconnected) => return Attempt::Unknown,
                    Err(cause) => return Attempt::Failed(cause),
                }
            }
            if mutant!(self.mutants, EraseFirst) {
                for i in 0..self.layout.slots {
                    if i != target && i != plan.source {
                        let _ = self.erase_slot(i, wait);
                    }
                }
            }
            if self.known_blank & bit(target) != 0 {
                break (target, generation);
            }
            match self.erase_slot(target, wait) {
                Ok(()) => break (target, generation),
                Err(FlashError::Disconnected) => return Attempt::Unknown,
                Err(cause) if mutant!(self.mutants, IgnoreErrors) => {
                    let _ = cause;
                    break (target, generation);
                }
                Err(cause) => {
                    *tried |= bit(target);
                    refused = Some(cause);
                }
            }
        };
        *tried |= bit(target);
        // A3 and A4: the body, then the commit point.
        let (len, crc) = self.encode(generation, plan.doubt, &payload);
        let base = self.layout.base(target);
        let body = self.layout.body_len(usize::from(len)) as usize;
        self.known_blank &= !bit(target);
        self.scan[usize::from(target)] = Slot::Invalid;
        let commit = base + self.layout.commit();
        let written = if mutant!(self.mutants, CommitFirst) {
            self.program_mark(commit, wait)
                .and_then(|()| self.program_body(base, body, wait))
        } else {
            self.program_body(base, body, wait)
                .and_then(|()| self.program_mark(commit, wait))
        };
        if let Err(cause) = written {
            return self.fail_commit(target, Some((plan.source, source)), cause, wait);
        }
        // Committed: the new record is current from here on.
        let new = Rec {
            generation,
            len,
            crc,
            doubt: plan.doubt,
            sealed: false,
            busy: false,
            proven: false,
        };
        self.scan[usize::from(target)] = Slot::Valid(new);
        self.current = Some(target);
        core::mem::swap(&mut self.top, &mut self.scratch);
        zeroize_bytes(self.scratch);
        if mutant!(self.mutants, SealEarly) {
            let _ = self.program_mark(base + self.layout.seal(), wait);
        }
        // A5: erase everything else (E2).
        let fallback = self.fallback_slot(target, plan.source);
        let kept = |i: u8| plan.keep && i == fallback;
        let mut sealed = true;
        for pass in 0..2 {
            for i in 0..self.layout.slots {
                let higher = self.rec(i).is_some_and(|r| r.generation > generation);
                if i == target || kept(i) || higher != (pass == 0) {
                    continue;
                }
                if self.fallback_for_mutant(i, target, plan.source) {
                    continue;
                }
                if mutant!(self.mutants, SkipE2) && i != plan.source {
                    continue;
                }
                if mutant!(self.mutants, SkipBlankE2)
                    && matches!(self.scan[usize::from(i)], Slot::Blank)
                {
                    continue;
                }
                if self.known_blank & bit(i) != 0 {
                    continue;
                }
                if let Err(cause) = self.erase_slot(i, wait) {
                    if cause == FlashError::Disconnected {
                        return Attempt::Unknown;
                    }
                    sealed = false;
                    break;
                }
            }
            if !sealed {
                break;
            }
        }
        // A6: SEAL.
        if (sealed || mutant!(self.mutants, SealAfterFailedE2)) && !mutant!(self.mutants, SealEarly)
        {
            match self.program_mark(base + self.layout.seal(), wait) {
                Ok(()) => sealed = true,
                Err(FlashError::Disconnected) => return Attempt::Unknown,
                Err(_) => sealed = false,
            }
        }
        self.scan[usize::from(target)] = Slot::Valid(Rec { sealed, ..new });
        if mutant!(self.mutants, StaleScan) {
            (self.scan, self.current) = before;
        }
        let sealed = sealed || mutant!(self.mutants, UnsealedIsFloor);
        Attempt::Committed { sealed }
    }

    /// How slot `i` reads, as a comparable value: the explorer uses it to drop
    /// reading plans that the store cannot tell apart.
    #[cfg(test)]
    pub(crate) fn probe(&mut self, i: u8, wait: Wait) -> alloc::vec::Vec<u8> {
        let mut out = alloc::vec::Vec::new();
        match self.scan_slot(i, wait) {
            Err(Gone) => out.push(0),
            Ok(Slot::Blank) => out.push(1),
            Ok(Slot::Invalid) => out.push(2),
            Ok(Slot::Unreadable) => out.push(3),
            Ok(Slot::Valid(r)) => {
                out.extend([4, u8::from(r.sealed), u8::from(r.busy), u8::from(r.proven)]);
                out.extend(r.generation.to_le_bytes());
                out.extend(r.crc.to_le_bytes());
                out.push(u8::from(r.doubt));
            }
        }
        out
    }

    /// The slot a keeping write leaves beside the new record: always the
    /// source (RAD02 6.4.7).
    #[allow(unused_variables)]
    fn fallback_slot(&self, target: u8, source: u8) -> u8 {
        if mutant!(self.mutants, KeepOldFallback) {
            // Defect: the older slot that was beside the source stays.
            let older = (0..self.layout.slots)
                .filter(|&k| k != target && k != source)
                .filter_map(|k| self.rec(k).map(|r| (r.generation, k)))
                .max();
            return older.map_or(source, |(_, k)| k);
        }
        source
    }

    /// Only for mutants: keep a slot that E2 should erase.
    #[allow(unused_variables)]
    fn fallback_for_mutant(&self, i: u8, target: u8, source: u8) -> bool {
        if mutant!(self.mutants, KeepSecond) {
            return i == source;
        }
        if mutant!(self.mutants, FallbackSecondHighest) {
            let second = (0..self.layout.slots)
                .filter(|&k| k != target && k != source)
                .filter_map(|k| self.rec(k).map(|r| (r.generation, k)))
                .max()
                .map_or(source, |(_, k)| k);
            return i == second;
        }
        false
    }

    // ----- write, reset, format, forced reset -------------------------------

    /// Turns an attempt into a write result and closes the handle if its
    /// picture of the slots is no longer known to be true.
    fn settle(&mut self, outcome: Attempt) -> Result<Written, WriteError> {
        let result = match outcome {
            Attempt::Committed { sealed } => Ok(Written::Committed { sealed }),
            Attempt::Failed(cause) => Err(WriteError::Failed(cause)),
            Attempt::Full => Err(WriteError::Full),
            Attempt::Blocked | Attempt::Unknown => Err(WriteError::Unknown),
        };
        let close = matches!(
            result,
            Ok(Written::Committed { sealed: false }) | Err(WriteError::Unknown)
        );
        if close && !mutant!(self.mutants, NoClose) {
            self.closed = true;
            if result.is_err() {
                self.current = None;
            }
        }
        result
    }

    /// Replaces the record (RAD02 6.4.6). Needs a `Current` from this handle's
    /// open.
    pub fn write(&mut self, payload: &[u8], wait: Wait) -> Result<Written, WriteError> {
        self.replace(payload, self.config.keep_fallback, wait)
    }

    /// Writes an empty record and keeps no fallback: after a sealed result no
    /// earlier record is at rest.
    pub fn reset(&mut self, wait: Wait) -> Result<Written, WriteError> {
        let keep = mutant!(self.mutants, ResetKeeps) && self.config.keep_fallback;
        self.replace(&[], keep, wait)
    }

    fn replace(&mut self, payload: &[u8], keep: bool, wait: Wait) -> Result<Written, WriteError> {
        if payload.len() > usize::from(self.config.payload_max) {
            return Err(WriteError::Full);
        }
        let Some(source) = self.current.filter(|_| !self.closed) else {
            return Err(WriteError::Closed);
        };
        let plan = Plan {
            source,
            doubt: false,
            keep,
            forced: false,
        };
        let mut tried = 0;
        let outcome = self.attempt(plan, Payload::Given(payload), &mut tried, wait);
        self.settle(outcome)
    }

    /// Initialises a store that holds no record: erases every slot, then
    /// writes the empty record at generation 1.
    pub fn format(&mut self, wait: Wait) -> Result<Written, FormatError> {
        if self.scan_all(wait).is_err() {
            return Err(FormatError::Unknown);
        }
        if self.current.take().is_some() {
            return Err(FormatError::HasRecord);
        }
        if self
            .scan
            .iter()
            .take(usize::from(self.layout.slots))
            .any(|s| matches!(s, Slot::Unreadable))
        {
            return Err(FormatError::Unknown);
        }
        self.erase_all_and_start(wait)
    }

    fn erase_all_and_start(&mut self, wait: Wait) -> Result<Written, FormatError> {
        let n = self.layout.slots;
        let target = 1 % n;
        let failed = |cause| match cause {
            FlashError::Disconnected => FormatError::Unknown,
            other => FormatError::Failed(other),
        };
        let mut first = None;
        if mutant!(self.mutants, FmtWriteFirst) {
            self.erase_slot(target, wait).map_err(failed)?;
            first = Some(self.put_first(target, wait).map_err(failed)?);
            self.program_mark(self.layout.base(target) + self.layout.seal(), wait)
                .map_err(failed)?;
        }
        for i in 0..n {
            if mutant!(self.mutants, FmtWriteFirst) && i == target {
                continue;
            }
            self.erase_slot(i, wait).map_err(failed)?;
        }
        if !mutant!(self.mutants, FmtWriteFirst) {
            match self.put_first(target, wait) {
                Ok(rec) => first = Some(rec),
                Err(cause) => {
                    let _ = self.erase_slot(target, wait);
                    return Err(failed(cause));
                }
            }
        }
        let sealed = match if mutant!(self.mutants, FmtWriteFirst) {
            Ok(())
        } else {
            self.program_mark(self.layout.base(target) + self.layout.seal(), wait)
        } {
            Ok(()) => true,
            Err(FlashError::Disconnected) => return Err(FormatError::Unknown),
            Err(_) => false,
        };
        // Always `Some`: one of the two paths above wrote it.
        let _ =
            first.map(|rec| self.scan[usize::from(target)] = Slot::Valid(Rec { sealed, ..rec }));
        self.current = Some(target);
        self.closed = !sealed;
        Ok(Written::Committed { sealed })
    }

    /// A3 and A4 for the empty record of generation 1.
    fn put_first(&mut self, target: u8, wait: Wait) -> Result<Rec, FlashError> {
        let (len, crc) = self.encode(1, false, &Payload::Given(&[]));
        let base = self.layout.base(target);
        let body = self.layout.body_len(usize::from(len)) as usize;
        self.known_blank &= !bit(target);
        self.program_body(base, body, wait)?;
        self.program_mark(base + self.layout.commit(), wait)?;
        let rec = Rec {
            generation: 1,
            len,
            crc,
            doubt: false,
            sealed: false,
            busy: false,
            proven: false,
        };
        self.scan[usize::from(target)] = Slot::Valid(rec);
        core::mem::swap(&mut self.top, &mut self.scratch);
        Ok(rec)
    }

    /// Wipes a store that stays `Unknown`, when its owner asks (RAD02 6.4.6).
    /// Never offered to the counter region or the replay store.
    pub fn forced_reset(&mut self, wait: Wait) -> Result<Written, WriteError> {
        if self.scan_all(wait).is_err() {
            return Err(WriteError::Unknown);
        }
        let format_instead = mutant!(self.mutants, FormatUnknown);
        let Some(source) = self.current.filter(|_| !format_instead) else {
            self.current = None;
            return self.erase_all_and_start(wait).map_err(|e| match e {
                FormatError::Failed(cause) => WriteError::Failed(cause),
                _ => WriteError::Unknown,
            });
        };
        let plan = Plan {
            source,
            doubt: false,
            keep: false,
            forced: true,
        };
        let mut tried = 0;
        let outcome = self.attempt(plan, Payload::Given(&[]), &mut tried, wait);
        // Until a commit, this handle has no `Current` of its own.
        let committed = matches!(outcome, Attempt::Committed { sealed: true });
        let result = self.settle(outcome);
        if !committed {
            self.current = None;
        }
        result
    }
}
