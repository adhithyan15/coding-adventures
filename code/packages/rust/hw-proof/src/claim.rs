//! # A claim: a specification, optional constraints, and the identity they carry
//!
//! A [`Claim`] says *what* is to be shown about a netlist; it does not hold the netlist. The
//! same claim is run against the netlist and against each sabotaged copy of it (section 7:
//! controls use "the same code path"), so the netlist is an argument of the run, not a field.
//!
//! ```text
//!   Claim::comb(id, source, &spec)             VER18 5.1  for all x : M(x) = spec(x)
//!   Claim::step(id, source, &spec)             VER18 5.2  for all s,i with Inv(s), Env(i):
//!                                                         d(s,i) = spec_next  and  o(s,i) = spec_out
//!       .with_env(env_id, &pred)               a predicate over INPUT bits only  (5.4, HW10)
//!       .with_inv(inv_id, reset_id, &pred)     a predicate over STATE bits only; cites its reset
//!       .with_native(f)                        a native-integer second form (7.5)
//!       .with_rst(&pred)                       Rst, so that a citation can be compared (8.8)
//!
//!   Claim::reset(id, source, &rst, &init)      VER18 5.3  first form: Env(i), Rst(i) => d(s,i) = init
//!   Claim::invariant(id, source, &rst)         VER18 5.5  base_j: Rst => P_j(d);  step_j: P(s) => P_j(d)
//!       .with_conjunct(name, &p) | .with_predicate(&p)     the conjunct set P (named, or one unnamed)
//!                                                  (a `PredicateClaim`: these two builders exist
//!                                                   on no other kind of claim)
//!   Claim::bmc(id, source, &rst, n)            VER18 5.5  P holds on the first n states after reset
//! ```
//!
//! ## What the specification sees
//!
//! A [`Spec`] is called with a [`SpecIo`]: one value per **input port** (the clock bit, if the
//! port carries it, reads constant 0: the clock is not a variable) and one value `state` of
//! all flop bits, raw `Q` in flop order. It returns a [`SpecOut`]: one value per **output
//! port** in port order and, for a step claim, `next`, the `|s|`-bit next state. These are the
//! compared *groups*: each output port, then `next-state`.
//!
//! ```text
//!   SpecIo { inputs: [a, b, cin],  state: q }       SpecOut { outputs: [sum, cout], next: Some(q') }
//! ```
//!
//! The same `Spec::eval` runs in both domains (see `domain`): in [`Symbolic`] its values are
//! the *same edges* the netlist reads, so both sides share one set of AIG inputs (VER18 6.1).
//!
//! ## One claim, two forms
//!
//! [`Claim::comb`] and [`Claim::step`] use one generic `eval` for both domains.
//! [`Claim::from_parts`] takes the two forms separately; it exists because VER18 7.5 allows an
//! enumerated claim and a SAT claim to use differently written specifications that are then
//! compared, and so that a test can hand the engine two forms that disagree.

use crate::domain::{Concrete, Lanes, Symbolic};
use bit_blaster::bv::BitVec;

/// What a specification or predicate reads: see the module documentation.
#[derive(Clone, Debug)]
pub struct SpecIo<V> {
    /// One value per input port, in port order (the clock bit reads 0).
    pub inputs: Vec<V>,
    /// All state bits, flop order, LSB first (the raw `Q` of each flop).
    pub state: V,
}

/// What a specification returns: see the module documentation.
#[derive(Clone, Debug)]
pub struct SpecOut<V> {
    /// One value per output port, in port order.
    pub outputs: Vec<V>,
    /// The next state (a step claim), `|s|` bits wide.
    pub next: Option<V>,
}

/// A specification written once against [`crate::BvDomain`].
pub trait Spec {
    /// Evaluate the specification in domain `d` on `io`.
    fn eval<D: crate::BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V>;
}

