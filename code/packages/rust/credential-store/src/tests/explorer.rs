//! A bounded exhaustive explorer of the **real** store, on the fake flash.
//!
//! It ports the drafting model of RAD02 6.4.15 (`model3.py`), with one
//! difference that matters: the model had its own copy of the rule, while here
//! every step is the crate's code. The explorer only chooses the faults:
//!
//! * **cuts**: after every program, erase and sync it takes the image, and
//!   each image may be where the power failed;
//! * **readings**: at each boot every torn or ghost cell may come out any way
//!   F4 and F5 allow, including differently on two reads (the model's gap);
//!   reading plans the store cannot tell apart are explored once;
//! * **media faults** (with a budget): a record lost, a slot unreadable, and
//!   a failing, timing out, vanishing or silently ignored call, at every call
//!   of a write (also the model's gap).
//!
//! A search returns the number of states, or the first violation. It fails
//! closed: a run that explores nothing is an error.

use std::collections::{BTreeSet, HashSet};
use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

use mono_clock::Wait;

use crate::counter::{CounterConfig, CounterError, CounterRegion};
use crate::fake::{Block, FakeFlash, Fault, Plan, View};
use crate::flash::{FlashError, FlashGeometry};
use crate::layout::{crc32, Config, Layout};
use crate::mutant::Mutant;
use crate::provision::counter_with;
use crate::replay::{KeyRef, ReplayConfig, ReplayError, ReplayStore};
use crate::store::{Opened, RotatingStore, WriteError, Written};

const W: Wait = Wait::NoWait;
/// The write that probes a closed handle.
const PROBE: u8 = 200;
/// Stands for the empty record.
const EMPTY: u8 = 0;
type Image = Vec<Block>;
type Check = Result<(), String>;

/// A short picture of an image: per slot, state and marks.
pub(super) fn picture(shape: Shape, image: &[Block]) -> String {
    let commit = shape.layout().commit() as usize / 4;
    image
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mark = |u: usize| match (b.torn[u], b.data[u * 4]) {
                (false, 0xFF) => '.',
                (false, _) => 'S',
                (true, 0xFF) => 'e',
                (true, _) => 't',
            };
            let marks: String = (commit..b.torn.len()).map(mark).collect();
            let head = if b.data[..4] == *b"RST1" {
                let v = if b.data[15] == 0 {
                    0
                } else if b.data[5] == 0xC1 {
                    b.data[25]
                } else {
                    b.data[17]
                };
                format!("g{} v{v} d{}", b.data[7], b.data[6])
            } else {
                "-".into()
            };
            format!(
                "[{i}:{head} {marks}{}]",
                if b.ghost { " ghost" } else { "" }
            )
        })
        .collect()
}

/// A violation, with what was seen.
macro_rules! viol {
    ($($arg:tt)*) => { return Err(format!($($arg)*)) };
}

/// How some units of a block read, on the two reads.
type Readings = Vec<(u32, [View; 2])>;

/// One media fault of a run: a single bad call, or a block that will not
/// erase for the whole of it (which outlasts the three attempts).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Harm {
    Call(u32, Fault),
    Stuck(u16),
}

fn inflict(flash: &mut FakeFlash, harm: Option<Harm>) {
    match harm {
        Some(Harm::Call(at, fault)) => {
            flash.faults.insert(at, fault);
        }
        Some(Harm::Stuck(block)) => {
            flash.stuck.insert(block);
        }
        None => {}
    }
}

/// The shape of one explored store: one block per slot, two BUSY pairs.
#[derive(Clone, Copy)]
pub(super) struct Shape {
    pub n: u8,
    pub keep: bool,
    pub kind: u8,
    pub payload: u16,
    pub mutants: u64,
    pub pairs: u32,
}

impl Shape {
    pub fn store(n: u8, keep: bool) -> Self {
        Shape {
            n,
            keep,
            kind: 1,
            payload: 4,
            mutants: 0,
            pairs: 2,
        }
    }

    pub fn with(mut self, mutants: &[Mutant]) -> Self {
        for &m in mutants {
            self.mutants |= 1 << (m as u32);
        }
        self
    }

    pub fn config(&self) -> Config {
        Config {
            slots: self.n,
            blocks_per_slot: 1,
            kind: self.kind,
            payload_max: self.payload,
            keep_fallback: self.keep,
        }
    }

    fn body_units(&self) -> u32 {
        (17 + u32::from(self.payload) + 4).div_ceil(4)
    }

    pub fn geometry(&self) -> FlashGeometry {
        FlashGeometry {
            blocks: u16::from(self.n),
            block_bytes: (self.body_units() + 2 + 2 * self.pairs) * 4,
            program_bytes: 4,
            programs_per_unit: 1,
            erased: 0xFF,
            endurance: 0,
        }
    }

    pub fn layout(&self) -> Layout {
        Layout::new(&self.config(), &self.geometry(), self.pairs).unwrap()
    }

    pub fn flash(&self, image: &[Block]) -> FakeFlash {
        let mut flash = FakeFlash::new(self.geometry());
        flash.blocks = image.to_vec();
        flash.cuts = Some(Vec::new());
        flash
    }

