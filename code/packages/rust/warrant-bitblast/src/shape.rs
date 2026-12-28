//! # Aggregate shapes and the flatten layout (VER04y 3.2, 3.6)
//!
//! The bit-blaster speaks bit vectors.  A record or a tuple is not one: it is one
//! vector **per leaf**, plus a structure that remembers where each leaf is.  This
//! module holds that structure (the *shape* of a type), and the one rule that
//! orders the leaves.
//!
//! ## The rule: declaration order, depth first, first field lowest
//!
//! ```text
//!   record Pc(page: Bits<4>, off: Bits<8>)
//!   record St(pc: Pc, acc: Bits<4>, cy: Bool)
//!
//!   leaf      canonical path   width   flat bits (LSB first)
//!   0         pc.page            4       0..3
//!   1         pc.off             8       4..11
//!   2         acc                4       12..15
//!   3         cy                 1       16
//! ```
//!
//! so the flat vector is `concat(cy, acc, pc.off, pc.page)`: the FIRST field
//! occupies the LOWEST bits.  A tuple's components are keyed `0`, `1`, ... so a
//! tuple of tuples has leaves `0.0`, `0.1`, `1`.  A canonical path is rooted at the
//! type: it has no parameter prefix.  A **port** adds one: `s.pc.off`.
//!
//! ## Why the shapes are shared and bounded
//!
//! Types form a DAG.  A record of 32 fields, each a record of 32 fields, four
//! levels down, names `32^4` leaves without being large in source.  So a shape is
//! built once per record name (memoised), shared by `Rc`, and refused the moment
//! it passes [`MAX_DEPTH`] levels or [`MAX_LEAF_BITS`] leaf bits, **before** any
//! layout or circuit is built.  Every refusal is `W0812`: in the hardware profile a
//! type that is not flat-able is legal, the blaster just cannot lower it (VER04y
//! 3.2).  The checker reports `W0817` for the same types in the positions a
//! `machine` uses.
//!
//! ## Truth table: when are two shapes the same type?
//!
//! ```text
//!   left            right           same?
//!   Bool            Bool            yes
//!   Bits<4>         Bits<5>         no
//!   Bool            Bits<1>         no    (a Bool is not a one-bit vector)
//!   record A        record A        yes   (records are nominal: the name decides)
//!   record A        record B        no    even with identical fields
//!   (Bits<4>, Bool) (Bits<4>, Bool) yes   (tuples are structural)
//! ```

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use coding_adventures_warrant_grammar::bits::MAX_BITS_WIDTH;
use coding_adventures_warrant_grammar::checker::Type;
use coding_adventures_warrant_grammar::parser::{Declaration, RecordDecl, TypeExpr, WarrantFile};

/// Deepest nesting of a flat-able type (`Bool` and `Bits` are depth 0).
pub(crate) const MAX_DEPTH: u32 = 4;
/// Most leaf bits of any value: `hw_proof`'s largest state (VER04y 9).
pub(crate) const MAX_LEAF_BITS: u32 = 1024;
/// Longest canonical leaf path, in bytes (VER04y 3.6).
pub(crate) const MAX_PATH_BYTES: usize = 256;

/// The type of a lowered value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ty {
    Bool,
    Bits(u32),
    Agg(Rc<Aggregate>),
}

/// A record (`name` is `Some`) or a tuple (`None`, keys `0`, `1`, ...).
#[derive(Debug)]
pub(crate) struct Aggregate {
    pub(crate) name: Option<String>,
    pub(crate) fields: Vec<(String, Ty)>,
    /// Leaf bits, at most [`MAX_LEAF_BITS`].
    pub(crate) bits: u32,
    /// Number of leaves, at most `bits` (every leaf has at least one bit).
    leaf_count: u32,
    /// `1 + max` of the field depths, at most [`MAX_DEPTH`].
    depth: u32,
}

impl PartialEq for Aggregate {
    fn eq(&self, other: &Self) -> bool {
        match (&self.name, &other.name) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.fields == other.fields,
            _ => false,
        }
    }
}

