//! Reference types, their subtype lattice, and the value-type decoder.
//!
//! # A reference type is two facts
//!
//! `(ref null ht)` says *what* is pointed at (the heap type `ht`) and whether
//! `null` is allowed. [`ValueType`] spells the common combinations as separate
//! variants; [`RefType`] is the same information as a pair, which is the shape
//! the subtyping rules are written in.
//!
//! # The lattice
//!
//! Four hierarchies that never mix (WebAssembly Core Specification 3.0,
//! Validation, "Matching", `Heaptype_sub`; `WebAssembly/spec`,
//! `specification/wasm-3.0/2.1-validation.types.spectec`):
//!
//! ```text
//!          any                 func              extern        exn
//!           |                /  |  \               |            |
//!           eq         (func types $f ...)         |            |
//!        /  |  \             \  |  /               |            |
//!     i31 struct array        nofunc            noextern       noexn
//!          |     |
//!   (struct $s) (array $a)
//!          \     /
//!   i31     \   /
//!      \____ none
//! ```
//!
//! An edge upward means "is a subtype of". A concrete type sits below the
//! abstract type for its kind, a `sub` declaration puts one concrete type below
//! another, and each hierarchy has one bottom below everything in it.
//!
//! Nullability adds one rule: `(ref ht)` may stand in for `(ref null ht)`,
//! never the reverse.

use crate::heap_type::{AbstractHeapType, HeapType, HeapTypeError, REF_NULL_PREFIX, REF_PREFIX};
use crate::{ValueType, WasmModule};

/// The kind of composite type a type index names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompositeKind {
    Func,
    Struct,
    Array,
}

impl CompositeKind {
    /// The least abstract heap type above every concrete type of this kind.
    pub const fn abstract_supertype(self) -> AbstractHeapType {
        match self {
            Self::Func => AbstractHeapType::Func,
            Self::Struct => AbstractHeapType::Struct,
            Self::Array => AbstractHeapType::Array,
        }
    }
}

impl AbstractHeapType {
    /// The top of the hierarchy `self` belongs to.
    pub const fn top(self) -> Self {
        match self {
            Self::Any | Self::Eq | Self::I31 | Self::Struct | Self::Array | Self::None => Self::Any,
            Self::Func | Self::NoFunc => Self::Func,
            Self::Extern | Self::NoExtern => Self::Extern,
            Self::Exn | Self::NoExn => Self::Exn,
        }
    }

    /// The bottom of the hierarchy `self` belongs to.
    pub const fn bottom(self) -> Self {
        match self.top() {
            Self::Func => Self::NoFunc,
            Self::Extern => Self::NoExtern,
            Self::Exn => Self::NoExn,
            _ => Self::None,
        }
    }

    /// `self <: other`, reflexively and transitively.
    ///
    /// ```
    /// use wasm_types::AbstractHeapType as A;
    /// assert!(A::I31.is_subtype_of(A::Any)); // i31 <: eq <: any
    /// assert!(!A::Any.is_subtype_of(A::Eq));
    /// assert!(!A::None.is_subtype_of(A::Func)); // a different hierarchy
    /// ```
    pub fn is_subtype_of(self, other: Self) -> bool {
        if self == other || (self == self.bottom() && other.top() == self.top()) {
            return true;
        }
        match other {
            Self::Any => self.top() == Self::Any,
            Self::Eq => matches!(self, Self::I31 | Self::Struct | Self::Array),
            _ => false,
        }
    }
}

/// A reference type, `(ref null? ht)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RefType {
    pub nullable: bool,
    pub heap: HeapType,
}

impl RefType {
    /// `self <: other`.
    ///
    /// Concrete indices need the module: `kind` says what an index names (an
    /// unknown index names nothing and so matches only itself), and
    /// `concrete_subtype` answers the declared-`sub`-chain question.
    pub fn is_subtype_of(
        self,
        other: Self,
        kind: impl Fn(u32) -> Option<CompositeKind>,
        concrete_subtype: impl FnOnce(u32, u32) -> bool,
    ) -> bool {
        if self.nullable && !other.nullable {
            return false;
        }
        match (self.heap, other.heap) {
            (HeapType::Abstract(a), HeapType::Abstract(b)) => a.is_subtype_of(b),
            (HeapType::Concrete(i), HeapType::Abstract(b)) => {
                kind(i).is_some_and(|k| k.abstract_supertype().is_subtype_of(b))
            }
            (HeapType::Abstract(a), HeapType::Concrete(j)) => {
                kind(j).is_some_and(|k| a == k.abstract_supertype().bottom())
            }
            (HeapType::Concrete(i), HeapType::Concrete(j)) => i == j || concrete_subtype(i, j),
        }
    }
}

/// Why bytes are not a value type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueTypeError {
    /// The input ended where a value type had to start.
    Truncated { offset: usize },
    /// A first byte that starts no value type.
    UnknownByte { offset: usize, byte: u8 },
    /// `0x63`/`0x64` not followed by a heap type.
    HeapType(HeapTypeError),
}