    pub fn open_store<'a>(
        &self,
        flash: &'a mut FakeFlash,
        work: &'a mut [u8],
    ) -> RotatingStore<'a, &'a mut FakeFlash> {
        let mut store = RotatingStore::with_pairs(flash, self.config(), work, self.pairs).unwrap();
        store.mutants = self.mutants;
        store
    }

    /// The record in block `i`'s cells, however reliably: a cut during COMMIT
    /// or during an erase leaves such a slot, and it may stay as a fallback.
    pub fn holds_record(&self, block: &Block, i: u8) -> Option<u64> {
        let mut settled = block.clone();
        settled.torn.fill(false);
        self.complete(&settled, i).map(|(g, _)| g)
    }

    /// The record block `i` holds complete and stable, if any:
    /// `(generation, payload, at its place)`.
    pub fn complete(&self, block: &Block, i: u8) -> Option<(u64, Vec<u8>)> {
        let layout = self.layout();
        let commit = layout.commit() as usize;
        if block.torn[commit / 4] {
            return None;
        }
        if !(0..4).all(|k| block.data[commit + k] == layout.mark_byte(k)) {
            return None;
        }
        let d = &block.data;
        let len = usize::from(u16::from_le_bytes([d[15], d[16]]));
        if len > usize::from(self.payload)
            || block.torn[..self.body_units() as usize].iter().any(|&t| t)
        {
            return None;
        }
        let stored = u32::from_le_bytes(d[17 + len..21 + len].try_into().unwrap());
        let generation = u64::from_le_bytes(d[7..15].try_into().unwrap());
        (stored == crc32(&d[..17 + len]) && generation % u64::from(self.n) == u64::from(i))
            .then(|| (generation, d[17..17 + len].to_vec()))
    }

    pub fn records(&self, image: &[Block]) -> Vec<(u8, u64, Vec<u8>)> {
        (0..self.n)
            .filter_map(|i| {
                self.complete(&image[usize::from(i)], i)
                    .map(|(g, p)| (i, g, p))
            })
            .collect()
    }

    fn reliably_blank(&self, block: &Block) -> bool {
        !block.unstable() && block.data.iter().all(|&b| b == 0xFF)
    }

    /// After a sealed commit: nothing else at rest, bar one older fallback.
    fn at_rest(&self, image: &[Block], top: u64) -> Check {
        let mut others = 0;
        for i in 0..self.n {
            let block = &image[usize::from(i)];
            match self.complete(block, i) {
                Some((g, _)) if g == top => {}
                Some((g, _)) if self.keep && g < top => others += 1,
                Some(_) => viol!("a second record at rest in slot {i}"),
                None if self.reliably_blank(block) => {}
                None if self.keep && self.holds_record(block, i).is_some_and(|g| g < top) => {
                    others += 1;
                }
                None => viol!("slot {i} is not reliably blank at rest"),
            }
        }
        if others > 1 {
            viol!("two fallbacks at rest");
        }
        Ok(())
    }

    // ----- readings -----------------------------------------------------------

    /// Every way one unstable block might come out, before pruning.
    fn candidates(&self, block: &Block) -> Vec<Vec<(u32, [View; 2])>> {
        use View::{Erased as E, Garbage as G, Stored as S};
        let layout = self.layout();
        let units = self.geometry().block_bytes / 4;
        let commit = layout.commit() / 4;
        let body = self.body_units();
        let all = |v: [View; 2]| (0..units).map(|u| (u, v)).collect::<Vec<_>>();
        let fill =
            |from: u32, to: u32, v: [View; 2]| (from..to).map(|u| (u, v)).collect::<Vec<_>>();
        // Each element is a list of alternatives; a candidate takes one of each.
        let mut elements: Vec<Vec<Readings>> = Vec::new();
        if block.ghost {
            let mut out = vec![all([E, E]), all([G, G]), all([S, S])];
            // A record that was there may come back, its marks either way.
            let holds =
                (0..4).all(|k| block.data[(commit * 4) as usize + k] == layout.mark_byte(k));
            if holds {
                for seal in [[S, S], [E, E], [S, E], [E, S]] {
                    for busy in 0..4 {
                        let mut plan = fill(0, commit + 1, [S, S]);
                        plan.push((commit + 1, seal));
                        for p in 0..self.pairs {
                            let strike = commit + 2 + 2 * p;
                            let (a, b) = match busy {
                                0 => ([S, S], [S, S]),
                                1 => ([E, E], [E, E]),
                                2 => ([S, S], [E, E]),
                                _ => ([S, E], [E, E]),
                            };
                            plan.push((strike, a));
                            plan.push((strike + 1, b));
                        }
                        out.push(plan);
                    }
                }
                let mut flicker = fill(0, units, [S, S]);
                flicker[0].1 = [S, G];
                out.push(flicker);
                let mut flicker = fill(0, units, [S, S]);
                flicker[commit as usize].1 = [S, E];
                out.push(flicker);
            }
            return out;
        }
        if block.torn[..body as usize].iter().any(|&t| t) {
            elements.push(vec![
                fill(0, body, [S, S]),
                fill(0, body, [G, G]),
                fill(0, body, [S, G]),
                fill(0, body, [G, S]),
            ]);
        }
        for u in commit..units {
            if block.torn[u as usize] {
                elements.push(
                    [[S, S], [E, E], [G, G], [S, E], [E, S]]
                        .iter()
                        .map(|&v| vec![(u, v)])
                        .collect(),
                );
            }
        }
        let mut out = vec![Vec::new()];
        for alternatives in elements {
            out = out
                .iter()
                .flat_map(|have| {
                    alternatives.iter().map(move |a| {
                        let mut next: Vec<(u32, [View; 2])> = have.clone();
                        next.extend(a.iter().copied());
                        next
                    })
                })
                .collect();
        }
        out
    }

    /// The distinguishable readings of a whole image.
    pub fn readings(&self, image: &[Block]) -> Vec<Plan> {
        let mut plans = vec![Plan::default()];
        for (i, block) in image.iter().enumerate() {
            if !block.unstable() {
                continue;
            }
            let i16 = i as u16;
            let mut seen = HashSet::new();
            let mut distinct = Vec::new();
            for candidate in self.candidates(block) {
                for blank in [[true, true], [false, false], [true, false]] {
                    let mut plan = Plan::default();
                    for &(u, v) in &candidate {
                        plan.units.insert((i16, u), v);
                    }
                    // `true` only if every unit of the block could read erased.
                    let erased = block.data.chunks(4).enumerate().all(|(u, cell)| {
                        cell.iter().all(|&b| b == 0xFF)
                            || candidate
                                .iter()
                                .any(|&(k, v)| k as usize == u && v.contains(&View::Erased))
                    });
                    if blank[0] && !erased {
                        continue;
                    }
                    plan.blank.insert(i16, blank);
                    let mut flash = self.flash(image);
                    flash.plan = plan.clone();
                    let mut work = vec![0; 256];
                    let outcome = self.open_store(&mut flash, &mut work).probe(i as u8, W);
                    if seen.insert(outcome) {
                        distinct.push(plan);
                    }
                }
            }
            plans = plans
                .iter()
                .flat_map(|have| {
                    distinct.iter().map(move |add| {
                        let mut next = have.clone();
                        next.units.extend(add.units.clone());
                        next.blank.extend(add.blank.clone());
                        next
                    })
                })
                .collect();
        }
        plans
    }
}

/// Bounds of one search.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    pub cuts: u8,
    pub boots: u8,
    pub writes: u8,
    pub faults: u8,
}

pub(super) fn bounds(cuts: u8, boots: u8, writes: u8, faults: u8) -> Bounds {
    Bounds {
        cuts,
        boots,
        writes,
        faults,
    }
}

/// One thing done to the handle after the open.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Write(u8),
    Reset,
}

/// What a boot did.
struct Boot {
    open: OpenSeen,
    /// The result of the last op.
    last: Option<Result<Written, WriteError>>,
    /// Images a cut could leave during the last step.
    cuts: Vec<Image>,
    end: Image,
    calls_before_last: u32,
    calls: u32,
}

#[derive(Clone, PartialEq, Debug)]
enum OpenSeen {
    Current { value: u8, sealed: bool },
    Unformatted,
    Corrupt,
    Unknown,
}

