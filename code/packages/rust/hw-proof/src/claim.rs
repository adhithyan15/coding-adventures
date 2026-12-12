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
    pub(crate) inv: Option<Constraint<'a>>,
    pub(crate) reset: Option<String>,
    pub(crate) native: Option<NativeFn<'a>>,
    /// Whether any form was written separately for the two domains (`from_parts`,
    /// `with_env_parts`): the two forms are then only known to agree where something compares
    /// them, which is enumeration.
    pub(crate) separate_forms: bool,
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
            inv: None,
            reset: None,
            native: None,
            separate_forms: false,
        }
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
    /// `Inv`).
    pub fn with_inv<P: Pred>(mut self, id: &str, reset_id: &str, pred: &'a P) -> Claim<'a> {
        self.inv = Some(Constraint {
            id: id.to_string(),
            sym: Box::new(move |d, io| pred.eval(d, io)),
            conc: Box::new(move |d, io| pred.eval(d, io)),
        });
        self.reset = Some(reset_id.to_string());
        self
    }

    /// Add a native-integer form of the specification. Enumeration then also compares it,
    /// lane by lane, with the concrete form of the specification, and disagreement is `HW08`.
    pub fn with_native(mut self, f: impl Fn(&NativeIo) -> NativeOut + 'a) -> Claim<'a> {
        self.native = Some(Box::new(f));
        self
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
        self.env.is_some() || self.inv.is_some()
    }
}
