//! # Variable-cycle refinement (VER18 5.6): the vocabulary of a `refine` claim
//!
//! A `refine` claim says: the netlist, clocked, implements a specification **machine**. One
//! instruction of the machine is `c` clocks of the netlist, `c` in `1..=K`, and `c` is decided
//! by the *specification* (`done_k`), never by the netlist. This module is the claim's
//! vocabulary; `refine_prove` builds and checks the obligations.
//!
//! ```text
//!    boundary state s        clock 1          clock 2                 clock c
//!   +------------------+   +-----------+    +-----------+           +-----------+
//!   | Boundary(s)      |-->| s_1       |--->| s_2       |-- ... --->| s_c       |
//!   | Inv(s)           |   | o_1  i_1  |    | o_2  i_2  |           | Boundary  |
//!   | a = abs(s)       |   +-----------+    +-----------+           | Inv       |
//!   +------------------+                                            | abs(s_c)  |
//!         |                                                         |  = step_A |
//!         +----------------- step_A(a, ext(i_1..i_c)) ------------->|   (a, e)  |
//!                                                                   +-----------+
//!     o_k  is checked against  obs_k(a, i_1..i_{k-1})               (d), every k <= c
//! ```
//!
//! ## The ingredients, and where each lives
//!
//! | VER18 5.6 | here | written by | digested into `iface` |
//! |---|---|---|---|
//! | `A`, `step_A(a, e)` | [`Machine::fields`], [`Machine::step`] | the chip, generic over [`BvDomain`] | `abs`, and the `spec` column |
//! | `Boundary(s)` | [`Refinement::boundary`] (named conjuncts) | the chip, a [`Pred`] | `boundary`, `bonly` |
//! | `Inv(s)` | [`Refinement::inv`] (conjuncts) | the chip, a [`Pred`] | `inv` |
//! | `abs(s)` | [`AbsMap`]: a **declarative** wiring map | the chip | `abs` |
//! | `ext(i_1..i_c)` | [`Machine::ext`] | the chip | `ext` |
//! | `done_k` | [`Machine::done`] | the chip | `done` |
//! | `obs_k` | [`Machine::obs`], with the port classes of [`Refinement::observe_memory`] | the chip | `obs`, `mem` |
//! | `Env` | [`Refinement::env`] | the chip | `env` |
//! | `Rst`, `Init_A` | [`Refinement::rst`], [`Machine::init`] | the chip | `rst` |
//!
//! ## Why a new trait, not [`crate::Spec`]
//!
//! [`crate::Spec`] is one function from `(inputs, state)` to `(outputs, next state)`: one
//! clock, one comparison. A refinement needs **six** separately causal functions of the
//! specification and they must be *separate values* so the engine can check each cone by
//! itself:
//!
//! ```text
//!   step(a, e)          reads the abstract state and the external input only
//!   ext(k, i_1..i_K)    may read clocks <= k           (a function of the first k clocks)
//!   done(k, a, i_..)    may read clocks <= k           (causal, VER18 5.6)
//!   obs(k, a, i_..)     may read clocks <  k           (NOT i_k: the ROM has zero latency)
//!   init(a)             reads the abstract state only  (Init_A, 5.3)
//!   case(j, a, i_..)    optional: the class predicates of 6.4 (ii) and 11.2
//! ```
//!
//! Each of `ext`, `done`, `obs` is handed **all `K` clocks** of inputs on purpose. A function
//! that is only ever given the clocks it may read could not be wrong; the engine instead gives
//! it everything and **checks the cone** of what it returned (finding `HW10`), which is what
//! VER18 requires ("checked structurally for causality") and what makes a non-causal
//! `done`/`obs` a finding rather than an accident of the signature.
//!
//! ## `abs` is a map, not a function
//!
//! VER18 5.6 requires "completeness" (every flip-flop is mapped, control, or don't-care) and
//! "coverage" (every bit of every specification field is mapped exactly once, widths
//! matching). Both are statements about a *table*, so `abs` is a table:
//!
//! ```text
//!   AbsMap::new()
//!       .field("pc",  &[0, 1, 2, 3])        spec field `pc`, bit b is state bit  [b]
//!       .field("acc", &[4, 5, 6, 7])
//!       .control(&[8, 9, 10, 11, 12])       phase, fetch latches, ...
//!       .dont_care(&[13, 14])               D: justified by this very claim (5.3)
//! ```
//!
//! A function `abs(s)` that computes something could not be checked for completeness at all.
//! (A chip whose abstraction is not wiring needs a different relation; VER18 says "wiring
//! only" for Ingot-4.)
//!
//! ## Output ports are classified, not guessed
//!
//! Section 5.6 makes memory-port observations mandatory, but the engine cannot know which
//! output pins of a netlist are memory ports. So **every** output port must be classified by
//! the claim, exactly once (`HW10` otherwise):
//!
//! ```text
//!   observe_memory("rom_addr")    a port the core drives to a cut memory: obs is mandatory,
//!                                 and its cone may not contain a data input of the same clock
//!   observe("halted")             an optional observable pin: checked like a memory port
//!   ignore_output("debug")        declared NOT compared; the receipt does not say otherwise
//!                                 but the claim states it
//! ```
//!
//! ## Input ports are classified too
//!
//! The memory-port rule (the cone of a memory port holds no data input of its own clock) is
//! checked against the inputs the claim *declares* with [`Refinement::data_input`]. If the
//! claim could leave an input unmentioned, it could declare a spare pin the data input, keep
//! the real ROM byte unnamed (and pin it with an `Env`), and the rule would pass over a
//! combinational loop through the memory. So, exactly as for outputs, a claim that observes a
//! memory port must declare **every** input port once: `data_input` (the cut memory's data),
//! [`Refinement::reset_input`] (a pin `Rst` reads) or [`Refinement::control_input`] (anything
//! else). The pure clock pin is exempt. The refine row lists the data and the reset inputs
//! (`data=`, `reset=`); the control set is the rest. A client that cites the row names the
//! data and reset pins itself ([`crate::Row::supports_isa_equivalence`]).
//!
//! ## No assumed predicate may narrow an input
//!
//! A claim that observes a memory port is a statement about **every content of the cut
//! memory**: every value of the declared data inputs, at every clock. Two of the claim's
//! predicates read input bits and are *assumed*, not proved:
//!
//! ```text
//!   refine        assumes   Env(i_k)   and   NOT Rst(i_k)     at every clock k
//!   second form   assumes   Env(i)     and   Rst(i)
//! ```
//!
//! An `Env` over the ROM byte obviously narrows it. So does an `Rst` over the ROM byte,
//! through its negation: with `Rst = rst | rom[3]` the refinement only ever sees bytes with
//! `rom[3] = 0`, and the second form merely asks that the netlist really reset on the others
//! (a hostile netlist will). A control pin in `Rst` narrows the same way: `Rst = rst | test`
//! means the refinement never sees `test = 1`. An `Env` at least shows in the row (and
//! disqualifies it as an ISA basis); `Rst` shows only as a digest. So, for a claim that
//! observes a memory port (`HW10` otherwise, in the refine claim and in its second-form reset
//! claim alike):
//!
//! ```text
//!   cone(Rst)  is within the bits of the declared RESET inputs   (reset_input, in the row
//!                                                                 as `reset=`)
//!   cone(Env)  holds no bit of a declared DATA input
//! ```
//!
//! and the consumer names the reset pins it accepts; the row's `reset=` must be exactly
//! that list.
//!
//! Every other predicate of the claim is harmless by construction, and is left alone:
//!
//! | predicate | reads | assumed or proved? |
//! |---|---|---|
//! | `Boundary`, `Inv` | state bits only (checked) | assumed at the start, **re-proved** at the end of every instruction (b) and after reset (second form) |
//! | `done_k` | `a`, clocks `<= k` | not an assumption: it chooses `c`; an input on which no `done_k` holds violates (a), and (b), (c), (d) are compared at whichever `c` it chooses |
//! | `ext`, `step_A`, `obs_k`, `Init_A` | as documented | compared against the netlist |
//! | `case_j` | `a`, clock 1 | only in non-vacuity witnesses; never a constraint |
//!
//! `done`, `ext` and the classes *should* read the ROM byte (that is what decoding is); they
//! are the specification, and a consumer pins the specification by the row's `spec` digest.
//! A claim that observes **no** memory port is exempt: it says "correct given supplied
//! bytes" and may assume what it likes about them.
//!
//! The label of the row says what the claim is: with at least one `observe_memory` it is
//! `LABEL_REFINE_OBS`; without, `LABEL_REFINE_NO_OBS` ("correct given supplied bytes"), and
//! such a row is not a basis for `gate.isa-equivalence` ([`crate::Row::supports_isa_equivalence`]).
//!
//! ## Honest limits of this slice
//!
//! * The first form of the `reset` claim keeps refusing a non-empty `D`: the justification of a
//!   don't-care bit is the `refine` claim, which does not cite the first form here, so there is
//!   no citation cycle to resolve (VER18 14.5).
//! * The case split of 11.2 is **pending**: the classes of [`Machine::cases`] are witnessed
//!   (6.4 (ii)) but the miter is not split.
//! * `abs` is wiring: no inversion, no arithmetic.