fn value(record: &[u8]) -> u8 {
    record.first().copied().unwrap_or(EMPTY)
}

impl Shape {
    /// Opens, then performs `ops`, on a copy of `image`.
    fn boot(
        &self,
        image: &[Block],
        plan: &Plan,
        unreadable: Option<u16>,
        ops: &[Op],
        harm: Option<Harm>,
    ) -> Result<Boot, String> {
        let mut flash = self.flash(image);
        flash.plan = plan.clone();
        flash.unreadable.extend(unreadable);
        // A fault aimed at the step under test must not change what came
        // before it: the last op, or the one before the closed-handle probe.
        let armed = ops
            .len()
            .saturating_sub(if ops.last() == Some(&Op::Write(PROBE)) {
                2
            } else {
                1
            });
        let later = matches!(harm, Some(Harm::Stuck(_))) && !ops.is_empty();
        if !later {
            inflict(&mut flash, harm);
        }
        let mut work = vec![0; 256];
        let (open, last, mark, calls_before_last);
        {
            let mut store = self.open_store(&mut flash, &mut work);
            open = match store.open(W) {
                Opened::Current { record, report } => OpenSeen::Current {
                    value: value(record),
                    sealed: report.sealed,
                },
                Opened::Unformatted => OpenSeen::Unformatted,
                Opened::Corrupt => OpenSeen::Corrupt,
                Opened::Unknown => OpenSeen::Unknown,
            };
            let mut seen = (0, 0);
            let mut result = None;
            for (k, op) in ops.iter().enumerate() {
                if k + 1 == ops.len() {
                    seen = store.io(|f| (f.cuts.as_ref().map_or(0, Vec::len), f.calls));
                }
                if later && k == armed {
                    store.io(|f| inflict(f, harm));
                }
                result = Some(match op {
                    Op::Write(v) => store.write(&[*v], W),
                    Op::Reset => store.reset(W),
                });
            }
            last = result;
            (mark, calls_before_last) = seen;
        }
        if flash.misuse != 0 {
            viol!("programmed a cell that was not reliably erased\n{image:?}\n{plan:?}\n{harm:?} {ops:?}");
        }
        let cuts = flash.cuts.take().unwrap_or_default().split_off(mark);
        Ok(Boot {
            open,
            last,
            cuts,
            end: flash.blocks,
            calls_before_last,
            calls: flash.calls,
        })
    }
}

impl<'a, F: crate::flash::FlashRegion> RotatingStore<'a, F> {
    /// Lets a test look at the fake behind a handle.
    pub(crate) fn io<T>(&mut self, look: impl FnOnce(&mut F) -> T) -> T {
        look(self.flash_mut())
    }
}

// ----- the store search ----------------------------------------------------

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct History {
    /// The last value returned.
    obs: u8,
    /// Values of a write in flight.
    pend: BTreeSet<u8>,
    /// The value `obs` replaced (the fallback's, after a media fault).
    prev: Option<u8>,
    /// Writes reported `Failed`.
    failed: BTreeSet<u8>,
    /// A media fault has happened.
    lost: bool,
    /// A forced reset was begun.
    wipe: BTreeSet<u8>,
    /// Writes still undecided when a sealed answer was given under a media
    /// fault: RAD02 6.4.10 does not promise that such an answer stays.
    late: BTreeSet<u8>,
}

/// The history after an open returned `value`.
fn answered(h: &History, value: u8, sealed: bool) -> History {
    let mut next = h.clone();
    if sealed {
        if value != h.obs {
            next.prev = h.pend.contains(&value).then_some(h.obs);
        }
        next.obs = value;
        if next.lost {
            next.late.extend(next.pend.iter().copied());
        }
        next.pend.clear();
    } else {
        // Unsealed: an older record may still be at rest, so the answer is
        // not yet a floor (RAD02 6.4.10).
        next.pend.insert(value);
    }
    next
}

pub(super) struct Search {
    shape: Shape,
    seen: HashSet<(Image, History, u8, u8, u8, u8)>,
    pub states: u64,
    pub writes_done: u64,
    pub forced: u64,
}

fn step(b: Bounds, cuts: u8, boots: u8) -> Bounds {
    Bounds {
        cuts: b.cuts - cuts,
        boots: b.boots - boots,
        ..b
    }
}

/// Every media fault of a step that made calls `from..to` over `slots` slots.
fn faults(from: u32, to: u32, slots: u8) -> Vec<Harm> {
    let kinds = [
        Fault::Fail(FlashError::Hardware),
        Fault::Fail(FlashError::Timeout),
        Fault::Fail(FlashError::Disconnected),
        Fault::Fail(FlashError::ReadFailed),
        Fault::Ignored,
    ];
    (from..to)
        .flat_map(|at| kinds.into_iter().map(move |k| Harm::Call(at, k)))
        .chain((0..u16::from(slots)).map(Harm::Stuck))
        .collect()
}

impl Search {
    pub fn new(shape: Shape) -> Self {
        Search {
            shape,
            seen: HashSet::new(),
            states: 0,
            writes_done: 0,
            forced: 0,
        }
    }

    /// A formatted store holding the value 1.
    pub fn initial(shape: Shape) -> Image {
        let mut flash = shape.flash(&FakeFlash::new(shape.geometry()).blocks);
        let mut work = vec![0; 256];
        let clean = Shape {
            mutants: 0,
            ..shape
        };
        let mut store = clean.open_store(&mut flash, &mut work);
        store.format(W).unwrap();
        store.write(&[1], W).unwrap();
        drop(store);
        flash.blocks
    }

    pub fn run(shape: Shape, b: Bounds) -> Result<Search, String> {
        let mut search = Search::new(shape);
        let history = History {
            obs: 1,
            pend: BTreeSet::new(),
            // The initial store's fallback is the empty record of the format.
            prev: shape.keep.then_some(EMPTY),
            failed: BTreeSet::new(),
            lost: false,
            wipe: BTreeSet::new(),
            late: BTreeSet::new(),
        };
        search.off(Search::initial(shape), history, b)?;
        assert!(search.states > 1, "nothing was explored");
        Ok(search)
    }

    fn check_value(&self, v: u8, h: &History) -> Check {
        let mut allowed = h.pend.clone();
        allowed.insert(h.obs);
        allowed.extend(h.wipe.iter().copied());
        if h.lost {
            allowed.extend(h.late.iter().copied());
        }
        if self.shape.keep && h.lost {
            allowed.extend(h.prev);
        }
        // With a media fault only "never an earlier record" is claimed.
        let bad = if h.lost && v != EMPTY && h.obs != EMPTY && !h.pend.contains(&EMPTY) {
            v < h.obs && !(self.shape.keep && Some(v) == h.prev)
        } else {
            !allowed.contains(&v)
        };
        // Every reset writes the same empty value, so it cannot be told apart.
        if v != EMPTY && h.failed.contains(&v) {
            viol!("a write reported Failed became current: {v}");
        }
        if bad {
            viol!("wrong record {v}, last {}, in flight {:?}", h.obs, h.pend);
        }
        Ok(())
    }

