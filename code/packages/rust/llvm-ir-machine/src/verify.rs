//! The load-time checker (LANG110 SM07, §2.2): types, block structure, `phi`
//! edges and SSA dominance, for **every** function, reached or not.
//!
//! Names are already resolved by the parser, which also checked definitions
//! and call signatures. What is left:
//!
//! | Check | Source |
//! |-------|--------|
//! | each block ends in exactly one terminator, and the entry has no predecessor | LangRef, "Functions" |
//! | every operand has the type its instruction needs | LangRef, each instruction |
//! | `phi`s lead their block and have one entry per predecessor edge | LangRef, `phi` |
//! | every use is dominated by its definition | LangRef, "Well-Formedness" |
//!
//! Dominators are computed iteratively (Cooper, Harvey and Kennedy), and then
//! numbered by a walk of the dominator tree, so "does `a` dominate `b`" is two
//! comparisons however deep the tree is.

use crate::error::{LoadCode, LoadError};
use crate::ir::*;
use crate::parse::{fits, reject};
use crate::types::*;

const UNREACHABLE: u32 = u32::MAX;

/// How often the dominator fixpoint may go round one function. Code from a
/// compiler settles in two or three.
const MAX_PASSES: usize = 64;

/// Check every function of `module`. `work` bounds the dominator steps of the
/// whole module, the one part of loading that is not linear in the text.
pub(crate) fn verify(module: &Module, mut work: u64) -> Result<(), LoadError> {
    module.functions.iter().try_for_each(|f| Check { module, f }.function(&mut work))
}

struct Check<'a> {
    module: &'a Module,
    f: &'a Function,
}

/// Pre/post numbers of each block in the dominator tree; unreachable blocks
/// have none.
struct Dom {
    pre: Vec<u32>,
    post: Vec<u32>,
}

impl Dom {
    fn reachable(&self, b: usize) -> bool {
        self.pre[b] != UNREACHABLE
    }

    /// Whether `a` dominates `b`. Every block dominates an unreachable one.
    fn dominates(&self, a: usize, b: usize) -> bool {
        !self.reachable(b) || (self.reachable(a) && self.pre[a] <= self.pre[b] && self.post[b] <= self.post[a])
    }
}