use crate::claim::{Constraint, Pred, SpecIo};
use crate::domain::{BvDomain, Concrete, Lanes, Symbolic};
use bit_blaster::bv::BitVec;

/// A field of the specification's state: a name and a width.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldDef {
    /// The field name (an identifier: it is part of messages and of the `abs` digest).
    pub name: String,
    /// The width in bits, at least 1.
    pub width: usize,
}

impl FieldDef {
    /// A field of `width` bits.
    pub fn new(name: &str, width: usize) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            width,
        }
    }
}

/// The specification machine of a `refine` claim (VER18 5.6): see the module documentation.
///
/// Every method is generic over [`BvDomain`] and is run in both domains: [`Symbolic`] builds
/// the miter, [`Concrete`] replays a counterexample or a control model. `a` is the abstract
/// state, **one value per field** in [`Machine::fields`] order. `ins` is one [`SpecIo`] per
/// clock (`ins[0]` is clock 1); its `inputs` are the netlist's input ports at that clock (the
/// clock pin reads 0) and its `state` is empty: the specification never sees the netlist's
/// state, only `a`.
///
/// `k` is a clock number, **starting at 1**.
pub trait Machine {
    /// The specification's state fields, in the order of the `a` slices below. Names are
    /// unique; every field is at least one bit wide.
    fn fields(&self) -> Vec<FieldDef>;