    /// The device is off, holding `image`.
    fn off(&mut self, image: Image, h: History, b: Bounds) -> Check {
        if !self.seen.insert((
            image.clone(),
            h.clone(),
            b.cuts,
            b.boots,
            b.writes,
            b.faults,
        )) {
            return Ok(());
        }
        self.states += 1;
        let note = format!("\n  off {} {:?} {:?}", picture(self.shape, &image), h, b);
        self.off_inner(image, h, b)
            .map_err(|e| if e.len() < 9000 { e + &note } else { e })
    }

    fn off_inner(&mut self, image: Image, h: History, b: Bounds) -> Check {
        let records = self.shape.records(&image);
        if !h.lost && h.wipe.is_empty() && records.is_empty() {
            viol!("no complete record is left");
        }
        if b.boots == 0 {
            return Ok(());
        }
        if b.faults > 0 {
            for (i, _, _) in records {
                let mut broken = image.clone();
                broken[usize::from(i)].data[2] ^= 0xA5;
                let mut h = h.clone();
                h.lost = true;
                self.off(
                    broken,
                    h,
                    Bounds {
                        faults: b.faults - 1,
                        ..b
                    },
                )?;
            }
        }
        for plan in self.shape.readings(&image) {
            self.open(&image, &plan, None, &h, b)?;
            if b.faults == 0 {
                continue;
            }
            let less = Bounds {
                faults: b.faults - 1,
                ..b
            };
            let mut h = h.clone();
            h.lost = true;
            for i in 0..u16::from(self.shape.n) {
                self.open(&image, &plan, Some(i), &h, less)?;
            }
        }
        Ok(())
    }

    fn open(
        &mut self,
        image: &Image,
        plan: &Plan,
        unreadable: Option<u16>,
        h: &History,
        b: Bounds,
    ) -> Check {
        let boot = self.shape.boot(image, plan, unreadable, &[], None)?;
        if b.cuts > 0 {
            for cut in boot.cuts {
                self.off(cut, h.clone(), step(b, 1, 1))?;
            }
        }
        match boot.open {
            OpenSeen::Corrupt | OpenSeen::Unformatted => {
                if !h.lost && h.wipe.is_empty() {
                    viol!(
                        "{:?} without a media fault\n{:?}\n{:?}",
                        boot.open,
                        image,
                        plan
                    );
                }
                if !h.wipe.is_empty() {
                    self.wipe(image, plan, h, b, false)?;
                }
                Ok(())
            }
            OpenSeen::Unknown => {
                if unreadable.is_none() {
                    self.off(image.clone(), h.clone(), step(b, 0, 1))?;
                    if !self.shape.records(image).is_empty() {
                        self.forced += 1;
                        self.wipe(image, plan, h, b, true)?;
                    }
                }
                Ok(())
            }
            OpenSeen::Current { value, sealed } => {
                self.check_value(value, h)?;
                if !sealed && !h.lost && h.wipe.is_empty() && unreadable.is_none() {
                    viol!(
                        "unsealed without a media fault\n{}",
                        picture(self.shape, image)
                    );
                }
                let next = answered(h, value, sealed);
                // As in the model, nothing is claimed about what is at rest
                // while a forced reset is unfinished (see the test
                // `forced_reset_without_a_pair_can_leave_an_unsealed_slot`).
                if sealed && !h.lost && unreadable.is_none() && h.wipe.is_empty() {
                    let top = self.shape.records(&boot.end).iter().map(|r| r.1).max();
                    self.shape
                        .at_rest(&boot.end, top.ok_or("no top")?)
                        .map_err(|e| {
                            format!(
                                "{e}: open {} -> {} {:?} {plan:?}",
                                picture(self.shape, image),
                                picture(self.shape, &boot.end),
                                boot.open
                            )
                        })?;
                }
                self.off(boot.end.clone(), next.clone(), step(b, 0, 1))?;
                // A boot with a fault at each call of the recovery.
                if b.faults > 0 && !boot.calls.eq(&0) && unreadable.is_none() {
                    self.faulted(image, plan, &[], 0, boot.calls, h, &[], b)?;
                }
                if sealed && unreadable.is_none() {
                    self.writes(image, plan, &[], next, b)?;
                }
                Ok(())
            }
        }
    }

    /// Format or forced reset, after a store that stays `Unknown`.
    fn wipe(&mut self, image: &Image, plan: &Plan, h: &History, b: Bounds, forced: bool) -> Check {
        let mut flash = self.shape.flash(image);
        flash.plan = plan.clone();
        let mut work = vec![0; 256];
        let result = {
            let mut store = self.shape.open_store(&mut flash, &mut work);
            if forced {
                store.forced_reset(W).ok()
            } else {
                store.format(W).ok()
            }
        };
        if flash.misuse != 0 {
            viol!("programmed a cell that was not reliably erased");
        }
        let cuts = flash.cuts.take().unwrap_or_default();
        let mut during = h.clone();
        if during.wipe.is_empty() {
            during.wipe.insert(h.obs);
            during.wipe.extend(h.pend.iter().copied());
        }
        during.wipe.insert(EMPTY);
        if b.cuts > 0 {
            for cut in cuts {
                self.off(cut, during.clone(), step(b, 1, 1))?;
            }
        }
        if result == Some(Written::Committed { sealed: true }) {
            let mut after = during;
            after.obs = EMPTY;
            after.pend.clear();
            after.prev = None;
            self.off(flash.blocks, after, step(b, 0, 1))?;
        }
        Ok(())
    }