/// A predicate (an environment or an invariant) written once against [`crate::BvDomain`].
/// It returns a 1-bit value that is 1 where the predicate holds.
pub trait Pred {
    /// Evaluate the predicate in domain `d` on `io`.
    fn eval<D: crate::BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V;
}

/// Which claim kind (VER18 section 2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `comb-equiv` (5.1): a purely combinational module.
    Comb,
    /// `step-equiv` (5.2): one clock of a sequential module.
    Step,
    /// `reset` (5.3, first form): from any state, one reset clock reaches `init`.
    Reset,
    /// The second form of `reset` (5.3: from any state with `Rst`, one clock reaches
    /// `Boundary`, `Inv` and `Init_A(abs)`). It is built from a [`crate::Refinement`] (the same
    /// edges as the `refine` claim that cites it); one built without one is refused (`HW10`).
    ResetSecondForm,
    /// `invariant` (5.5): a conjunct set proved 1-inductive (a base row and a step row per
    /// conjunct).
    Invariant,
    /// `bmc(N)` (5.5): the conjunction holds on the first `N` states after the reset image;
    /// the rung is `bounded(N)`.
    Bmc,
    /// `refine` (5.6): the variable-cycle refinement of a specification machine, with a bound
    /// `K`. One row. It cites an `invariant` claim and a `ResetSecondForm` claim.
    Refine,
}

impl Kind {
    /// Whether the kind is a transition-system claim (reset, invariant, bmc): it is not
    /// stated by a [`Spec`] but by predicates over the cut's next-state edges.
    pub fn is_transition(self) -> bool {
        matches!(
            self,
            Kind::Reset | Kind::ResetSecondForm | Kind::Invariant | Kind::Bmc | Kind::Refine
        )
    }
}

/// The native-integer form of a specification: ports as `u64` values (at most 64 bits each).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeIo {
    /// One value per input port, bit 0 of the value = bit 0 of the port.
    pub inputs: Vec<u64>,
    /// The state, flop 0 in bit 0.
    pub state: u64,
}

/// What the native form returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeOut {
    /// One value per output port.
    pub outputs: Vec<u64>,
    /// The next state (step claims).
    pub next: u64,
}

pub(crate) type SymSpec<'a> = Box<dyn Fn(&mut Symbolic, &SpecIo<BitVec>) -> SpecOut<BitVec> + 'a>;
pub(crate) type ConcSpec<'a> = Box<dyn Fn(&mut Concrete, &SpecIo<Lanes>) -> SpecOut<Lanes> + 'a>;
pub(crate) type SymPred<'a> = Box<dyn Fn(&mut Symbolic, &SpecIo<BitVec>) -> BitVec + 'a>;
pub(crate) type ConcPred<'a> = Box<dyn Fn(&mut Concrete, &SpecIo<Lanes>) -> Lanes + 'a>;
pub(crate) type NativeFn<'a> = Box<dyn Fn(&NativeIo) -> NativeOut + 'a>;

/// A constraint with its identity (the id printed in a receipt).
pub(crate) struct Constraint<'a> {
    pub id: String,
    pub sym: SymPred<'a>,
    pub conc: ConcPred<'a>,
}