    /// `step_A(a, e)`: the next abstract state, one value per field, same order and widths.
    /// `e` is whatever [`Machine::ext`] returned (the same shape for every `k`).
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String>;

    /// `Init_A(a)`: a 1-bit value, 1 where `a` is an initial state of the specification
    /// (VER18 5.3). Used by the second form of the reset claim.
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String>;

    /// `ext(i_1..i_k)`: how the external input `e` of the specification is read when the
    /// instruction executes at clock `k`. It may read `ins[..k]` only (checked, `HW10`). The
    /// shape (count and widths) must be the same for every `k`.
    fn ext<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String>;

    /// `done_k(a, i_1..i_k)`: a 1-bit value, 1 where the specification says the instruction
    /// is complete after `k` clocks. May read `ins[..k]` only (checked, `HW10`).
    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String>;

    /// `obs_k(a, i_1..i_{k-1})`: the values the declared observed output ports must carry at
    /// clock `k`, one per observed port in declaration order (memory and optional ports,
    /// [`Refinement::observe_memory`] and [`Refinement::observe`]), each as wide as its port.
    /// May read `ins[..k-1]` only (checked, `HW10`).
    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String>;

    /// The names of the specification's instruction classes (VER18 6.4 (ii), 11.2). Each
    /// class is witnessed non-vacuous even though the claim is not split. May be empty.
    fn cases(&self) -> Vec<String> {
        Vec::new()
    }

    /// `case_j(a, i_1..)`: a 1-bit value, 1 where class `j` applies. Never called when
    /// [`Machine::cases`] is empty. May read the inputs of clock 1 only.
    fn case<D: BvDomain>(
        &self,
        d: &mut D,
        j: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        let _ = (j, a, ins);
        Ok(d.constant(1, 1))
    }