    /// `ops` then one more write or reset on the same handle.
    fn writes(&mut self, image: &Image, plan: &Plan, ops: &[Op], h: History, b: Bounds) -> Check {
        if b.writes == 0 {
            return Ok(());
        }
        // Increasing, so that "older" is "smaller".
        let new = 100 - b.writes;
        for op in [Op::Write(new), Op::Reset] {
            let new = match op {
                Op::Write(v) => v,
                Op::Reset => EMPTY,
            };
            let mut list = ops.to_vec();
            list.push(op);
            let boot = self.shape.boot(image, plan, None, &list, None)?;
            self.writes_done += 1;
            let left = Bounds {
                writes: b.writes - 1,
                ..b
            };
            let mut during = h.clone();
            during.pend = BTreeSet::from([new]);
            if b.cuts > 0 {
                for cut in &boot.cuts {
                    self.off(cut.clone(), during.clone(), step(left, 1, 1))?;
                }
            }
            if b.faults > 0 {
                self.faulted(
                    image,
                    plan,
                    &list,
                    boot.calls_before_last,
                    boot.calls,
                    &h,
                    &[new],
                    left,
                )?;
            }
            match boot.last {
                Some(Ok(Written::Committed { sealed: true })) => {
                    let mut after = h.clone();
                    after.obs = new;
                    after.prev = Some(h.obs);
                    after.pend.clear();
                    let records = self.shape.records(&boot.end);
                    let top = records.iter().max_by_key(|r| r.1).ok_or("no record")?;
                    if value(&top.2) != new {
                        viol!("Committed but the top is {:?}", top);
                    }
                    if !h.lost {
                        self.shape.at_rest(&boot.end, top.1)?;
                        if !self.shape.keep && records.len() != 1 {
                            viol!("a superseded record is at rest");
                        }
                    }
                    self.off(boot.end.clone(), after.clone(), step(left, 0, 1))?;
                    self.writes(image, plan, &list, after, left)?;
                }
                other => viol!("a write without faults gave {other:?} after {list:?}"),
            }
        }
        Ok(())
    }

    /// The last step again with one faulty call, then a power cycle.
    #[allow(clippy::too_many_arguments)]
    fn faulted(
        &mut self,
        image: &Image,
        plan: &Plan,
        ops: &[Op],
        from: u32,
        to: u32,
        h: &History,
        new: &[u8],
        b: Bounds,
    ) -> Check {
        for fault in faults(from, to, self.shape.n) {
            let boot = self.shape.boot(image, plan, None, ops, Some(fault))?;
            let less = Bounds {
                faults: b.faults - 1,
                ..b
            };
            let mut after = h.clone();
            after.lost = true;
            match boot.last {
                Some(Ok(Written::Committed { sealed: true })) => {
                    after.prev = Some(after.obs);
                    after.obs = new[0];
                    after.pend.clear();
                }
                Some(Err(WriteError::Failed(_))) => after.failed.extend(new),
                Some(Err(WriteError::Full)) => viol!("Full after a fault"),
                _ => after.pend.extend(new),
            }
            if let Some(Ok(Written::Committed { sealed: false }) | Err(WriteError::Unknown)) =
                boot.last
            {
                // The handle must now refuse writes.
                self.closed_after(image, plan, ops, fault)?;
            }
            if ops.is_empty() {
                if let OpenSeen::Current { value, sealed } = boot.open {
                    self.check_value(value, &after)?;
                    after = answered(&after, value, sealed);
                }
            }
            self.off(boot.end, after, step(less, 0, 1))?;
            if b.cuts > 0 {
                // Until the call returned, the write was only in flight.
                let mut during = h.clone();
                during.lost = true;
                during.pend.extend(new);
                for cut in boot.cuts {
                    self.off(cut, during.clone(), step(less, 1, 1))?;
                }
            }
        }
        Ok(())
    }

    fn closed_after(&self, image: &Image, plan: &Plan, ops: &[Op], fault: Harm) -> Check {
        let mut list = ops.to_vec();
        list.push(Op::Write(PROBE));
        let boot = self.shape.boot(image, plan, None, &list, Some(fault))?;
        if boot.last != Some(Err(WriteError::Closed)) || !boot.cuts.is_empty() {
            viol!("a closed handle accepted a write: {:?}", boot.last);
        }
        Ok(())
    }
}

// ----- format --------------------------------------------------------------

/// From a blank and from a garbage region: repeated format reaches the empty
/// record, whatever the cuts.
pub(super) fn search_format(shape: Shape, cuts: u8, boots: u8) -> Result<u64, String> {
    fn off(
        shape: Shape,
        seen: &mut HashSet<(Image, u8, u8)>,
        image: Image,
        cuts: u8,
        boots: u8,
    ) -> Check {
        if boots == 0 || !seen.insert((image.clone(), cuts, boots)) {
            return Ok(());
        }
        for plan in shape.readings(&image) {
            let boot = shape.boot(&image, &plan, None, &[], None)?;
            if cuts > 0 {
                for cut in boot.cuts {
                    off(shape, seen, cut, cuts - 1, boots - 1)?;
                }
            }
            match boot.open {
                OpenSeen::Corrupt | OpenSeen::Unformatted => {
                    let mut flash = shape.flash(&image);
                    flash.plan = plan.clone();
                    let mut work = vec![0; 256];
                    let result = shape.open_store(&mut flash, &mut work).format(W);
                    if result != Ok(Written::Committed { sealed: true }) || flash.misuse != 0 {
                        viol!("format did not complete: {result:?}");
                    }
                    if cuts > 0 {
                        for cut in flash.cuts.take().unwrap_or_default() {
                            off(shape, seen, cut, cuts - 1, boots - 1)?;
                        }
                    }
                    shape.at_rest(&flash.blocks, 1)?;
                    off(shape, seen, flash.blocks, cuts, boots - 1)?;
                }
                OpenSeen::Current { value, sealed } => {
                    if value != EMPTY {
                        viol!("format produced a record {value}");
                    }
                    if sealed {
                        let top = shape.records(&boot.end).iter().map(|r| r.1).max();
                        shape.at_rest(&boot.end, top.ok_or("no top")?)?;
                    }
                    off(shape, seen, boot.end, cuts, boots - 1)?;
                }
                OpenSeen::Unknown => off(shape, seen, image.clone(), cuts, boots - 1)?,
            }
        }
        Ok(())
    }
    let mut seen = HashSet::new();
    let blank = FakeFlash::new(shape.geometry()).blocks;
    let mut garbage = blank.clone();
    for block in &mut garbage {
        block.data.fill(0x33);
    }
    off(shape, &mut seen, blank, cuts, boots)?;
    off(shape, &mut seen, garbage, cuts, boots)?;
    assert!(seen.len() > 2);
    Ok(seen.len() as u64)
}

// ----- the restart loop ------------------------------------------------------