impl Check<'_> {
    fn fail(&self, code: LoadCode, line: u32, detail: impl AsRef<str>) -> LoadError {
        reject(code, &self.f.name, line, detail.as_ref())
    }

    /// Valid LLVM that this machine does not run.
    fn unmodelled(&self, line: u32, what: &str) -> LoadError {
        LoadError::Unmodelled { what: what.to_string(), line }
    }

    /// An instruction over the value type `ty`: scalars run, aggregates are
    /// LLVM this machine does not model, and `void` is ill-typed.
    fn value_type(&self, ty: TyId, line: u32, what: &str) -> Result<(), LoadError> {
        if self.module.types.is_scalar(ty) {
            Ok(())
        } else if ty == VOID {
            Err(self.fail(LoadCode::Type, line, format!("{what} of void")))
        } else {
            Err(self.unmodelled(line, &format!("{what} of an aggregate")))
        }
    }

    fn function(&self, work: &mut u64) -> Result<(), LoadError> {
        let blocks = &self.f.blocks;
        let mut preds: Vec<Vec<u32>> = vec![Vec::new(); blocks.len()];
        for (i, block) in blocks.iter().enumerate() {
            let Some(last) = block.insts.last() else {
                return Err(self.fail(LoadCode::Terminator, self.f.line, format!("block %{} is empty", block.label)));
            };
            if !last.op.is_terminator() {
                return Err(self.fail(LoadCode::Terminator, last.line, "block has no terminator"));
            }
            if let Some(early) = block.insts[..block.insts.len() - 1].iter().find(|x| x.op.is_terminator()) {
                return Err(self.fail(LoadCode::Terminator, early.line, "instruction after a terminator"));
            }
            for s in last.op.successors().into_iter().flatten() {
                if s == 0 {
                    return Err(self.fail(LoadCode::Label, last.line, "branch to the entry block"));
                }
                preds[s as usize].push(i as u32);
            }
        }
        let dom = dominators(blocks, &preds, work)
            .ok_or(LoadError::Limit { what: "dominator work", line: self.f.line })?;
        // Where each value is defined: (block, position), parameters first.
        let mut def: Vec<(usize, usize)> = vec![(0, 0); self.f.values.len()];
        for (b, block) in blocks.iter().enumerate() {
            for (i, inst) in block.insts.iter().enumerate() {
                if let Some(d) = inst.dst {
                    def[d as usize] = (b, i + 1);
                }
            }
        }
        for (b, block) in blocks.iter().enumerate() {
            let mut leading = true;
            let mut expected = preds[b].clone();
            expected.sort_unstable();
            for (i, inst) in block.insts.iter().enumerate() {
                if let Op::Phi { ty, incoming } = &inst.op {
                    if !leading {
                        return Err(self.fail(LoadCode::Phi, inst.line, "phi is not at the start of its block"));
                    }
                    self.phi(&inst.op, inst.line, &expected, &dom, &def)?;
                    debug_assert!(!incoming.is_empty() || *ty == VOID);
                    continue;
                }
                leading = false;
                self.types(inst)?;
                for v in operands(&inst.op).into_iter().filter_map(local) {
                    let (db, di) = def[v as usize];
                    let ok = if db == b && dom.reachable(b) { di <= i } else { dom.dominates(db, b) };
                    if !ok {
                        let name = &self.f.value_names[v as usize];
                        return Err(self.fail(LoadCode::Dominance, inst.line, format!("%{name} does not dominate this use")));
                    }
                }
            }
        }
        Ok(())
    }

    fn phi(&self, op: &Op, line: u32, expected: &[u32], dom: &Dom, def: &[(usize, usize)]) -> Result<(), LoadError> {
        let Op::Phi { ty, incoming } = op else {
            return Ok(());
        };
        self.value_type(*ty, line, "phi")?;
        let mut got: Vec<(u32, Operand)> = incoming.iter().map(|(v, b)| (*b, *v)).collect();
        got.sort_by_key(|(b, _)| *b);
        if got.len() != expected.len() || got.iter().zip(expected).any(|((b, _), want)| b != want) {
            return Err(self.fail(LoadCode::Phi, line, "phi entries are not the predecessor edges"));
        }
        if got.windows(2).any(|w| w[0].0 == w[1].0 && w[0].1 != w[1].1) {
            return Err(self.fail(LoadCode::Phi, line, "one predecessor, two values"));
        }
        for (from, value) in got {
            self.operand(value, *ty, line)?;
            // The value must be available at the end of the predecessor.
            if let Some(v) = local(value) {
                if !dom.dominates(def[v as usize].0, from as usize) {
                    return Err(self.fail(LoadCode::Dominance, line, "phi value does not dominate its edge"));
                }
            }
        }
        Ok(())
    }

    /// `op` must be a value of type `ty`.
    fn operand(&self, op: Operand, ty: TyId, line: u32) -> Result<(), LoadError> {
        let types = &self.module.types;
        let ok = match op {
            Operand::Local(v) => self.f.values[v as usize] == ty,
            Operand::Int(n) => types.int_bits(ty).is_some_and(|b| fits(n, b)),
            Operand::Double(_) => ty == DOUBLE,
            Operand::Null | Operand::Global(_) => ty == PTR,
        };
        if ok {
            Ok(())
        } else {
            Err(self.fail(LoadCode::Type, line, "operand has the wrong type"))
        }
    }

    fn types(&self, inst: &Inst) -> Result<(), LoadError> {
        let line = inst.line;
        let types = &self.module.types;
        let need = |ok: bool, why: &str| if ok { Ok(()) } else { Err(self.fail(LoadCode::Type, line, why)) };
        let all = |list: &[(Operand, TyId)]| list.iter().try_for_each(|(o, t)| self.operand(*o, *t, line));
        match &inst.op {
            Op::Bin { ty, a, b, .. } => {
                need(types.int_bits(*ty).is_some(), "integer operation on a non-integer")?;
                all(&[(*a, *ty), (*b, *ty)])
            }
            Op::FBin { a, b, .. } | Op::FCmp { a, b, .. } => all(&[(*a, DOUBLE), (*b, DOUBLE)]),
            Op::FNeg { a } => self.operand(*a, DOUBLE, line),
            Op::ICmp { ty, a, b, .. } => {
                need(types.int_bits(*ty).is_some() || *ty == PTR, "icmp on a non-integer")?;
                all(&[(*a, *ty), (*b, *ty)])?;
                if *ty == PTR {
                    return Err(self.unmodelled(line, "icmp on ptr"));
                }
                Ok(())
            }
            Op::Cast { op, from, to, a } => {
                let (f, t) = (types.int_bits(*from), types.int_bits(*to));
                let ok = match op {
                    CastOp::Trunc => matches!((f, t), (Some(f), Some(t)) if f > t),
                    CastOp::Zext | CastOp::Sext => matches!((f, t), (Some(f), Some(t)) if f < t),
                    CastOp::Bitcast => (*from, *to) == (DOUBLE, I64) || (*from, *to) == (I64, DOUBLE),
                    CastOp::PtrToInt => *from == PTR && t.is_some(),
                    CastOp::IntToPtr => f.is_some() && *to == PTR,
                    CastOp::SiToFp => f.is_some() && *to == DOUBLE,
                    CastOp::FpToSi => *from == DOUBLE && t.is_some(),
                };
                // LLVM also has the bitcast of a scalar to its own type.
                let identity = *op == CastOp::Bitcast && from == to && types.is_scalar(*from);
                need(ok || identity, "this cast does not exist between these types")?;
                self.operand(*a, *from, line)?;
                if identity {
                    return Err(self.unmodelled(line, "a bitcast to the same type"));
                }
                Ok(())
            }
            Op::Alloca { ty } => need(*ty != VOID, "alloca of void"),
            Op::Load { ty, ptr } => {
                self.operand(*ptr, PTR, line)?;
                self.value_type(*ty, line, "load")
            }
            Op::Store { ty, value, ptr } => {
                all(&[(*value, *ty), (*ptr, PTR)])?;
                self.value_type(*ty, line, "store")
            }
            Op::Gep { elem, ptr, index_ty, index, .. } => {
                need(types.int_bits(*index_ty).is_some(), "getelementptr index is not an integer")?;
                all(&[(*ptr, PTR), (*index, *index_ty)])?;
                self.value_type(*elem, line, "getelementptr")?;
                if *index_ty != I64 && *index_ty != I32 {
                    return Err(self.unmodelled(line, "a getelementptr index other than i32 or i64"));
                }
                Ok(())
            }
            Op::Select { cond, ty, a, b } => {
                all(&[(*cond, I1), (*a, *ty), (*b, *ty)])?;
                self.value_type(*ty, line, "select")
            }
            Op::ExtractValue { agg_ty, agg, .. } => self.operand(*agg, *agg_ty, line),
            Op::Call { args, .. } => args.iter().try_for_each(|(t, o)| self.operand(*o, *t, line)),
            Op::CondBr { cond, .. } => self.operand(*cond, I1, line),
            Op::Ret { value: Some((t, o)) } => {
                need(*t == self.f.ret, "ret type is not the function's")?;
                self.operand(*o, *t, line)
            }
            Op::Ret { value: None } => need(self.f.ret == VOID, "ret void in a function with a result"),
            Op::Phi { .. } | Op::Br { .. } | Op::Unreachable => Ok(()),
        }
    }
}