impl Eq for Aggregate {}

impl Ty {
    /// The leaf bits of a value of this type.
    pub(crate) fn width(&self) -> u32 {
        match self {
            Ty::Bool => 1,
            Ty::Bits(n) => *n,
            Ty::Agg(a) => a.bits,
        }
    }

    /// How many leaves a value of this type has, known without building their
    /// paths: what an argument count is compared with before anything is named.
    pub(crate) fn leaf_count(&self) -> u32 {
        match self {
            Ty::Agg(a) => a.leaf_count,
            _ => 1,
        }
    }

    fn depth(&self) -> u32 {
        match self {
            Ty::Agg(a) => a.depth,
            _ => 0,
        }
    }

    /// The name of the type, for a diagnostic.  Bounded: a tuple does not spell its
    /// components out.
    pub(crate) fn name(&self) -> String {
        match self {
            Ty::Bool => "Bool".to_string(),
            Ty::Bits(n) => format!("Bits<{n}>"),
            Ty::Agg(a) => match &a.name {
                Some(n) => n.clone(),
                None => format!("a {}-tuple", a.fields.len()),
            },
        }
    }

    /// An aggregate of `fields`, or why it is not a hardware value.
    pub(crate) fn aggregate(name: Option<&str>, fields: Vec<(String, Ty)>) -> Result<Ty, String> {
        let arity = if name.is_some() { 1..=32 } else { 2..=8 };
        if !arity.contains(&fields.len()) {
            return Err(format!("an aggregate of {} components", fields.len()));
        }
        let depth = 1 + fields.iter().map(|(_, t)| t.depth()).max().unwrap_or(0);
        if depth > MAX_DEPTH {
            return Err(format!("nesting deeper than {MAX_DEPTH} levels"));
        }
        let bits = fields
            .iter()
            .fold(0u32, |sum, (_, t)| sum.saturating_add(t.width()));
        if bits > MAX_LEAF_BITS {
            return Err(format!("more than {MAX_LEAF_BITS} leaf bits"));
        }
        // no overflow: each leaf is at least one bit, and the bits fit
        let leaf_count = fields.iter().map(|(_, t)| t.leaf_count()).sum();
        Ok(Ty::Agg(Rc::new(Aggregate {
            name: name.map(str::to_string),
            fields,
            bits,
            leaf_count,
            depth,
        })))
    }

    /// The leaves of this type in layout order, as `(canonical path, width)`.  A
    /// scalar has one leaf with the empty path.  `Err` if a path is over
    /// [`MAX_PATH_BYTES`].
    pub(crate) fn leaves(&self) -> Result<Vec<(String, u32)>, String> {
        let mut out = Vec::new();
        self.walk(&mut String::new(), &mut out)?;
        Ok(out)
    }

    // At most MAX_DEPTH levels of recursion and MAX_LEAF_BITS leaves: `aggregate`
    // is the only way to build a `Ty::Agg`.
    fn walk(&self, path: &mut String, out: &mut Vec<(String, u32)>) -> Result<(), String> {
        let Ty::Agg(a) = self else {
            if path.len() > MAX_PATH_BYTES {
                return Err(format!("a leaf path over {MAX_PATH_BYTES} bytes"));
            }
            out.push((path.clone(), self.width()));
            return Ok(());
        };
        for (key, ty) in &a.fields {
            let keep = path.len();
            if keep != 0 {
                path.push('.');
            }
            path.push_str(key);
            ty.walk(path, out)?;
            path.truncate(keep);
        }
        Ok(())
    }
}

/// Builds shapes from the checker's types and the document's record declarations,
/// one shape per record name.
pub(crate) struct TypeTable<'x, 'a> {
    records: HashMap<&'a str, &'x RecordDecl<'a>>,
    aliases: &'x BTreeMap<String, Type>,
    memo: HashMap<String, Ty>,
}