    /// Whether the machine has an invariant of its own, `A.inv` (VER04y 6.1 (e)). The default
    /// is no: a machine that has none is checked exactly as before, with no (e) conjunct.
    /// Must agree with [`Machine::inv`]: a machine that answers `true` here has its `inv`
    /// asked for, and a refine claim over it gets obligation (e).
    fn has_inv(&self) -> bool {
        false
    }

    /// `A.inv(a)`: the specification's own invariant, over the abstract state `a` only. It is
    /// never an assumption: obligation (e) of a `refine` claim asks that `Boundary(s)` and
    /// `Inv(s)` imply it (so the spec's `step` is never relied on where it has no meaning),
    /// and the `init` row asks that it hold at every initial state. Read only when
    /// [`Machine::has_inv`] is true.
    fn inv<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        let _ = a;
        Ok(d.constant(1, 1))
    }
}

/// [`Machine`] as an object: one method per function and domain. The generic methods of
/// [`Machine`] cannot be made into a trait object, so the claim stores this and calls the
/// method of the domain it is building in.
pub(crate) trait MachineObj {
    fn fields(&self) -> Vec<FieldDef>;
    fn cases(&self) -> Vec<String>;
    fn step_s(&self, d: &mut Symbolic, a: &[BitVec], e: &[BitVec]) -> R<Vec<BitVec>>;
    fn step_c(&self, d: &mut Concrete, a: &[Lanes], e: &[Lanes]) -> R<Vec<Lanes>>;
    fn init_s(&self, d: &mut Symbolic, a: &[BitVec]) -> R<BitVec>;
    fn init_c(&self, d: &mut Concrete, a: &[Lanes]) -> R<Lanes>;
    fn ext_s(&self, d: &mut Symbolic, k: usize, ins: &[SpecIo<BitVec>]) -> R<Vec<BitVec>>;
    fn ext_c(&self, d: &mut Concrete, k: usize, ins: &[SpecIo<Lanes>]) -> R<Vec<Lanes>>;
    fn done_s(&self, d: &mut Symbolic, k: usize, a: &[BitVec], ins: &[SpecIo<BitVec>])
        -> R<BitVec>;
    fn done_c(&self, d: &mut Concrete, k: usize, a: &[Lanes], ins: &[SpecIo<Lanes>]) -> R<Lanes>;
    fn obs_s(
        &self,
        d: &mut Symbolic,
        k: usize,
        a: &[BitVec],
        ins: &[SpecIo<BitVec>],
    ) -> R<Vec<BitVec>>;
    fn obs_c(
        &self,
        d: &mut Concrete,
        k: usize,
        a: &[Lanes],
        ins: &[SpecIo<Lanes>],
    ) -> R<Vec<Lanes>>;
    fn case_s(&self, d: &mut Symbolic, j: usize, a: &[BitVec], ins: &[SpecIo<BitVec>])
        -> R<BitVec>;
    fn case_c(&self, d: &mut Concrete, j: usize, a: &[Lanes], ins: &[SpecIo<Lanes>]) -> R<Lanes>;
    /// `A.inv` (see [`Machine::has_inv`]); the default is a machine with none.
    fn has_inv(&self) -> bool {
        false
    }
    fn inv_s(&self, d: &mut Symbolic, a: &[BitVec]) -> R<BitVec> {
        let _ = a;
        Ok(d.constant(1, 1))
    }
    fn inv_c(&self, d: &mut Concrete, a: &[Lanes]) -> R<Lanes> {
        let _ = a;
        Ok(d.constant(1, 1))
    }
}

/// What a machine function answers: a value, or the text of why it could not.
pub(crate) type R<T> = Result<T, String>;

