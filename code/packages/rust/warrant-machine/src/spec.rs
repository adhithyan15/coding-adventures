//! # The specification machine, as hw-proof sees it
//!
//! hw-proof's [`Machine`] is generic over [`BvDomain`], so each of its methods lowers one
//! model of the document into whichever domain the driver asks for. The fields of the
//! abstract state are the leaves of the specification machine's state, named
//! `f<index>_<path>` (every `.` of the path an `_`, VER04y 3.6).
//!
//! ```text
//!   step_A(a, e)      <-  spec `step`        a: spec state leaves, e: spec input leaves
//!   Init_A(a), A.inv  <-  spec `init`, `inv`
//!   done_k(a, i1..ik) <-  `done k`           (default `true`, one-clock claim only)
//!   ext_k(i1..ik)     <-  `ext k`            (default the identity, one-clock claim only)
//!   obs_k(a, i1..)    <-  `obs k`            (the implementation's `out`, leaf by leaf)
//! ```

use crate::domain::lower_in;
use crate::prepare::Prepared;
use coding_adventures_warrant_grammar::checker::FlatLeaf;
use hw_proof::{BvDomain, FieldDef, Machine, SpecIo};
use warrant_bitblast::LowerLimits;

/// The identifier of leaf `j` of a layout (VER04y 3.6): `<prefix><j>_<path>`.
pub fn leaf_id(prefix: &str, j: usize, leaf: &FlatLeaf) -> String {
    format!("{prefix}{j}_{}", leaf.path.replace('.', "_"))
}

/// The specification machine of a prepared claim.
pub struct SpecMachine<'p, 'a, 'f> {
    /// The claim.
    pub p: &'p Prepared<'a, 'f>,
    /// The lowering budgets.
    pub lowering: LowerLimits,
}

impl SpecMachine<'_, '_, '_> {
    fn lower<D: BvDomain>(
        &self,
        d: &mut D,
        model: &str,
        args: Vec<D::V>,
    ) -> Result<Vec<D::V>, String> {
        lower_in(d, self.p.file, self.p.checked, model, &args, self.lowering)
            .map_err(|e| e.to_string())
    }

    /// The input leaves of clocks `1..=clocks`, one after another.
    fn gather<V: Clone>(ins: &[SpecIo<V>], clocks: usize) -> Result<Vec<V>, String> {
        Ok(ins
            .get(..clocks)
            .ok_or_else(|| "too few clocks".to_string())?
            .iter()
            .flat_map(|io| io.inputs.iter().cloned())
            .collect())
    }

    fn state_and<V: Clone>(a: &[V], ins: &[SpecIo<V>], clocks: usize) -> Result<Vec<V>, String> {
        let mut args = a.to_vec();
        args.extend(Self::gather(ins, clocks)?);
        Ok(args)
    }

    fn model_of(map: &std::collections::BTreeMap<u32, String>, k: usize) -> Option<&str> {
        u32::try_from(k)
            .ok()
            .and_then(|k| map.get(&k))
            .map(String::as_str)
    }

    fn one<V: Clone>(out: &[V]) -> Result<V, String> {
        out.first()
            .cloned()
            .ok_or_else(|| "a predicate has no result".to_string())
    }
}

impl Machine for SpecMachine<'_, '_, '_> {
    fn fields(&self) -> Vec<FieldDef> {
        self.p
            .spec_m
            .state_layout
            .iter()
            .enumerate()
            .map(|(j, l)| FieldDef::new(&leaf_id("f", j, l), l.width as usize))
            .collect()
    }

    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        let mut args = a.to_vec();
        args.extend_from_slice(e);
        self.lower(d, &self.p.spec_m.step, args)
    }

    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        Self::one(&self.lower(d, &self.p.spec_m.init, a.to_vec())?)
    }

    fn ext<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        match Self::model_of(&self.p.claim.ext, k) {
            Some(m) => {
                let args = Self::gather(ins, k)?;
                self.lower(d, m, args)
            }
            // The identity on the one clock's inputs (the checker allows the row to be left
            // out only there).
            None => Self::gather(ins, k),
        }
    }

    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        match Self::model_of(&self.p.claim.done, k) {
            Some(m) => {
                let args = Self::state_and(a, ins, k)?;
                Self::one(&self.lower(d, m, args)?)
            }
            None => Ok(d.constant(1, 1)),
        }
    }

    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        match Self::model_of(&self.p.claim.obs, k) {
            Some(m) => {
                let args = Self::state_and(a, ins, k.saturating_sub(1))?;
                self.lower(d, m, args)
            }
            None => Ok(Vec::new()),
        }
    }

    fn has_inv(&self) -> bool {
        self.p.spec_m.inv.is_some()
    }

    fn inv<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        match &self.p.spec_m.inv {
            Some(m) => Self::one(&self.lower(d, m, a.to_vec())?),
            None => Ok(d.constant(1, 1)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::DischargeLimits;
    use crate::load::with_document;
    use crate::prepare::with_prepared;
    use hw_proof::Concrete;

    /// A one-clock claim with every defaulted row left out, and no invariant anywhere.
    const DOC: &str = r#"warrant d v1 profile machine
  record C(n: Bits<2>)
  record E(en: Bool)

  model up(s: C, e: E) -> C = if e.en then C(s.n + bits<2>(1)) else s
  model init(s: C) -> Bool = s.n == bits<2>(0)
  model wire(s: C) -> C = C(s.n)

  machine Spec:
    state C
    inputs E
    init init
    step up

  machine Impl:
    state C
    inputs E
    init init
    step up

  refines same:
    impl Impl
    spec Spec
    abs wire
    steps 1
"#;

    /// The defaults of VER04y 5.4, and every way a call can be refused.
    #[test]
    fn left_out_rows_take_their_defaults_and_bad_calls_are_errors() {
        let limits = DischargeLimits::default();
        with_document(DOC.as_bytes(), |file, checked| {
            with_prepared(file, checked, "same", &limits, |p| {
                let m = SpecMachine {
                    p,
                    lowering: limits.blast.lowering(),
                };
                let mut d = Concrete::new();
                let one = d.constant(1, 1);
                let a = d.constant(2, 3);
                let io = SpecIo {
                    inputs: vec![one.clone()],
                    state: a.clone(),
                };
                let ins = std::slice::from_ref(&io);
                let a = std::slice::from_ref(&a);
                assert_eq!(m.ext(&mut d, 1, ins).unwrap(), std::slice::from_ref(&one));
                assert_eq!(m.done(&mut d, 1, a, ins).unwrap(), one);
                assert!(m.obs(&mut d, 1, a, ins).unwrap().is_empty());
                assert!(!m.has_inv());
                assert_eq!(m.inv(&mut d, a).unwrap(), one);
                assert_eq!(m.fields()[0].name, "f0_n");
                // Fewer clocks than asked for; the wrong number of values; no result.
                assert!(m.ext(&mut d, 2, ins).unwrap_err().contains("too few"));
                assert!(m.step(&mut d, a, &[]).is_err());
                assert!(m.init(&mut d, &[]).is_err());
                assert!(SpecMachine::one::<bool>(&[]).is_err());
                Ok(())
            })
        })
        .unwrap()
        .unwrap();
    }
}