impl<'x, 'a> TypeTable<'x, 'a> {
    pub(crate) fn new(file: &'x WarrantFile<'a>, aliases: &'x BTreeMap<String, Type>) -> Self {
        let mut records = HashMap::new();
        for d in &file.declarations {
            if let Declaration::Record(r) = d {
                records.entry(r.name).or_insert(r);
            }
        }
        Self {
            records,
            aliases,
            memo: HashMap::new(),
        }
    }

    /// The record declared as `name`, with its shape.
    pub(crate) fn record(&mut self, name: &str) -> Option<Result<Ty, String>> {
        self.records
            .contains_key(name)
            .then(|| self.named_record(name, 0))
    }

    /// The shape of a checked type, or what takes it outside the fragment.  The
    /// message reads after the position it is about: `parameter `p`` + message.
    pub(crate) fn resolve(&mut self, t: &Type) -> Result<Ty, String> {
        self.of_type(t, 0)
    }

    /// `level` is how many aggregates enclose this position.  It bounds the
    /// recursion even on a `file` that is not the document the checker saw.
    fn of_type(&mut self, t: &Type, level: u32) -> Result<Ty, String> {
        match t {
            Type::Bool => Ok(Ty::Bool),
            Type::Bits(n) => bits(*n),
            Type::Tuple(items) => {
                deeper(level)?;
                let mut fields = Vec::new();
                // `take(9)`: one past the largest arity, so a huge hand-built
                // tuple is refused without being walked.
                for (i, item) in items.iter().take(9).enumerate() {
                    let ty = self.of_type(item, level + 1).map_err(|e| under(i, &e))?;
                    fields.push((i.to_string(), ty));
                }
                Ty::aggregate(None, fields).map_err(|e| format!(": {e}"))
            }
            Type::Adt(name) if self.records.contains_key(name.as_str()) => {
                self.named_record(name, level)
            }
            other => Err(format!(" of type {}", other.display_name())),
        }
    }

    fn named_record(&mut self, name: &str, level: u32) -> Result<Ty, String> {
        if let Some(ty) = self.memo.get(name) {
            // A shape measured shallow may not fit where it is used deeper.
            if level + ty.depth() > MAX_DEPTH {
                return Err(format!(": nesting deeper than {MAX_DEPTH} levels"));
            }
            return Ok(ty.clone());
        }
        deeper(level)?;
        let decl = *self
            .records
            .get(name)
            .ok_or_else(|| format!(" of type {name}"))?;
        let mut fields = Vec::new();
        for f in decl.fields.iter().take(33) {
            let ty = self
                .of_expr(&f.ty, level + 1)
                .map_err(|e| format!(": field `{}`{e}", f.name))?;
            fields.push((f.name.to_string(), ty));
        }
        let ty = Ty::aggregate(Some(decl.name), fields).map_err(|e| format!(": {e}"))?;
        self.memo.insert(name.to_string(), ty.clone());
        Ok(ty)
    }

    /// A field's written type.  Mirrors the checker's `resolve_type` for the forms a
    /// hardware value can have; everything else is refused.
    fn of_expr(&mut self, t: &TypeExpr<'a>, level: u32) -> Result<Ty, String> {
        match t {
            TypeExpr::Bits { width, .. } => bits(*width),
            TypeExpr::Named { name: "Bool", .. } => Ok(Ty::Bool),
            TypeExpr::Named { name, .. } => {
                if let Some(aliased) = self.aliases.get(*name) {
                    let aliased = aliased.clone();
                    self.of_type(&aliased, level)
                } else if self.records.contains_key(name) {
                    self.named_record(name, level)
                } else {
                    Err(format!(" of type {name}"))
                }
            }
            TypeExpr::Tuple { elems, .. } => {
                deeper(level)?;
                let mut fields = Vec::new();
                for (i, item) in elems.iter().take(9).enumerate() {
                    let ty = self.of_expr(item, level + 1).map_err(|e| under(i, &e))?;
                    fields.push((i.to_string(), ty));
                }
                Ty::aggregate(None, fields).map_err(|e| format!(": {e}"))
            }
            TypeExpr::Bytes { .. } => Err(" of type Bytes".to_string()),
            TypeExpr::List { .. } => Err(" of type List".to_string()),
            TypeExpr::Option { .. } => Err(" of type Option".to_string()),
            TypeExpr::Result { .. } => Err(" of type Result".to_string()),
        }
    }
}