impl<M: Machine> MachineObj for M {
    fn fields(&self) -> Vec<FieldDef> {
        Machine::fields(self)
    }
    fn cases(&self) -> Vec<String> {
        Machine::cases(self)
    }
    fn step_s(&self, d: &mut Symbolic, a: &[BitVec], e: &[BitVec]) -> R<Vec<BitVec>> {
        Machine::step(self, d, a, e)
    }
    fn step_c(&self, d: &mut Concrete, a: &[Lanes], e: &[Lanes]) -> R<Vec<Lanes>> {
        Machine::step(self, d, a, e)
    }
    fn init_s(&self, d: &mut Symbolic, a: &[BitVec]) -> R<BitVec> {
        Machine::init(self, d, a)
    }
    fn init_c(&self, d: &mut Concrete, a: &[Lanes]) -> R<Lanes> {
        Machine::init(self, d, a)
    }
    fn ext_s(&self, d: &mut Symbolic, k: usize, ins: &[SpecIo<BitVec>]) -> R<Vec<BitVec>> {
        Machine::ext(self, d, k, ins)
    }
    fn ext_c(&self, d: &mut Concrete, k: usize, ins: &[SpecIo<Lanes>]) -> R<Vec<Lanes>> {
        Machine::ext(self, d, k, ins)
    }
    fn done_s(
        &self,
        d: &mut Symbolic,
        k: usize,
        a: &[BitVec],
        ins: &[SpecIo<BitVec>],
    ) -> R<BitVec> {
        Machine::done(self, d, k, a, ins)
    }
    fn done_c(&self, d: &mut Concrete, k: usize, a: &[Lanes], ins: &[SpecIo<Lanes>]) -> R<Lanes> {
        Machine::done(self, d, k, a, ins)
    }
    fn obs_s(
        &self,
        d: &mut Symbolic,
        k: usize,
        a: &[BitVec],
        ins: &[SpecIo<BitVec>],
    ) -> R<Vec<BitVec>> {
        Machine::obs(self, d, k, a, ins)
    }
    fn obs_c(
        &self,
        d: &mut Concrete,
        k: usize,
        a: &[Lanes],
        ins: &[SpecIo<Lanes>],
    ) -> R<Vec<Lanes>> {
        Machine::obs(self, d, k, a, ins)
    }
    fn case_s(
        &self,
        d: &mut Symbolic,
        j: usize,
        a: &[BitVec],
        ins: &[SpecIo<BitVec>],
    ) -> R<BitVec> {
        Machine::case(self, d, j, a, ins)
    }
    fn case_c(&self, d: &mut Concrete, j: usize, a: &[Lanes], ins: &[SpecIo<Lanes>]) -> R<Lanes> {
        Machine::case(self, d, j, a, ins)
    }
    fn has_inv(&self) -> bool {
        Machine::has_inv(self)
    }
    fn inv_s(&self, d: &mut Symbolic, a: &[BitVec]) -> R<BitVec> {
        Machine::inv(self, d, a)
    }
    fn inv_c(&self, d: &mut Concrete, a: &[Lanes]) -> R<Lanes> {
        Machine::inv(self, d, a)
    }
}

/// The abstraction map of a `refine` claim (VER18 5.6): which state bit feeds which bit of
/// which specification field, and which state bits are control or don't-care.
///
/// State bits are numbered as the cut numbers them: flop order, the raw `Q` (the index of
/// `hnl_aig::state_index`). Every state bit must have exactly one role (`HW10` otherwise).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbsMap {
    pub(crate) fields: Vec<(String, FieldBits)>,
    pub(crate) control: Vec<usize>,
    pub(crate) dont_care: Vec<usize>,
}

/// The state bits of one mapped field: a list, or a range that is **not** expanded until the
/// claim has checked it against the netlist's state width (a range of `usize::MAX` bits must
/// cost a comparison, never an allocation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FieldBits {
    List(Vec<usize>),
    Range { first: usize, n: usize },
}

impl FieldBits {
    /// The number of bits the entry declares.
    pub(crate) fn len(&self) -> usize {
        match self {
            FieldBits::List(v) => v.len(),
            FieldBits::Range { n, .. } => *n,
        }
    }

    /// The bits, in order. Call it only after `len()` has been bounded.
    pub(crate) fn expand(&self) -> Vec<usize> {
        match self {
            FieldBits::List(v) => v.clone(),
            FieldBits::Range { first, n } => (0..*n).map(|i| first.saturating_add(i)).collect(),
        }
    }
}