/// A claim. See the module documentation.
pub struct Claim<'a> {
    pub(crate) id: String,
    pub(crate) kind: Kind,
    pub(crate) spec_source: Vec<u8>,
    pub(crate) sym: SymSpec<'a>,
    pub(crate) conc: ConcSpec<'a>,
    pub(crate) env: Option<Constraint<'a>>,
    /// The conjunct set of an invariant: the claim's own (an `invariant` or `bmc` claim) or
    /// the one a step claim is stated under (`with_inv`, `with_inv_conjunct`). Its
    /// conjunction is `Inv`.
    pub(crate) invs: Vec<Constraint<'a>>,
    /// The id of the cited `invariant` claim (a step claim under `Inv`).
    pub(crate) inv_id: Option<String>,
    /// The reset predicate `Rst`: the claim's own (`reset`, `invariant`, `bmc`), or the one a
    /// citing claim states so its `rst` digest can be compared with the cited rows'.
    pub(crate) rst: Option<Constraint<'a>>,
    pub(crate) reset: Option<String>,
    /// `reset`: the intended initial value of every state bit, flop order.
    pub(crate) init: Vec<bool>,
    /// `reset`: the declared don't-care state bits (must be empty in this slice).
    pub(crate) dont_care: Vec<usize>,
    /// `bmc`: the depth `N`.
    pub(crate) bound: u32,
    /// Names of the conjuncts of an invariant (`None`: the single unnamed predicate).
    pub(crate) conj_names: Vec<Option<String>>,
    pub(crate) native: Option<NativeFn<'a>>,
    /// Whether any form was written separately for the two domains (`from_parts`,
    /// `with_env_parts`): the two forms are then only known to agree where something compares
    /// them, which is enumeration.
    pub(crate) separate_forms: bool,
    /// `refine` and the second form of `reset`: the refinement they are about (VER18 5.6).
    pub(crate) refinement: Option<&'a crate::Refinement<'a>>,
    /// The brick this claim belongs to (ING05 2.2): every row it emits carries the tag.
    pub(crate) brick: Option<crate::brick::BrickTag>,
}