fn local(op: Operand) -> Option<u32> {
    match op {
        Operand::Local(v) => Some(v),
        _ => None,
    }
}

/// The operands of a non-`phi` instruction.
fn operands(op: &Op) -> Vec<Operand> {
    match op {
        Op::Bin { a, b, .. } | Op::FBin { a, b, .. } | Op::ICmp { a, b, .. } | Op::FCmp { a, b, .. } => vec![*a, *b],
        Op::FNeg { a } | Op::Cast { a, .. } => vec![*a],
        Op::Load { ptr, .. } => vec![*ptr],
        Op::Store { value, ptr, .. } => vec![*value, *ptr],
        Op::Gep { ptr, index, .. } => vec![*ptr, *index],
        Op::Select { cond, a, b, .. } => vec![*cond, *a, *b],
        Op::ExtractValue { agg, .. } => vec![*agg],
        Op::Call { args, .. } => args.iter().map(|(_, o)| *o).collect(),
        Op::CondBr { cond, .. } => vec![*cond],
        Op::Ret { value: Some((_, o)) } => vec![*o],
        Op::Alloca { .. } | Op::Phi { .. } | Op::Br { .. } | Op::Ret { value: None } | Op::Unreachable => Vec::new(),
    }
}

/// Immediate dominators by iteration over reverse postorder, then numbered.
///
/// Each pass costs its blocks, its edges and its walks up the tree, all taken
/// from `work`. `None` when that runs out, or after [`MAX_PASSES`].
fn dominators(blocks: &[Block], preds: &[Vec<u32>], work: &mut u64) -> Option<Dom> {
    let n = blocks.len();
    let succ = |b: usize| {
        blocks[b].insts.last().map(|x| x.op.successors()).unwrap_or([None, None]).into_iter().flatten()
    };
    // Postorder, with an explicit stack of (block, next successor).
    let mut order = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    seen[0] = true;
    let mut stack = vec![(0usize, 0usize)];
    while let Some((b, i)) = stack.pop() {
        if let Some(s) = succ(b).nth(i) {
            stack.push((b, i + 1));
            if !seen[s as usize] {
                seen[s as usize] = true;
                stack.push((s as usize, 0));
            }
        } else {
            order.push(b);
        }
    }
    let mut number = vec![0usize; n];
    for (i, &b) in order.iter().enumerate() {
        number[b] = i;
    }
    let mut idom = vec![usize::MAX; n];
    idom[0] = 0;
    let mut changed = true;
    let mut passes = 0;
    while changed {
        changed = false;
        passes += 1;
        if passes > MAX_PASSES {
            return None;
        }
        for &b in order.iter().rev().filter(|&&b| b != 0) {
            *work = work.checked_sub(1 + preds[b].len() as u64)?;
            let mut new = usize::MAX;
            for &p in &preds[b] {
                let mut p = p as usize;
                if idom[p] == usize::MAX {
                    continue;
                }
                if new != usize::MAX {
                    // Walk both up to their common ancestor.
                    while p != new {
                        while number[p] < number[new] {
                            *work = work.checked_sub(1)?;
                            p = idom[p];
                        }
                        while number[new] < number[p] {
                            *work = work.checked_sub(1)?;
                            new = idom[new];
                        }
                    }
                }
                new = p;
            }
            if idom[b] != new {
                idom[b] = new;
                changed = true;
            }
        }
    }
    // Number the dominator tree.
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &b in order.iter().filter(|&&b| b != 0) {
        children[idom[b]].push(b);
    }
    let mut dom = Dom { pre: vec![UNREACHABLE; n], post: vec![UNREACHABLE; n] };
    let mut clock = 0;
    let mut stack = vec![(0usize, 0usize)];
    dom.pre[0] = 0;
    while let Some((b, i)) = stack.pop() {
        clock += 1;
        if let Some(&c) = children[b].get(i) {
            stack.push((b, i + 1));
            dom.pre[c] = clock;
            stack.push((c, 0));
        } else {
            dom.post[b] = clock;
        }
    }
    Some(dom)
}