fn bits(n: u32) -> Result<Ty, String> {
    if (1..=MAX_BITS_WIDTH).contains(&n) {
        Ok(Ty::Bits(n))
    } else {
        Err(format!(" has width {n}, outside 1..={MAX_BITS_WIDTH}"))
    }
}

fn deeper(level: u32) -> Result<(), String> {
    if level < MAX_DEPTH {
        Ok(())
    } else {
        Err(format!(": nesting deeper than {MAX_DEPTH} levels"))
    }
}

fn under(index: usize, message: &str) -> String {
    format!(": component {index}{message}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(name: &str, fields: &[(&str, Ty)]) -> Ty {
        let fields = fields
            .iter()
            .map(|(n, t)| (n.to_string(), t.clone()))
            .collect();
        Ty::aggregate(Some(name), fields).expect("record")
    }

    #[test]
    fn records_are_nominal_and_tuples_structural() {
        let a = rec("A", &[("x", Ty::Bool)]);
        let b = rec("B", &[("x", Ty::Bool)]);
        assert_ne!(a, b);
        assert_eq!(a, rec("A", &[("x", Ty::Bool)]));
        let t = |w| {
            Ty::aggregate(
                None,
                vec![("0".into(), Ty::Bits(w)), ("1".into(), Ty::Bool)],
            )
            .unwrap()
        };
        assert_eq!(t(4), t(4));
        assert_ne!(t(4), t(5));
        assert_ne!(t(4), a);
        assert_ne!(Ty::Bool, Ty::Bits(1));
        assert_eq!(a.name(), "A");
        assert_eq!(t(4).name(), "a 2-tuple");
    }

    #[test]
    fn the_first_field_is_lowest_and_paths_are_dot_joined() {
        let pc = rec("Pc", &[("page", Ty::Bits(4)), ("off", Ty::Bits(8))]);
        let st = rec("St", &[("pc", pc), ("cy", Ty::Bool)]);
        let want = vec![
            ("pc.page".to_string(), 4),
            ("pc.off".to_string(), 8),
            ("cy".to_string(), 1),
        ];
        assert_eq!(st.leaves().unwrap(), want);
        assert_eq!(st.width(), 13);
        assert_eq!((st.leaf_count(), Ty::Bool.leaf_count()), (3, 1));
        assert_eq!(Ty::Bits(3).leaves().unwrap(), vec![(String::new(), 3)]);
    }

    #[test]
    fn depth_width_arity_and_path_limits_are_refused() {
        let mut t = Ty::Bool;
        for i in 0..MAX_DEPTH {
            t = rec(&format!("D{i}"), &[("a", t)]);
        }
        let too_deep = Ty::aggregate(Some("E"), vec![("a".into(), t)]);
        assert!(too_deep.unwrap_err().contains("deeper than 4"));

        let wide: Vec<(String, Ty)> = (0..32).map(|i| (format!("f{i}"), Ty::Bits(16))).collect();
        let w = Ty::aggregate(Some("W"), wide).unwrap(); // 512 bits
        let two = vec![("0".to_string(), w.clone()), ("1".to_string(), w.clone())];
        assert!(Ty::aggregate(None, two.clone()).is_ok()); // exactly 1024
        let mut over = two;
        over.push(("2".to_string(), Ty::Bool));
        assert!(Ty::aggregate(None, over).unwrap_err().contains("leaf bits"));

        assert!(Ty::aggregate(Some("Z"), Vec::new()).is_err());
        assert!(Ty::aggregate(None, vec![("0".into(), Ty::Bool)]).is_err());

        let long = "n".repeat(MAX_PATH_BYTES + 1);
        let l = rec("L", &[(&long, Ty::Bool)]);
        assert!(l.leaves().unwrap_err().contains("256"));
    }
}