impl<'a> Claim<'a> {
    fn new(kind: Kind, id: &str, source: &str, sym: SymSpec<'a>, conc: ConcSpec<'a>) -> Claim<'a> {
        Claim {
            id: id.to_string(),
            kind,
            spec_source: source.as_bytes().to_vec(),
            sym,
            conc,
            env: None,
            invs: Vec::new(),
            inv_id: None,
            rst: None,
            reset: None,
            init: Vec::new(),
            dont_care: Vec::new(),
            bound: 0,
            conj_names: Vec::new(),
            native: None,
            separate_forms: false,
            refinement: None,
            brick: None,
        }
    }

    /// The shell of a transition-system claim: the specification closures are never run (the
    /// kind is dispatched before any miter is built), so they return nothing.
    fn transition(kind: Kind, id: &str, source: &str) -> Claim<'a> {
        Claim::new(
            kind,
            id,
            source,
            Box::new(|_, _| SpecOut {
                outputs: Vec::new(),
                next: None,
            }),
            Box::new(|_, _| SpecOut {
                outputs: Vec::new(),
                next: None,
            }),
        )
    }

    /// A `reset` claim, first form (VER18 5.3): for all `s, i` with `Rst(i)` (and `Env(i)`),
    /// every next-state bit `d(s,i)` equals `init`, the intended initial value of the
    /// corresponding flop (flop order, one `bool` per state bit). `rst` is a predicate over
    /// input bits only (`HW10` if its cone reads a state bit). The row id is the claim id.
    ///
    /// The don't-care set `D` is empty here; see [`Claim::with_dont_care`].
    pub fn reset<P: Pred>(id: &str, source: &str, rst: &'a P, init: &[bool]) -> Claim<'a> {
        let mut c = Claim::transition(Kind::Reset, id, source);
        c.rst = Some(Constraint {
            id: format!("{id}/rst"),
            sym: Box::new(move |d, io| rst.eval(d, io)),
            conc: Box::new(move |d, io| rst.eval(d, io)),
        });
        c.init = init.to_vec();
        c
    }

    /// Declare state bits as don't-care (`D`, VER18 5.3). A non-empty `D` must be justified
    /// by a `refine` claim that quantifies over those bits, and that claim does not exist
    /// yet, so `prove` refuses a reset claim with a non-empty `D` (`HW10`).
    pub fn with_dont_care(mut self, bits: &[usize]) -> Claim<'a> {
        self.dont_care = bits.to_vec();
        self
    }

    /// A second-form reset claim **with no refinement attached**: the shell. It cannot be
    /// proved (`HW10`: the second form is stated over the `Boundary`, `Inv`, `abs` and `Rst`
    /// of a refinement) and exists so a job list can name the kind. Use
    /// [`Claim::reset_second_form_of`].
    pub fn reset_second_form(id: &str, source: &str) -> Claim<'a> {
        Claim::transition(Kind::ResetSecondForm, id, source)
    }

    /// The second form of the reset claim (VER18 5.3): for all `s, i` with `Env(i)` and
    /// `Rst(i)`, the next state satisfies `Boundary and Inv and Init_A(abs)`. It is built from
    /// the same [`crate::Refinement`] as the [`Claim::refine`] claim that cites it, so the two
    /// are about the same edges. One row, id = the claim id.
    pub fn reset_second_form_of(id: &str, r: &'a crate::Refinement<'a>) -> Claim<'a> {
        let mut c = Claim::transition(Kind::ResetSecondForm, id, &r.source);
        c.refinement = Some(r);
        c
    }

    /// A `refine` claim (VER18 5.6): the netlist, clocked, implements the machine of `r`. It
    /// cites the `invariant` claim `inv_id` that proves `Inv` and the second-form `reset`
    /// claim `reset_id` (built with [`Claim::reset_second_form_of`] from the same `r`); both
    /// must be in the job list and be emitted in the same run, with equal `iface` parts
    /// (VER18 8.8). One row, id = the claim id.
    pub fn refine(
        id: &str,
        r: &'a crate::Refinement<'a>,
        inv_id: &str,
        reset_id: &str,
    ) -> Claim<'a> {
        let mut c = Claim::transition(Kind::Refine, id, &r.source);
        c.refinement = Some(r);
        c.inv_id = Some(inv_id.to_string());
        c.reset = Some(reset_id.to_string());
        c
    }

    /// A `refine` claim over a system with no reset pin (VER04y 6.1, 7.2): it cites no other
    /// claim. The driver proves two rows, `<id>/init` and `<id>/refine`, the second citing the
    /// first. Run it with [`crate::prove_system`]; over a netlist it is refused (`HW10`: a
    /// netlist claim cites its invariant and its second-form reset).
    pub fn refine_of_system(id: &str, r: &'a crate::Refinement<'a>) -> Claim<'a> {
        let mut c = Claim::transition(Kind::Refine, id, &r.source);
        c.refinement = Some(r);
        c
    }

    /// An `invariant` claim (VER18 5.5, 1-induction). Add its conjuncts with
    /// [`PredicateClaim::with_conjunct`] (at least one). `rst` is the reset predicate of the
    /// base case (over input bits only). Every conjunct `P_j` gets a `base_j` row and a
    /// `step_j` row; every step row uses the whole conjunction as its premise.
    ///
    /// The result is a [`PredicateClaim`], not a [`Claim`]: the conjunct builders exist only
    /// on that type, so a `comb`, `step` or `reset` claim cannot be handed a conjunct.
    pub fn invariant<P: Pred>(id: &str, source: &str, rst: &'a P) -> PredicateClaim<'a> {
        let mut c = Claim::transition(Kind::Invariant, id, source);
        c.rst = Some(Constraint {
            id: format!("{id}/rst"),
            sym: Box::new(move |d, io| rst.eval(d, io)),
            conc: Box::new(move |d, io| rst.eval(d, io)),
        });
        PredicateClaim(c)
    }

    /// A `bmc(N)` claim (VER18 5.5): the conjunction of the conjuncts holds on the `n`
    /// states `s_0 .. s_{n-1}` after the reset image, for every start state and every input
    /// sequence (reset input free after the first clock). Rung `bounded(n)` at best.
    pub fn bmc<P: Pred>(id: &str, source: &str, rst: &'a P, n: u32) -> PredicateClaim<'a> {
        let mut c = Claim::invariant(id, source, rst);
        c.0.kind = Kind::Bmc;
        c.0.bound = n;
        c
    }

    /// State the reset predicate `Rst` of a citing claim (a step or comb claim built
    /// `with_inv`). It is not used in the claim's own miter; its structural digest is the
    /// `rst` part of the row's `iface`, which `gen` compares with the cited rows' (VER18
    /// 8.8). Over input bits only (`HW10` otherwise).
    pub fn with_rst<P: Pred>(mut self, pred: &'a P) -> Claim<'a> {
        self.rst = Some(Constraint {
            id: format!("{}/rst", self.id),
            sym: Box::new(move |d, io| pred.eval(d, io)),
            conc: Box::new(move |d, io| pred.eval(d, io)),
        });
        self
    }

    /// A `comb-equiv` claim. `source` is the text of the specification model (typically
    /// `include_str!` of its file): its SHA-256 is the receipt's `spec` field, so editing the
    /// model regenerates the row.
    pub fn comb<S: Spec>(id: &str, source: &str, spec: &'a S) -> Claim<'a> {
        Claim::new(
            Kind::Comb,
            id,
            source,
            Box::new(move |d, io| spec.eval(d, io)),
            Box::new(move |d, io| spec.eval(d, io)),
        )
    }

    /// A `step-equiv` claim over one clock.
    pub fn step<S: Spec>(id: &str, source: &str, spec: &'a S) -> Claim<'a> {
        Claim::new(
            Kind::Step,
            id,
            source,
            Box::new(move |d, io| spec.eval(d, io)),
            Box::new(move |d, io| spec.eval(d, io)),
        )
    }

    /// A claim whose symbolic and concrete forms are written separately (VER18 7.5).
    ///
    /// The two forms must mean the same thing, and nothing proves that they do except
    /// enumeration, which compares the concrete form with the netlist on every input pattern
    /// (and with `with_native`, the native form too). So `prove` **refuses** such a claim
    /// (`HW10`) when the block has more AIG input bits than `Limits::enum_bits`, or would cost
    /// more than `limits::MAX_ENUM_WORK` to enumerate: above that,
    /// the forms would only be touched at replay points, and a symbolic form that differs from
    /// the concrete one could earn a `checked` row.
    pub fn from_parts(
        kind: Kind,
        id: &str,
        source: &str,
        sym: impl Fn(&mut Symbolic, &SpecIo<BitVec>) -> SpecOut<BitVec> + 'a,
        conc: impl Fn(&mut Concrete, &SpecIo<Lanes>) -> SpecOut<Lanes> + 'a,
    ) -> Claim<'a> {
        let mut c = Claim::new(kind, id, source, Box::new(sym), Box::new(conc));
        c.separate_forms = true;
        c
    }

    /// Constrain the inputs with an environment predicate `env` (VER18 5.4). Its cone must
    /// contain no state bit (`HW10`). Its id is printed in the receipt's `env` field.
    pub fn with_env<P: Pred>(mut self, id: &str, pred: &'a P) -> Claim<'a> {
        self.env = Some(Constraint {
            id: id.to_string(),
            sym: Box::new(move |d, io| pred.eval(d, io)),
            conc: Box::new(move |d, io| pred.eval(d, io)),
        });
        self
    }

    /// Like [`Claim::with_env`], with the symbolic and concrete forms written separately
    /// (VER18 7.5). The two must mean the same thing; the engine replays every model on the
    /// concrete form to catch a pair that does not.
    pub fn with_env_parts(
        mut self,
        id: &str,
        sym: impl Fn(&mut Symbolic, &SpecIo<BitVec>) -> BitVec + 'a,
        conc: impl Fn(&mut Concrete, &SpecIo<Lanes>) -> Lanes + 'a,
    ) -> Claim<'a> {
        self.env = Some(Constraint {
            id: id.to_string(),
            sym: Box::new(sym),
            conc: Box::new(conc),
        });
        self.separate_forms = true;
        self
    }

    /// Constrain the state with an invariant `inv` (VER18 5.2). Its cone must contain no input
    /// bit (`HW10`). The claim cites the `invariant` claim `id` that establishes it and the
    /// `reset` claim `reset_id` (VER18 8.2: `reset` is required on a step claim that cites an
    /// `Inv`). `pred` is the first (or only) conjunct of the invariant; add the others with
    /// [`Claim::with_inv_conjunct`]. The citation is honoured only by `gen` (VER18 8.8): see
    /// [`crate::gen`].
    pub fn with_inv<P: Pred>(mut self, id: &str, reset_id: &str, pred: &'a P) -> Claim<'a> {
        self.invs.clear();
        self.invs.push(Constraint {
            id: id.to_string(),
            sym: Box::new(move |d, io| pred.eval(d, io)),
            conc: Box::new(move |d, io| pred.eval(d, io)),
        });
        self.inv_id = Some(id.to_string());
        self.reset = Some(reset_id.to_string());
        self
    }

    /// Add another conjunct to the invariant a claim is stated under: `Inv` is the
    /// conjunction of every conjunct, and the digest of the conjunct set is what `gen`
    /// compares with the cited `invariant` claim's. Ignored by a claim that has no
    /// [`Claim::with_inv`].
    pub fn with_inv_conjunct<P: Pred>(mut self, pred: &'a P) -> Claim<'a> {
        if self.inv_id.is_some() {
            let n = self.invs.len();
            self.invs.push(Constraint {
                id: format!("{}#{n}", self.inv_id.as_deref().unwrap_or("")),
                sym: Box::new(move |d, io| pred.eval(d, io)),
                conc: Box::new(move |d, io| pred.eval(d, io)),
            });
        }
        self
    }

    /// Add a native-integer form of the specification. Enumeration then also compares it,
    /// lane by lane, with the concrete form of the specification, and disagreement is `HW08`.
    pub fn with_native(mut self, f: impl Fn(&NativeIo) -> NativeOut + 'a) -> Claim<'a> {
        self.native = Some(Box::new(f));
        self
    }

    /// Mark the claim as part of a **brick claim** (ING05 2.2): the receipt must then be of the
    /// chip token `brick`, the claim id must be `gate/brick/<name>/<slug>` or extend it with
    /// `/...`, and every row the claim emits carries the brick trailer
    /// (`brick <name> v<N> params <p> contract <sha256|->`).
    pub fn with_brick(mut self, tag: crate::brick::BrickTag) -> Claim<'a> {
        self.brick = Some(tag);
        self
    }

    /// Replace the single caller-supplied specification string by a **list of model files**
    /// (ING05 2.7): the row's `spec` digest is then the SHA-256 of
    /// [`spec_source_of_files`](crate::brick::spec_source_of_files), which sorts the files by
    /// name and frames each with its name and length. `Claim::comb(id, source, ..)` keeps hashing
    /// its string, so every receipt written before this method existed is unchanged.
    pub fn with_model_files(
        mut self,
        files: &[(&str, &[u8])],
    ) -> Result<Claim<'a>, crate::brick::BrickError> {
        self.spec_source = crate::brick::spec_source_of_files(files)?;
        Ok(self)
    }

    /// The claim id (`gate/<chip>/...`); rows add `/miter` or `/exhaustive`.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The claim kind.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Whether the claim has two forms that only enumeration compares: separately written
    /// forms, or a native form.
    pub(crate) fn needs_enumeration(&self) -> bool {
        self.separate_forms || self.native.is_some()
    }

    /// Whether a native-integer form of the specification was supplied (VER18 7.5).
    pub fn has_native(&self) -> bool {
        self.native.is_some()
    }

    /// Whether any constraint (environment or invariant) is present.
    pub fn has_constraints(&self) -> bool {
        self.env.is_some() || !self.invs.is_empty()
    }
}

/// An `invariant` or `bmc` claim under construction: a [`Claim`] whose predicate set `P` can
/// still grow.
///
/// ## Why this is a type of its own
///
/// The conjuncts of an invariant and the `Inv` a step claim is stated under live in the same
/// place inside a claim, because the miter treats both the same way: it assumes them. What
/// differs is what the receipt must then say. A step claim under an `Inv` *cites* the
/// `invariant` claim that proves it (VER18 8.8), and [`Claim::with_inv`] records that
/// citation. A conjunct added to a step claim by any other route would be an assumption with
/// no citation: a narrower claim printed as an unconditional one.
///
/// So the only builders that add a conjunct without a citation are here, and the only way to
/// get a `PredicateClaim` is [`Claim::invariant`] or [`Claim::bmc`]:
///
/// ```text
///   Claim::invariant(..) | Claim::bmc(..)  ->  PredicateClaim   .with_conjunct / .with_predicate / .with_env
///   Claim::comb(..) | step(..) | reset(..) ->  Claim            .with_inv (cites) / .with_env / ...
/// ```
///
/// A `PredicateClaim` reads as a `&Claim` (it dereferences to one) and converts into a
/// `Claim` with `into()`. A step claim cannot be given a conjunct:
///
/// ```compile_fail
/// use hw_proof::{BvDomain, Claim, Pred, Spec, SpecIo, SpecOut};
/// struct P;
/// impl Pred for P {
///     fn eval<D: BvDomain>(&self, d: &mut D, _io: &SpecIo<D::V>) -> D::V { d.constant(1, 1) }
/// }
/// struct S;
/// impl Spec for S {
///     fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
///         SpecOut { outputs: vec![], next: Some(io.state.clone()) }
///     }
/// }
/// let _ = Claim::step("gate/c/x", "src", &S).with_predicate(&P);
/// ```
pub struct PredicateClaim<'a>(pub(crate) Claim<'a>);

impl<'a> PredicateClaim<'a> {
    /// Add a conjunct `P_j(s)` (a predicate over state bits only: `HW10` if it reads an
    /// input). `name` is part of the row ids (`<id>/<name>/base`, `<id>/<name>/step`).
    pub fn with_conjunct<P: Pred>(mut self, name: &str, pred: &'a P) -> PredicateClaim<'a> {
        let c = &mut self.0;
        c.invs.push(Constraint {
            id: format!("{}/{name}", c.id),
            sym: Box::new(move |d, io| pred.eval(d, io)),
            conc: Box::new(move |d, io| pred.eval(d, io)),
        });
        c.conj_names.push(Some(name.to_string()));
        self
    }

    /// A single, unnamed predicate: the rows are `<id>/base` and `<id>/step`.
    pub fn with_predicate<P: Pred>(mut self, pred: &'a P) -> PredicateClaim<'a> {
        let c = &mut self.0;
        c.invs.push(Constraint {
            id: format!("{}/p", c.id),
            sym: Box::new(move |d, io| pred.eval(d, io)),
            conc: Box::new(move |d, io| pred.eval(d, io)),
        });
        c.conj_names.push(None);
        self
    }

    /// Constrain the inputs with an environment predicate: see [`Claim::with_env`].
    pub fn with_env<P: Pred>(self, id: &str, pred: &'a P) -> PredicateClaim<'a> {
        PredicateClaim(self.0.with_env(id, pred))
    }

    /// See [`Claim::with_env_parts`].
    pub fn with_env_parts(
        self,
        id: &str,
        sym: impl Fn(&mut Symbolic, &SpecIo<BitVec>) -> BitVec + 'a,
        conc: impl Fn(&mut Concrete, &SpecIo<Lanes>) -> Lanes + 'a,
    ) -> PredicateClaim<'a> {
        PredicateClaim(self.0.with_env_parts(id, sym, conc))
    }
}

impl<'a> std::ops::Deref for PredicateClaim<'a> {
    type Target = Claim<'a>;
    fn deref(&self) -> &Claim<'a> {
        &self.0
    }
}

impl<'a> From<PredicateClaim<'a>> for Claim<'a> {
    fn from(c: PredicateClaim<'a>) -> Claim<'a> {
        c.0
    }
}