impl AbsMap {
    /// An empty map.
    pub fn new() -> AbsMap {
        AbsMap::default()
    }

    /// Map specification field `name`: bit `b` of the field is state bit `bits[b]` (LSB
    /// first). A name given twice is refused when the claim is checked (`HW10`), not here: a
    /// builder that silently replaced the first entry would hide the mistake.
    pub fn field(mut self, name: &str, bits: &[usize]) -> AbsMap {
        self.fields
            .push((name.to_string(), FieldBits::List(bits.to_vec())));
        self
    }

    /// Map field `name` onto the `n` consecutive state bits `first .. first + n`.
    pub fn field_range(mut self, name: &str, first: usize, n: usize) -> AbsMap {
        // Not expanded here: `n` is the claimant's word, and the netlist's width is not known
        // yet. The claim bounds it (`HW10`) before it is ever collected.
        self.fields
            .push((name.to_string(), FieldBits::Range { first, n }));
        self
    }

    /// State bits that are *control*: phase, fetch latches, anything the specification does
    /// not see. Their values on a boundary are constrained only by `Boundary` and `Inv`.
    pub fn control(mut self, bits: &[usize]) -> AbsMap {
        self.control.extend_from_slice(bits);
        self
    }

    /// The don't-care set `D` (VER18 5.3): state bits no claim that reads them can observe.
    /// The refinement quantifies over all values of these bits, which is what justifies them.
    pub fn dont_care(mut self, bits: &[usize]) -> AbsMap {
        self.dont_care.extend_from_slice(bits);
        self
    }

    /// The canonical text the `abs` column of a receipt hashes: every field, control and
    /// don't-care entry, in the order given.
    pub(crate) fn canonical(&self) -> Vec<u8> {
        let mut t = String::from("abs-map 1\n");
        for (name, bits) in &self.fields {
            t.push_str(&format!("field {name} {}", bits.len()));
            for b in bits.expand() {
                t.push_str(&format!(" {b}"));
            }
            t.push('\n');
        }
        for (what, bits) in [("control", &self.control), ("dont-care", &self.dont_care)] {
            t.push_str(what);
            for b in bits {
                t.push_str(&format!(" {b}"));
            }
            t.push('\n');
        }
        t.into_bytes()
    }
}

/// How the claim classifies one output port of the netlist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PortClass {
    /// A port the core drives to a cut memory: mandatory.
    Memory,
    /// An optional observable pin.
    Optional,
    /// Declared not compared.
    Ignored,
}

/// A named constraint (a conjunct of `Boundary` or `Inv`).
pub(crate) struct Named<'a> {
    pub name: String,
    pub c: Constraint<'a>,
}

/// Everything a `refine` claim and its second-form reset claim share: **the same edges**
/// (VER18 5.3: "the second form MUST be built from the same edges as the refine claim that
/// cites it"). Build it once and hand it to [`crate::Claim::refine`] and
/// [`crate::Claim::reset_second_form_of`]:
///
/// ```text
///   let r = Refinement::new(&machine, "machine source text", 2)
///       .abs(map)
///       .boundary("phase0", &phase_is_0)
///       .inv(&sp_not_3)
///       .rst(&rst_input)
///       .observe_memory("addr")
///       .data_input("rom")
///       .reset_input("rst");
///   let reset = Claim::reset_second_form_of("gate/c/reset2", &r);
///   let refine = Claim::refine("gate/c/refine", &r, "gate/c/inv", "gate/c/reset2");
/// ```
///
/// Two claims built from two `Refinement` values that differ in any predicate have different
/// `iface` digests, and the citation closure refuses the pair (`HW10`).
pub struct Refinement<'a> {
    pub(crate) machine: &'a dyn MachineObj,
    pub(crate) source: String,
    pub(crate) k: u32,
    pub(crate) abs: Option<AbsMap>,
    pub(crate) boundary: Vec<Named<'a>>,
    pub(crate) invs: Vec<Named<'a>>,
    pub(crate) env: Option<Constraint<'a>>,
    pub(crate) rst: Option<Constraint<'a>>,
    pub(crate) ports: Vec<(String, PortClass)>,
    pub(crate) data_inputs: Vec<String>,
    pub(crate) control_inputs: Vec<String>,
    pub(crate) reset_inputs: Vec<String>,
    pub(crate) wrapped: bool,
}

