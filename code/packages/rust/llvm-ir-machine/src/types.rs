//! The few LLVM types `iir-to-llvm` writes, interned.
//!
//! Types are kept in a table and named by index, so a nested type such as
//! `{ i64, [2 x i8] }` never needs recursion to size, compare or drop: a
//! type's members are always interned before it is.

use std::collections::HashMap;

/// A handle into [`Types`].
pub type TyId = u32;

/// One type.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
    Void,
    /// `i1`, `i8`, `i16`, `i32` or `i64`.
    Int(u8),
    Double,
    Ptr,
    Array(u64, TyId),
    Struct(Vec<TyId>),
}

/// The type table of one module. The first entries are fixed, so the common
/// types are constants.
#[derive(Debug)]
pub struct Types {
    list: Vec<Ty>,
    sizes: Vec<(u64, u64)>,
    ids: HashMap<Ty, TyId>,
}

pub const VOID: TyId = 0;
pub const I1: TyId = 1;
pub const I8: TyId = 2;
pub const I32: TyId = 3;
pub const I64: TyId = 4;
pub const DOUBLE: TyId = 5;
pub const PTR: TyId = 6;

/// The largest object any one type may describe (4 GiB). Anything bigger is
/// refused by the parser before it can overflow arithmetic.
pub const MAX_TYPE_SIZE: u64 = 1 << 32;

impl Default for Types {
    fn default() -> Self {
        let mut t = Types { list: Vec::new(), sizes: Vec::new(), ids: HashMap::new() };
        for ty in [Ty::Void, Ty::Int(1), Ty::Int(8), Ty::Int(32), Ty::Int(64), Ty::Double, Ty::Ptr] {
            t.intern(ty);
        }
        t
    }
}

impl Types {
    /// Intern `ty`; `None` if it is larger than [`MAX_TYPE_SIZE`].
    pub fn intern(&mut self, ty: Ty) -> Option<TyId> {
        if let Some(&id) = self.ids.get(&ty) {
            return Some(id);
        }
        // (size, alignment) on x86-64.
        let layout = match &ty {
            Ty::Void => (0, 1),
            Ty::Int(bits) => {
                let n = u64::from(*bits).div_ceil(8);
                (n, n)
            }
            Ty::Double | Ty::Ptr => (8, 8),
            Ty::Array(n, elem) => {
                let (size, align) = self.sizes[*elem as usize];
                (size.checked_mul(*n)?, align)
            }
            Ty::Struct(members) => {
                let (mut at, mut align) = (0u64, 1u64);
                for m in members {
                    let (size, a) = self.sizes[*m as usize];
                    at = at.checked_next_multiple_of(a)?.checked_add(size)?;
                    align = align.max(a);
                }
                (at.checked_next_multiple_of(align)?, align)
            }
        };
        if layout.0 > MAX_TYPE_SIZE {
            return None;
        }
        let id = self.list.len() as TyId;
        self.list.push(ty.clone());
        self.sizes.push(layout);
        self.ids.insert(ty, id);
        Some(id)
    }

    pub fn get(&self, id: TyId) -> &Ty {
        &self.list[id as usize]
    }

    pub fn size(&self, id: TyId) -> u64 {
        self.sizes[id as usize].0
    }

    pub fn align(&self, id: TyId) -> u64 {
        self.sizes[id as usize].1
    }

    /// The width of an integer type, or `None`.
    pub fn int_bits(&self, id: TyId) -> Option<u8> {
        match self.get(id) {
            Ty::Int(b) => Some(*b),
            _ => None,
        }
    }

    /// A first-class value: what an SSA name can hold.
    pub fn is_scalar(&self, id: TyId) -> bool {
        matches!(self.get(id), Ty::Int(_) | Ty::Double | Ty::Ptr)
    }
}