/// `boots` opens in a row, each cut after BUSY was completed and before
/// COMMIT. Four paths, as in the model; not a state search.
pub(super) fn search_brownout(shape: Shape, boots: u32) -> Result<u64, String> {
    let layout = shape.layout();
    let commit = layout.commit() as usize;
    let pair_units = commit / 4 + 2..commit / 4 + 2 + 2 * shape.pairs as usize;
    let used = |block: &Block| {
        pair_units
            .clone()
            .filter(|&u| block.data[u * 4..u * 4 + 4] != [0xFF; 4])
            .count()
    };
    let mut visited = HashSet::new();
    for offset in 0..4usize {
        // The first cut: a write, after its pair and before its COMMIT.
        let start = Search::initial(shape);
        let plan = Plan::default();
        let boot = shape.boot(&start, &plan, None, &[Op::Write(7)], None)?;
        // Images with a finished pair and no new COMMIT anywhere.
        let precommit = |cuts: &[Image], base: &Image| -> Vec<Image> {
            let begun = |c: &Image| {
                c.iter().zip(base).any(|(b, old)| {
                    let at = commit;
                    b.data[at..at + 4] != [0xFF; 4] && b.data[at..at + 4] != old.data[at..at + 4]
                })
            };
            cuts.iter()
                .take_while(|c| !begun(c))
                .filter(|c| *c != base)
                .filter(|c| {
                    // The pair on the source (the top) is complete.
                    let source = shape.records(base).iter().max_by_key(|r| r.1).map(|r| r.0);
                    source.is_some_and(|i| {
                        let b = &c[usize::from(i)];
                        used(b) >= 2 && b.torn.iter().all(|&t| !t)
                    })
                })
                .cloned()
                .collect()
        };
        let first = precommit(&boot.cuts, &start);
        let mut now = first
            .get(offset % first.len().max(1))
            .ok_or("no cut")?
            .clone();
        for k in 0..boots {
            visited.insert(now.clone());
            if shape.records(&now).is_empty() {
                viol!("no complete record");
            }
            if now
                .iter()
                .enumerate()
                .any(|(i, b)| shape.complete(b, i as u8).is_some() && used(b) > 2)
            {
                viol!("a further BUSY pair was used after {k} cuts");
            }
            let mut next = None;
            for plan in shape.readings(&now) {
                let boot = shape.boot(&now, &plan, None, &[], None)?;
                if !matches!(boot.open, OpenSeen::Current { sealed: true, .. }) {
                    viol!(
                        "recovery blocked after {} cuts: {} {:?} {plan:?}",
                        k + 1,
                        picture(shape, &now),
                        boot.open
                    );
                }
                let again = precommit(&boot.cuts, &now);
                if next.is_none() && !again.is_empty() {
                    next = Some(again[(offset + k as usize) % again.len()].clone());
                }
            }
            now = next.unwrap_or(now);
        }
    }
    assert!(!visited.is_empty());
    Ok(visited.len() as u64)
}

// ----- the counter region ----------------------------------------------------

const R: u64 = 1;

fn counter_config(n: u8) -> CounterConfig {
    CounterConfig {
        slots: n.max(5),
        blocks_per_slot: 1,
        block: R,
        limit: 1 << 40,
    }
}

pub(super) fn counter_shape(n: u8) -> Shape {
    Shape {
        n,
        keep: true,
        kind: 0xC1,
        payload: 16,
        mutants: 0,
        pairs: 2,
    }
}

pub(super) struct CounterSearch {
    shape: Shape,
    seen: HashSet<(Image, u64, u8, u8, u8, u8)>,
}

/// One boot of the counter adapter: open, load, then `stores` writes.
struct CounterBoot {
    opened: Result<(), CounterError>,
    /// Images a cut could leave, with what was issued by then.
    cuts: Vec<(Image, u64)>,
    end: Image,
    issued: u64,
}

impl CounterSearch {
    pub fn new(shape: Shape) -> Self {
        CounterSearch {
            shape,
            seen: HashSet::new(),
        }
    }

    pub fn initial(shape: Shape) -> Image {
        let mut flash = shape.flash(&FakeFlash::new(shape.geometry()).blocks);
        let mut work = vec![0; 256];
        let clean = Shape {
            mutants: 0,
            ..shape
        };
        let mut store = clean.open_store(&mut flash, &mut work);
        store.format(W).unwrap();
        store.write(&counter_config(shape.n).record(0), W).unwrap();
        drop(store);
        flash.blocks
    }

    fn boot(
        &self,
        image: &Image,
        plan: &Plan,
        stores: u8,
        issued: u64,
    ) -> Result<CounterBoot, String> {
        let mut flash = self.shape.flash(image);
        flash.plan = plan.clone();
        let mut work = vec![0; 256];
        let mut issued = issued;
        let mut cuts = Vec::new();
        let opened;
        {
            let store = self.shape.open_store(&mut flash, &mut work);
            let mut region = CounterRegion::over(store, counter_config(self.shape.n));
            let take = |region: &mut CounterRegion<'_, &mut FakeFlash>,
                        issued: u64,
                        cuts: &mut Vec<(Image, u64)>| {
                let new = region
                    .store
                    .io(|f| f.cuts.replace(Vec::new()).unwrap_or_default());
                cuts.extend(new.into_iter().map(|c| (c, issued)));
            };
            opened = region.open(W);
            take(&mut region, issued, &mut cuts);
            if opened.is_ok() {
                let mut value = region.load(W);
                take(&mut region, issued, &mut cuts);
                // The reserve, then `stores` more.
                for k in 0..=stores {
                    let Ok(from) = value else { break };
                    let step = if self.shape.mutants
                        & ((1 << Mutant::BigR as u32) | (1 << Mutant::AlwaysA as u32))
                        != 0
                    {
                        2 * R
                    } else {
                        R
                    };
                    let stored = region.compare_and_store(from, from + step, W);
                    take(&mut region, issued, &mut cuts);
                    if stored.is_err() {
                        break;
                    }
                    if from < issued {
                        viol!("counter value {from} issued twice (issued below {issued})");
                    }
                    issued = from + step;
                    if let Some(last) = cuts.last_mut() {
                        last.1 = issued;
                    }
                    value = Ok(from + step);
                    if k == 0 {
                        // A later load in the same open writes nothing.
                        let before = region.store.io(|f| f.programs);
                        value = region.load(W);
                        if region.store.io(|f| f.programs) != before || value != Ok(from + step) {
                            viol!("a second raise in one open");
                        }
                    }
                }
            }
        }
        if flash.misuse != 0 {
            viol!("programmed a cell that was not reliably erased");
        }
        Ok(CounterBoot {
            opened,
            cuts,
            end: flash.blocks,
            issued,
        })
    }

    pub fn off(&mut self, image: Image, issued: u64, b: Bounds) -> Check {
        let note = format!(
            "\n  counter {} issued {issued} {b:?}",
            picture(self.shape, &image)
        );
        self.off_inner(image, issued, b)
            .map_err(|e| if e.len() < 9000 { e + &note } else { e })
    }