impl<'a> Refinement<'a> {
    /// A refinement of `machine` with bound `K = k` (at least 1, at most
    /// `Limits::max_refine_k`). `source` is the text of the specification model (typically
    /// `include_str!` of its file): its SHA-256 is part of the receipt's `spec` field.
    pub fn new<M: Machine>(machine: &'a M, source: &str, k: u32) -> Refinement<'a> {
        Refinement {
            machine,
            source: source.to_string(),
            k,
            abs: None,
            boundary: Vec::new(),
            invs: Vec::new(),
            env: None,
            rst: None,
            ports: Vec::new(),
            data_inputs: Vec::new(),
            control_inputs: Vec::new(),
            reset_inputs: Vec::new(),
            wrapped: false,
        }
    }

    /// Declare that the machine is a **wrapper the client built on top of a model** (it states
    /// something the model does not, such as a one-clock frame), not the model itself. The
    /// refine row then carries [`crate::labels::LABEL_REFINE_WRAPPED`] and is not a basis for
    /// `gate.isa-equivalence`.
    pub fn wrapped(mut self) -> Refinement<'a> {
        self.wrapped = true;
        self
    }

    /// The abstraction map.
    pub fn abs(mut self, map: AbsMap) -> Refinement<'a> {
        self.abs = Some(map);
        self
    }

    /// A named conjunct of `Boundary(s)`: a predicate over **state bits only**. Every
    /// conjunct is listed in the receipt (`bonly`, VER18 5.6 "boundary-only conjuncts"): it
    /// is established only by the second form of the reset claim and by obligation (b), and
    /// it has its own conjunct control. At least one is required.
    pub fn boundary<P: Pred>(mut self, name: &str, pred: &'a P) -> Refinement<'a> {
        self.boundary.push(Named {
            name: name.to_string(),
            c: Constraint {
                id: name.to_string(),
                sym: Box::new(move |d, io| pred.eval(d, io)),
                conc: Box::new(move |d, io| pred.eval(d, io)),
            },
        });
        self
    }

    /// A conjunct of `Inv(s)`, the inductive invariant the claim is stated under: a predicate
    /// over state bits only. The `invariant` claim that proves it is named by
    /// [`crate::Claim::refine`] and must have the same conjunct set (same structural digest).
    /// At least one is required.
    pub fn inv<P: Pred>(mut self, pred: &'a P) -> Refinement<'a> {
        let n = self.invs.len();
        self.invs.push(Named {
            name: format!("inv{n}"),
            c: Constraint {
                id: format!("inv{n}"),
                sym: Box::new(move |d, io| pred.eval(d, io)),
                conc: Box::new(move |d, io| pred.eval(d, io)),
            },
        });
        self
    }

    /// The environment predicate `Env` over input bits only (VER18 5.4), id `id` in the
    /// receipt. The refinement also asserts `NOT Rst(i_k)` at every clock (HQ7).
    ///
    /// In a claim that observes a memory port, `Env` may not read any bit of a declared data
    /// input (`HW10`: it would narrow the memory contents the claim is about), and a row
    /// stated under any `Env` is not a basis for ISA equivalence
    /// ([`crate::Row::supports_isa_equivalence`]).
    pub fn env<P: Pred>(mut self, id: &str, pred: &'a P) -> Refinement<'a> {
        self.env = Some(Constraint {
            id: id.to_string(),
            sym: Box::new(move |d, io| pred.eval(d, io)),
            conc: Box::new(move |d, io| pred.eval(d, io)),
        });
        self
    }

    /// The reset predicate `Rst` over input bits only (VER18 5.3). Required: the second form
    /// is stated under it, and the refinement asserts its negation at every clock.
    ///
    /// Because its negation is *assumed*, `Rst` is an environment in disguise. In a claim
    /// that observes a memory port it may therefore read **reset inputs only**
    /// ([`Refinement::reset_input`]): any other bit in its cone (a data input, a control
    /// input such as a TEST pin) is `HW10`, in the refine claim and in the second form (see
    /// the module documentation).
    pub fn rst<P: Pred>(mut self, pred: &'a P) -> Refinement<'a> {
        self.rst = Some(Constraint {
            id: "rst".to_string(),
            sym: Box::new(move |d, io| pred.eval(d, io)),
            conc: Box::new(move |d, io| pred.eval(d, io)),
        });
        self
    }

    /// Declare output port `port` a memory port the core drives (address, enable, write
    /// data): obligation (d) is mandatory for it at every clock `1..=c`.
    pub fn observe_memory(mut self, port: &str) -> Refinement<'a> {
        self.ports.push((port.to_string(), PortClass::Memory));
        self
    }

    /// Declare output port `port` an optional observable pin, compared like a memory port.
    pub fn observe(mut self, port: &str) -> Refinement<'a> {
        self.ports.push((port.to_string(), PortClass::Optional));
        self
    }

    /// Declare output port `port` not compared. Every output port must be classified.
    pub fn ignore_output(mut self, port: &str) -> Refinement<'a> {
        self.ports.push((port.to_string(), PortClass::Ignored));
        self
    }

    /// Declare input port `port` a **data input** read from a cut memory (the ROM byte). The
    /// cone of every memory port of the netlist may not contain it (VER18 5.6: otherwise the
    /// free-input cut hides a combinational loop through the memory). A claim that observes
    /// a memory port must declare at least one, and neither its `Rst` nor its `Env` may read
    /// a bit of one: the claim ranges over every value of its data inputs.
    pub fn data_input(mut self, port: &str) -> Refinement<'a> {
        self.data_inputs.push(port.to_string());
        self
    }

    /// Declare input port `port` a **control input**: an input that is neither the cut
    /// memory's data nor a reset pin (a TEST pin, an interrupt line). The claim covers every
    /// value of it: `Rst` may not read it. It is part of the input classification of VER18
    /// 5.6: a claim that observes a memory port must declare every input port of the netlist
    /// exactly once, as [`Refinement::data_input`], [`Refinement::reset_input`] or as this
    /// (`HW10` otherwise: an unclassified port, a port declared both ways or twice, a name
    /// the netlist does not have). The pure clock pin is exempt: it carries no value.
    ///
    /// The control set is not written in the receipt: it is the input ports minus the
    /// `data=` list of the row's `iface`, so it is derivable and the row grammar is
    /// unchanged. A claim that observes **no** memory port is not required to classify its
    /// inputs, but any `control_input` it does declare is still checked (a typo is refused).
    pub fn control_input(mut self, port: &str) -> Refinement<'a> {
        self.control_inputs.push(port.to_string());
        self
    }

    /// Declare input port `port` a **reset input**: a pin the reset predicate `Rst` reads
    /// (`rst`, `rst_n`). The third input class of VER18 5.6. In a claim that observes a memory
    /// port, the cone of `Rst` may contain bits of reset inputs **only** (`HW10` otherwise):
    /// the refinement assumes `NOT Rst` at every clock, so any other pin in `Rst` (the ROM
    /// byte, a TEST pin) would be silently excluded from what the claim covers.
    ///
    /// Unlike the control set, the reset inputs **are** written in the refine row (`reset=`
    /// in its `iface`): the row carries only a digest of `Rst`, and a consumer must be able
    /// to say which pins it accepts as reset
    /// ([`crate::Row::supports_isa_equivalence`] compares the list exactly). The same
    /// declaration rules as [`Refinement::control_input`] apply (one class per port, once,
    /// a name the netlist has).
    pub fn reset_input(mut self, port: &str) -> Refinement<'a> {
        self.reset_inputs.push(port.to_string());
        self
    }

    /// The bound `K`.
    pub fn k(&self) -> u32 {
        self.k
    }

    /// Whether at least one memory port is observed (the label of a refine row, VER18 8.6).
    pub fn observes_memory(&self) -> bool {
        self.ports.iter().any(|(_, c)| *c == PortClass::Memory)
    }
}