impl std::fmt::Display for ValueTypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated { offset } => write!(f, "truncated value type at offset {offset}"),
            Self::UnknownByte { offset, byte } => {
                write!(f, "unknown value type byte 0x{byte:02X} at offset {offset}")
            }
            Self::HeapType(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ValueTypeError {}

impl ValueType {
    /// This type as a [`RefType`]; `None` for the number and vector types.
    pub fn ref_type(self) -> Option<RefType> {
        use AbstractHeapType as A;
        let (nullable, heap) = match self {
            Self::I32 | Self::I64 | Self::F32 | Self::F64 | Self::V128 => return None,
            Self::Anyref => (true, HeapType::Abstract(A::Any)),
            Self::Eqref => (true, HeapType::Abstract(A::Eq)),
            Self::I31ref => (true, HeapType::Abstract(A::I31)),
            Self::StructRefAny => (true, HeapType::Abstract(A::Struct)),
            Self::ArrayRefAny => (true, HeapType::Abstract(A::Array)),
            Self::Funcref => (true, HeapType::Abstract(A::Func)),
            Self::Externref => (true, HeapType::Abstract(A::Extern)),
            Self::Exnref => (true, HeapType::Abstract(A::Exn)),
            Self::NullRef => (true, HeapType::Abstract(A::None)),
            Self::NullFuncref => (true, HeapType::Abstract(A::NoFunc)),
            Self::NullExternref => (true, HeapType::Abstract(A::NoExtern)),
            Self::NullExnref => (true, HeapType::Abstract(A::NoExn)),
            Self::NonNullAnyref => (false, HeapType::Abstract(A::Any)),
            Self::NonNullArrayAny => (false, HeapType::Abstract(A::Array)),
            Self::NonNullAbstractRef(a) => (false, HeapType::Abstract(a)),
            Self::StructRef(i) | Self::ArrayRef(i) | Self::ConcreteFuncRef(i) => {
                (true, HeapType::Concrete(i))
            }
            Self::NonNullStructRef(i)
            | Self::NonNullArrayRef(i)
            | Self::NonNullConcreteFuncRef(i) => (false, HeapType::Concrete(i)),
        };
        Some(RefType { nullable, heap })
    }

    /// Read a value type, `Bvaltype`, at `data[offset]`, returning it with the
    /// number of bytes it occupied.
    ///
    /// ```text
    /// 0x7F 0x7E 0x7D 0x7C   i32 i64 f32 f64
    /// 0x7B                  v128
    /// 0x69 ..= 0x74         (ref null <abstract heap type>), shorthand
    /// 0x63 ht               (ref null ht)
    /// 0x64 ht               (ref ht)
    /// ```
    ///
    /// `concrete` turns a type index into the variant for its kind.
    ///
    /// ```
    /// use wasm_types::ValueType;
    /// let pick = |i, _| ValueType::StructRef(i);
    /// assert_eq!(ValueType::decode(&[0x63, 0xC0, 0x00], 0, pick), Ok((ValueType::StructRef(64), 3)));
    /// assert_eq!(ValueType::decode(&[0x6D], 0, pick), Ok((ValueType::Eqref, 1)));
    /// ```
    pub fn decode(
        data: &[u8],
        offset: usize,
        concrete: impl FnOnce(u32, bool) -> ValueType,
    ) -> Result<(ValueType, usize), ValueTypeError> {
        let byte = *data.get(offset).ok_or(ValueTypeError::Truncated { offset })?;
        let value_type = match byte {
            0x7F => Self::I32,
            0x7E => Self::I64,
            0x7D => Self::F32,
            0x7C => Self::F64,
            0x7B => Self::V128,
            REF_NULL_PREFIX | REF_PREFIX => {
                let (heap, size) =
                    HeapType::decode(data, offset + 1).map_err(ValueTypeError::HeapType)?;
                let value_type = heap.to_value_type(byte == REF_NULL_PREFIX, concrete);
                return Ok((value_type, 1 + size));
            }
            _ => AbstractHeapType::from_byte(byte)
                .ok_or(ValueTypeError::UnknownByte { offset, byte })?
                .nullable_value_type(),
        };
        Ok((value_type, 1))
    }
}

impl WasmModule {
    /// How many type indices the module defines.
    ///
    /// With `type_kinds` filled in, `types` has one slot per index. Without it
    /// (binary and hand-built modules) structs follow the function types and
    /// arrays follow the structs.
    pub fn type_count(&self) -> usize {
        if self.type_kinds.is_empty() {
            self.types.len() + self.struct_types.len() + self.array_types.len()
        } else {
            self.types.len()
        }
    }

    /// What type index `index` names, or `None` if it names nothing.
    pub fn composite_kind(&self, index: u32) -> Option<CompositeKind> {
        if self.struct_type_at(index).is_some() {
            Some(CompositeKind::Struct)
        } else if self.array_type_at(index).is_some() {
            Some(CompositeKind::Array)
        } else if (index as usize) < self.types.len() {
            Some(CompositeKind::Func)
        } else {
            None
        }
    }

    /// The value type `(ref null? index)`, with the variant chosen by what the
    /// type section says `index` is. An index that names nothing becomes a
    /// function reference; the validator rejects it by its range.
    pub fn concrete_ref_value_type(&self, index: u32, nullable: bool) -> ValueType {
        match (self.composite_kind(index), nullable) {
            (Some(CompositeKind::Struct), true) => ValueType::StructRef(index),
            (Some(CompositeKind::Struct), false) => ValueType::NonNullStructRef(index),
            (Some(CompositeKind::Array), true) => ValueType::ArrayRef(index),
            (Some(CompositeKind::Array), false) => ValueType::NonNullArrayRef(index),
            (_, true) => ValueType::ConcreteFuncRef(index),
            (_, false) => ValueType::NonNullConcreteFuncRef(index),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AbstractHeapType as A;

    /// Every abstract pair, against the whole list of `<:` pairs.
    #[test]
    fn abstract_lattice_is_exactly_the_specified_relation() {
        let strict = [
            (A::Eq, A::Any),
            (A::I31, A::Eq),
            (A::I31, A::Any),
            (A::Struct, A::Eq),
            (A::Struct, A::Any),
            (A::Array, A::Eq),
            (A::Array, A::Any),
            (A::None, A::Any),
            (A::None, A::Eq),
            (A::None, A::I31),
            (A::None, A::Struct),
            (A::None, A::Array),
            (A::NoFunc, A::Func),
            (A::NoExtern, A::Extern),
            (A::NoExn, A::Exn),
        ];
        for a in A::ALL {
            for b in A::ALL {
                let want = a == b || strict.contains(&(a, b));
                assert_eq!(a.is_subtype_of(b), want, "{a:?} <: {b:?}");
            }
        }
    }

    #[test]
    fn concrete_types_sit_between_their_bottom_and_their_abstract_supertypes() {
        let kind = |i| [CompositeKind::Func, CompositeKind::Struct, CompositeKind::Array].get(i as usize).copied();
        let concrete = |i| RefType { nullable: false, heap: HeapType::Concrete(i) };
        let abstract_ = |a| RefType { nullable: false, heap: HeapType::Abstract(a) };
        let sub = |x: RefType, y| x.is_subtype_of(y, kind, |_, _| false);
        for (index, above, bottom) in [
            (0, vec![A::Func], A::NoFunc),
            (1, vec![A::Struct, A::Eq, A::Any], A::None),
            (2, vec![A::Array, A::Eq, A::Any], A::None),
        ] {
            for a in A::ALL {
                assert_eq!(sub(concrete(index), abstract_(a)), above.contains(&a), "${index} <: {a:?}");
                assert_eq!(sub(abstract_(a), concrete(index)), a == bottom, "{a:?} <: ${index}");
            }
        }
        // An index that names nothing is related only to itself.
        assert!(sub(concrete(9), concrete(9)));
        assert!(!sub(concrete(9), abstract_(A::Any)));
    }

    #[test]
    fn nullable_never_flows_into_non_null() {
        for a in A::ALL {
            let nullable = a.nullable_value_type().ref_type().unwrap();
            let non_null = a.non_null_value_type().ref_type().unwrap();
            assert!(non_null.is_subtype_of(nullable, |_| None, |_, _| false), "{a:?}");
            assert!(!nullable.is_subtype_of(non_null, |_| None, |_, _| false), "{a:?}");
        }
    }

    #[test]
    fn every_value_type_round_trips_through_encode_and_decode() {
        let pick = |i, nullable| if nullable { ValueType::StructRef(i) } else { ValueType::NonNullStructRef(i) };
        let mut all = vec![ValueType::I32, ValueType::I64, ValueType::F32, ValueType::F64, ValueType::V128];
        for a in A::ALL {
            all.push(a.nullable_value_type());
            all.push(a.non_null_value_type());
        }
        for i in [0, 63, 64, u32::MAX] {
            all.push(ValueType::StructRef(i));
            all.push(ValueType::NonNullStructRef(i));
        }
        for vt in all {
            let bytes = vt.encode();
            assert_eq!(ValueType::decode(&bytes, 0, pick), Ok((vt, bytes.len())), "{vt:?}");
        }
    }

    #[test]
    fn decode_reports_typed_errors() {
        let pick = |i, _| ValueType::StructRef(i);
        assert_eq!(ValueType::decode(&[], 0, pick), Err(ValueTypeError::Truncated { offset: 0 }));
        assert_eq!(ValueType::decode(&[0x40], 0, pick), Err(ValueTypeError::UnknownByte { offset: 0, byte: 0x40 }));
        assert!(matches!(ValueType::decode(&[0x63], 0, pick), Err(ValueTypeError::HeapType(_))));
    }
}