    fn off_inner(&mut self, image: Image, issued: u64, b: Bounds) -> Check {
        if b.boots == 0
            || !self
                .seen
                .insert((image.clone(), issued, b.cuts, b.boots, b.writes, b.faults))
        {
            return Ok(());
        }
        if b.faults > 0 {
            for (i, _, _) in self.shape.records(&image) {
                let mut broken = image.clone();
                broken[usize::from(i)].data[2] ^= 0xA5;
                self.off(
                    broken,
                    issued,
                    Bounds {
                        faults: b.faults - 1,
                        ..b
                    },
                )?;
            }
        }
        for plan in self.shape.readings(&image) {
            self.run(&image, &plan, issued, b)?;
        }
        Ok(())
    }

    fn run(&mut self, image: &Image, plan: &Plan, issued: u64, b: Bounds) -> Check {
        let boot = self.boot(image, plan, b.writes, issued)?;
        if boot.opened == Err(CounterError::Unavailable) {
            self.off(image.clone(), issued, step(b, 0, 1))?;
        }
        if b.cuts > 0 {
            for (cut, by_then) in boot.cuts {
                self.off(cut, by_then, step(b, 1, 1))?;
            }
        }
        if boot.opened.is_ok() {
            self.off(boot.end, boot.issued, step(b, 0, 1))?;
        }
        Ok(())
    }
}

pub(super) fn search_counter(shape: Shape, b: Bounds) -> Result<u64, String> {
    let mut search = CounterSearch::new(shape);
    search.off(CounterSearch::initial(shape), 0, b)?;
    assert!(search.seen.len() > 1);
    Ok(search.seen.len() as u64)
}

/// The re-provisioning tool cut at every step, the field firmware started
/// after each cut, the tool repeated from the erase.
pub(super) fn search_provision(shape: Shape, b: Bounds) -> Result<u64, String> {
    let config = counter_config(shape.n);
    let clean = Shape {
        mutants: 0,
        ..shape
    };
    let tool = |image: &Image| -> Result<(Vec<Image>, Image), String> {
        let mut flash = clean.flash(image);
        let mut work = vec![0; 256];
        counter_with(&mut flash, config, 0, &mut work, W, shape.pairs)
            .map_err(|e| format!("provisioning failed: {e:?}"))?;
        if flash.misuse != 0 {
            viol!("the tool programmed a cell that was not erased");
        }
        Ok((flash.cuts.take().unwrap_or_default(), flash.blocks))
    };
    // A used region: ceilings up to 2 were stored.
    let mut used = clean.flash(&CounterSearch::initial(clean));
    let mut work = vec![0; 256];
    {
        let mut store = clean.open_store(&mut used, &mut work);
        store.open(W);
        store
            .write(&config.record(1), W)
            .map_err(|e| format!("{e:?}"))?;
        store
            .write(&config.record(2), W)
            .map_err(|e| format!("{e:?}"))?;
    }
    let mut todo = vec![used.blocks];
    let mut done = HashSet::new();
    let mut search = CounterSearch::new(shape);
    let mut end = None;
    while let Some(image) = todo.pop() {
        if !done.insert(image.clone()) {
            continue;
        }
        let (cuts, finished) = tool(&image)?;
        end = Some(finished.clone());
        for cut in cuts {
            if cut == finished {
                continue;
            }
            // Old values may still be found: nothing below 2 may be issued
            // again from an old record. The new numbering starts at 0.
            let fresh = shape.records(&cut).iter().any(|r| r.2 == config.record(0))
                || (0..shape.n).any(|i| {
                    let block = &cut[usize::from(i)];
                    shape.holds_record(block, i).is_some() && block.data[17..33] == config.record(0)
                });
            search.off(
                cut.clone(),
                if fresh { 0 } else { 2 },
                Bounds {
                    cuts: b.cuts.min(1),
                    ..b
                },
            )?;
            todo.push(cut);
        }
        // Keep the walk bounded: deeper tool cuts repeat states.
        if done.len() > 400 {
            break;
        }
    }
    search.off(end.ok_or("the tool never ran")?, 0, b)?;
    assert!(done.len() > 10);
    Ok(search.seen.len() as u64 + done.len() as u64)
}

// ----- the replay table ------------------------------------------------------

type Table<'a> = ReplayStore<'a, &'a mut FakeFlash, 2, 1>;

const SENDERS: [[u8; 8]; 2] = [[1; 8], [2; 8]];

fn key(i: usize) -> KeyRef {
    KeyRef {
        id: i as u8,
        check: [10 + i as u8; 8],
    }
}

pub(super) fn replay_shape(n: u8) -> Shape {
    Shape {
        n,
        keep: false,
        kind: 0xC2,
        payload: ReplayConfig::payload_len(2, 1) as u16,
        mutants: 0,
        pairs: 2,
    }
}

/// What must stay refused: the highest counter delivered per sender, `None`
/// once its key's retirement committed; and whether a retirement is in flight.
type Delivered = [Option<u64>; 2];

#[derive(Clone, Copy, Debug)]
enum Change {
    Raise(usize),
    Retire,
}

pub(super) struct ReplaySearch {
    shape: Shape,
    seen: HashSet<(Image, Delivered, u8, u8, u8, u8)>,
}

impl ReplaySearch {
    fn initial(shape: Shape) -> Image {
        let mut flash = shape.flash(&FakeFlash::new(shape.geometry()).blocks);
        let mut work = vec![0; 512];
        let mut encode = [0; 128];
        let clean = Shape {
            mutants: 0,
            ..shape
        };
        let mut store = clean.open_store(&mut flash, &mut work);
        store.format(W).unwrap();
        store.write(&crate::replay::empty_record(), W).unwrap();
        let mut table: Table<'_> = ReplayStore::over(store, 0, &mut encode).unwrap();
        table.open(W).unwrap();
        table.admit(SENDERS[0], key(0), 5, W).unwrap();
        table.admit(SENDERS[1], key(1), 5, W).unwrap();
        drop(table);
        flash.blocks
    }

    /// Every delivered frame must be refused, and in memory no sender may
    /// vanish except by a committed retirement.
    fn check(table: &mut Table<'_>, delivered: &Delivered, when: &str) -> Check {
        for i in 0..2 {
            let Some(d) = delivered[i] else { continue };
            if when == "in memory" && table.highest(SENDERS[i], key(i)).is_none_or(|h| h < d) {
                viol!("sender {i}: the ceiling {d} is no longer enforced in memory");
            }
            match table.accept(SENDERS[i], key(i), d, W) {
                Ok(()) => viol!("sender {i}: delivered {d} accepted again ({when})"),
                Err(
                    ReplayError::Replayed
                    | ReplayError::NoEntry
                    | ReplayError::Retired
                    | ReplayError::NotOpen,
                ) => {}
                Err(e) => viol!("sender {i}: {e:?}"),
            }
        }
        Ok(())
    }

    fn off(&mut self, image: Image, delivered: Delivered, b: Bounds) -> Check {
        let note = format!(
            "\n  replay {} delivered {delivered:?} {b:?}",
            picture(self.shape, &image)
        );
        self.off_inner(image, delivered, b)
            .map_err(|e| if e.len() < 9000 { e + &note } else { e })
    }

    fn off_inner(&mut self, image: Image, delivered: Delivered, b: Bounds) -> Check {
        if b.boots == 0
            || !self.seen.insert((
                image.clone(),
                delivered,
                b.cuts,
                b.boots,
                b.writes,
                b.faults,
            ))
        {
            return Ok(());
        }
        if b.faults > 0 {
            for (i, _, _) in self.shape.records(&image) {
                let mut broken = image.clone();
                broken[usize::from(i)].data[2] ^= 0xA5;
                self.off(
                    broken,
                    delivered,
                    Bounds {
                        faults: b.faults - 1,
                        ..b
                    },
                )?;
            }
        }
        for plan in self.shape.readings(&image) {
            self.changes(&image, &plan, &[], delivered, b)?;
        }
        Ok(())
    }

    /// Opens, applies `done` (which all committed), then tries each next
    /// change.
    fn changes(
        &mut self,
        image: &Image,
        plan: &Plan,
        done: &[Change],
        // What had been delivered before this boot.
        base: Delivered,
        b: Bounds,
    ) -> Check {
        let first = self.boot(image, plan, done, None, base, None)?;
        let delivered = first.delivered;
        if done.is_empty() {
            if b.cuts > 0 {
                for cut in &first.cuts {
                    self.off(cut.clone(), delivered, step(b, 1, 1))?;
                }
            }
            if !first.opened {
                return Ok(());
            }
            self.off(first.end.clone(), delivered, step(b, 0, 1))?;
        }
        if b.writes == 0 {
            return Ok(());
        }
        let retired = !first.second_known;
        let mut next = vec![Change::Raise(0)];
        if !retired {
            next.extend([Change::Raise(1), Change::Retire]);
        }
        for change in next {
            let left = Bounds {
                writes: b.writes - 1,
                ..b
            };
            let run = self.boot(image, plan, done, Some(change), base, None)?;
            // While it is in flight a retirement may or may not have happened.
            let mut during = delivered;
            if matches!(change, Change::Retire) {
                during[1] = None;
            }
            if b.cuts > 0 {
                for cut in &run.cuts {
                    self.off(cut.clone(), during, step(left, 1, 1))?;
                }
            }
            if !run.committed {
                viol!("a change without faults did not commit: {change:?}");
            }
            self.off(run.end.clone(), run.delivered, step(left, 0, 1))?;
            let mut list = done.to_vec();
            list.push(change);
            self.changes(image, plan, &list, base, left)?;
            if b.faults == 0 {
                continue;
            }
            for fault in faults(run.calls_before_last, run.calls, self.shape.n) {
                let bad = self.boot(image, plan, done, Some(change), base, Some(fault))?;
                let after = if bad.committed {
                    bad.delivered
                } else if matches!(change, Change::Retire) {
                    during
                } else {
                    delivered
                };
                let less = Bounds {
                    faults: left.faults - 1,
                    ..left
                };
                self.off(bad.end, after, step(less, 0, 1))?;
                if b.cuts > 0 {
                    // Until the call returned, the change was only in flight.
                    for cut in bad.cuts {
                        self.off(cut, during, step(less, 1, 1))?;
                    }
                }
            }
        }
        Ok(())
    }

    fn boot(
        &self,
        image: &Image,
        plan: &Plan,
        done: &[Change],
        last: Option<Change>,
        mut delivered: Delivered,
        fault: Option<Harm>,
    ) -> Result<ReplayBoot, String> {
        let mut flash = self.shape.flash(image);
        flash.plan = plan.clone();
        let later = matches!(fault, Some(Harm::Stuck(_))) && last.is_some();
        if !later {
            inflict(&mut flash, fault);
        }
        let mut work = vec![0; 512];
        let mut encode = [0; 128];
        let (opened, mut committed, mut calls_before_last, mut mark) = (true, true, 0, 0);
        let mut second_known = false;
        let opened = {
            let store = self.shape.open_store(&mut flash, &mut work);
            let mut table: Table<'_> =
                ReplayStore::over(store, 0, &mut encode).map_err(|e| format!("{e:?}"))?;
            let ok = opened && table.open(W).is_ok();
            if ok && done.is_empty() && fault.is_none() {
                Self::check(&mut table, &delivered, "open")?;
            }
            // Whatever was in `delivered` before this run, `done` has been
            // applied to it already by the caller.
            if ok {
                let changes = done.iter().copied().chain(last);
                let total = done.len() + usize::from(last.is_some());
                let mut given = delivered;
                for (k, change) in changes.enumerate() {
                    if k + 1 == total && last.is_some() {
                        (mark, calls_before_last) = table
                            .store
                            .io(|f| (f.cuts.as_ref().map_or(0, Vec::len), f.calls));
                        if later {
                            table.store.io(|f| inflict(f, fault));
                        }
                    }
                    let result = match change {
                        Change::Raise(i) => {
                            let next = table.highest(SENDERS[i], key(i)).map_or(1, |h| h + 1);
                            let r = table.accept(SENDERS[i], key(i), next, W);
                            if r.is_ok() {
                                given[i] = Some(next);
                            }
                            r
                        }
                        Change::Retire => {
                            let r = table.retire(key(1), W);
                            if r.is_ok() {
                                given[1] = None;
                            }
                            r
                        }
                    };
                    if k + 1 == total && last.is_some() {
                        committed = result.is_ok();
                    }
                    Self::check(&mut table, &given, "in memory")?;
                }
                delivered = given;
                second_known = table.highest(SENDERS[1], key(1)).is_some();
            }
            ok
        };
        if flash.misuse != 0 {
            viol!("programmed a cell that was not reliably erased");
        }
        let cuts = flash.cuts.take().unwrap_or_default().split_off(mark);
        Ok(ReplayBoot {
            second_known,
            opened,
            committed,
            delivered,
            cuts,
            end: flash.blocks,
            calls_before_last,
            calls: flash.calls,
        })
    }
}

struct ReplayBoot {
    /// The second sender still has an entry.
    second_known: bool,
    opened: bool,
    committed: bool,
    delivered: Delivered,
    cuts: Vec<Image>,
    end: Image,
    calls_before_last: u32,
    calls: u32,
}

pub(super) fn search_replay(shape: Shape, b: Bounds) -> Result<u64, String> {
    let mut search = ReplaySearch {
        shape,
        seen: HashSet::new(),
    };
    search.off(ReplaySearch::initial(shape), [Some(5), Some(5)], b)?;
    assert!(search.seen.len() > 1);
    Ok(search.seen.len() as u64)
}
