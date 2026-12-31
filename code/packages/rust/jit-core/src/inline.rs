//! Leaf-only inlining of user-function `call` (P0 #24494, slice C1).
//!
//! Backends with a real calling convention (`supports_call == true`:
//! x86_64, aarch64, riscv) lower `call` themselves and never see this
//! pass. Every other backend used to refuse any function containing a
//! `call` — i.e. every multi-call `main` — and silently run the
//! interpreter. This pass splices leaf-callee bodies into the caller
//! before optimisation, so those functions compile.
//!
//! ## Rules (each refusal keeps the `call`, i.e. today's fallback)
//!
//! - Only **leaf** callees inline: a callee whose body contains a
//!   `call` is left alone. Recursion — direct or mutual — is non-leaf
//!   by construction, so inlining always terminates (no depth counter
//!   needed) and the pass is a single top-level sweep.
//! - Size cap ([`MAX_INLINE_INSTRS`]): bigger callees stay calls.
//! - Arity must match exactly; a missing callee stays a call.
//! - Parameters bind **by value**: the prologue copies each argument
//!   into a fresh hidden variable, so a body that assigns its params
//!   cannot alias caller state.
//! - Label/var shadowing: a callee label sharing a parameter's name
//!   refuses (a jump target must never resolve to a parameter copy).
//!
//! `ret_*` becomes a store to the caller's destination plus a jump to
//! the splice end (early returns work); `ret_void` and dest-less calls
//! just jump. A callee that falls off its end falls through into the
//! caller — the same shape as the source.

use std::collections::HashSet;

use interpreter_ir::IIRModule;

use crate::cir::{CIRInstr, CIROperand};
use crate::specialise::specialise;

/// Callee bodies above this many CIR instructions stay calls.
///
/// The Nib corpus leaves (arithmetic helpers, void helpers) are a
/// handful of instructions; anything bigger is rare enough that the
/// interpreter tier is the right home for it until real frames land.
pub const MAX_INLINE_INSTRS: usize = 64;

/// Splice every inlinable `call` in `caller`. Pure: the input is only
/// read, the module only consulted, and every refusal returns the
/// original instruction untouched.
pub(crate) fn inline_leaf_calls(
    caller: &[CIRInstr],
    module: &IIRModule,
    min_observations: u32,
) -> Vec<CIRInstr> {
    let mut out: Vec<CIRInstr> = Vec::with_capacity(caller.len());
    let mut site: usize = 0;
    for instr in caller {
        match try_inline(instr, module, min_observations, site) {
            Some(spliced) => {
                out.extend(spliced);
                site = site.saturating_add(1);
            }
            None => out.push(instr.clone()),
        }
    }
    out
}

/// Inline one `call`, or `None` when any rule refuses.
fn try_inline(
    instr: &CIRInstr,
    module: &IIRModule,
    min_observations: u32,
    site: usize,
) -> Option<Vec<CIRInstr>> {
    if instr.op != "call" {
        return None;
    }
    let mut srcs = instr.srcs.iter();
    let callee_name = srcs.next()?.as_var()?;
    let args: Vec<&CIROperand> = srcs.collect();
    let callee = module.get_function(callee_name)?;
    if args.len() != callee.params.len() {
        return None;
    }
    // The PR5b raw-bytes gate in `compile_fn` scans the caller's IIR
    // only; a callee smuggling `Bytes` would bypass the authoritative
    // check (downstream refusal keeps it fail-closed today, but the
    // gate must see the whole inlined body). Refuse before specialising.
    if callee
        .instructions
        .iter()
        .flat_map(|i| i.srcs.iter())
        .any(|op| matches!(op, interpreter_ir::Operand::Bytes(_)))
    {
        return None;
    }
    let body = specialise(callee, min_observations);
    if body.len() > MAX_INLINE_INSTRS || body.iter().any(|i| i.op == "call") {
        return None;
    }
    // A label sharing a parameter's name would capture jumps: refuse.
    // (Pathological — labels and params share no namespace discipline —
    // but the check is one scan and the refusal is today's behaviour.)
    let params: HashSet<&str> = callee.params.iter().map(|(n, _)| n.as_str()).collect();
    for i in &body {
        if i.op != "label" {
            continue;
        }
        let Some(name) = i.srcs.first().and_then(|s| s.as_var()) else {
            continue;
        };
        // A jump target sharing a parameter's name would resolve to the
        // parameter copy after renaming: refuse. A target literally
        // named `end` would land exactly on the splice-end label below:
        // refuse that too (unreachable via Nib's generated labels, but
        // the check is one comparison and the refusal is free).
        if params.contains(name) || name == "end" {
            return None;
        }
    }

    let prefix = format!("__inl{site}__{callee_name}__");
    let end = format!("{prefix}end");
    // By-value prologue: each parameter gets a fresh copy.
    let copies: Vec<String> = callee
        .params
        .iter()
        .enumerate()
        .map(|(i, _)| format!("{prefix}p{i}"))
        .collect();
    let mut spliced: Vec<CIRInstr> = Vec::with_capacity(body.len() + copies.len() + 2);
    for (copy, arg) in copies.iter().zip(args.iter()) {
        spliced.push(CIRInstr::new(
            "mov",
            Some(copy),
            vec![(*arg).clone()],
            "any",
        ));
    }
    let rename = |name: &str| -> String {
        if let Some(i) = callee.params.iter().position(|(n, _)| n == name) {
            copies[i].clone()
        } else {
            format!("{prefix}{name}")
        }
    };
    let map_operand = |op: &CIROperand| -> CIROperand {
        match op {
            CIROperand::Var(v) => CIROperand::Var(rename(v)),
            other => other.clone(),
        }
    };
    for c in &body {
        if c.op == "ret_void" || c.op.starts_with("ret_") {
            // A value return stores into the caller's destination; a
            // void return (or a dest-less call) stores nothing. Either
            // way control jumps to the splice end (early returns work).
            if c.op != "ret_void" {
                if let (Some(dst), Some(first)) = (instr.dest.as_deref(), c.srcs.first()) {
                    spliced.push(CIRInstr::new(
                        "mov",
                        Some(dst),
                        vec![map_operand(first)],
                        c.ty.clone(),
                    ));
                }
            }
            spliced.push(CIRInstr::new(
                "jmp",
                None::<&str>,
                vec![CIROperand::Var(end.clone())],
                "void",
            ));
            continue;
        }
        // Preserve `deopt_to`: a spliced `type_assert` guard must still
        // satisfy `is_type_guard()` — dropping it would silently
        // eliminate the guard for backends that lower it.
        let mut spliced_instr = CIRInstr::new(
            c.op.clone(),
            c.dest.as_deref().map(rename),
            c.srcs.iter().map(map_operand).collect(),
            c.ty.clone(),
        );
        spliced_instr.deopt_to = c.deopt_to;
        spliced.push(spliced_instr);
    }
    spliced.push(CIRInstr::new(
        "label",
        None::<&str>,
        vec![CIROperand::Var(end)],
        "void",
    ));
    Some(spliced)
}

#[cfg(test)]
mod tests {
    use super::*;
    use interpreter_ir::{IIRFunction, IIRInstr, Operand};

    fn iir_fn(
        name: &str,
        params: Vec<(&str, &str)>,
        ret: &str,
        instrs: Vec<IIRInstr>,
    ) -> IIRFunction {
        IIRFunction::new(
            name,
            params
                .into_iter()
                .map(|(n, t)| (n.to_string(), t.to_string()))
                .collect(),
            ret,
            instrs,
        )
    }

    fn leaf_double() -> (IIRModule, Vec<CIRInstr>) {
        // double(x) = x + x; main calls double(v).
        let double = iir_fn(
            "double",
            vec![("x", "u8")],
            "u8",
            vec![
                IIRInstr::new(
                    "add",
                    Some("r".into()),
                    vec![Operand::Var("x".into()), Operand::Var("x".into())],
                    "u8",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(double);
        let caller = vec![CIRInstr::new(
            "call",
            Some("r"),
            vec![
                CIROperand::Var("double".into()),
                CIROperand::Var("v".into()),
            ],
            "u8",
        )];
        (module, caller)
    }

    fn has_call(cir: &[CIRInstr]) -> bool {
        cir.iter().any(|i| i.op == "call")
    }

    #[test]
    fn leaf_call_splices_and_binds_by_value() {
        let (module, caller) = leaf_double();
        let out = inline_leaf_calls(&caller, &module, 0);
        assert!(!has_call(&out), "call is gone");
        // Prologue copies the argument into a fresh hidden variable —
        // never an alias of the caller's `v`.
        let prologue = &out[0];
        assert_eq!(prologue.op, "mov");
        let copy = prologue.dest.as_deref().expect("prologue writes a copy");
        assert_ne!(copy, "v");
        assert_eq!(prologue.srcs, vec![CIROperand::Var("v".into())]);
        // The body adds the copy to itself (not `v` to itself).
        assert!(out.iter().any(|i| i.op == "add_u8"
            && i.srcs == vec![CIROperand::Var(copy.into()), CIROperand::Var(copy.into())]));
        // The return stores into the caller's destination, then jumps
        // to the splice-end label, which closes the splice.
        assert!(out
            .iter()
            .any(|i| i.op == "mov" && i.dest.as_deref() == Some("r")));
        assert!(out.iter().any(|i| i.op == "jmp"));
        assert!(out.iter().any(|i| i.op == "label"));
    }

    #[test]
    fn missing_callee_stays_a_call() {
        let module = IIRModule::new("test", "test");
        let caller = vec![CIRInstr::new(
            "call",
            Some("r"),
            vec![CIROperand::Var("ghost".into())],
            "u8",
        )];
        let out = inline_leaf_calls(&caller, &module, 0);
        assert!(has_call(&out));
    }

    #[test]
    fn arity_mismatch_stays_a_call() {
        let (module, _) = leaf_double();
        // double takes one parameter; two arguments refuse.
        let caller = vec![CIRInstr::new(
            "call",
            Some("r"),
            vec![
                CIROperand::Var("double".into()),
                CIROperand::Var("v".into()),
                CIROperand::Int(1),
            ],
            "u8",
        )];
        let out = inline_leaf_calls(&caller, &module, 0);
        assert!(has_call(&out));
    }

    #[test]
    fn oversize_callee_stays_a_call() {
        let mut instrs = Vec::new();
        for n in 0..70i64 {
            instrs.push(IIRInstr::new(
                "const",
                Some(format!("c{n}")),
                vec![Operand::Int(n)],
                "u8",
            ));
        }
        instrs.push(IIRInstr::new(
            "ret",
            None,
            vec![Operand::Var("c0".into())],
            "u8",
        ));
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(iir_fn("big", vec![], "u8", instrs));
        let caller = vec![CIRInstr::new(
            "call",
            Some("r"),
            vec![CIROperand::Var("big".into())],
            "u8",
        )];
        let out = inline_leaf_calls(&caller, &module, 0);
        assert!(has_call(&out));
    }

    #[test]
    fn label_shadowing_a_param_refuses() {
        // A jump target named `x` where `x` is also a parameter: the
        // rename would capture the jump, so the call stays.
        let callee = iir_fn(
            "shadow",
            vec![("x", "u8")],
            "u8",
            vec![
                IIRInstr::new("label", None, vec![Operand::Var("x".into())], "void"),
                IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(callee);
        let caller = vec![CIRInstr::new(
            "call",
            Some("r"),
            vec![
                CIROperand::Var("shadow".into()),
                CIROperand::Var("v".into()),
            ],
            "u8",
        )];
        let out = inline_leaf_calls(&caller, &module, 0);
        assert!(has_call(&out));
    }

    #[test]
    fn end_label_refuses() {
        // A jump target literally named `end` would land exactly on the
        // splice-end label; the call stays.
        let callee = iir_fn(
            "ender",
            vec![],
            "u8",
            vec![
                IIRInstr::new("label", None, vec![Operand::Var("end".into())], "void"),
                IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(callee);
        let caller = vec![CIRInstr::new(
            "call",
            Some("r"),
            vec![CIROperand::Var("ender".into())],
            "u8",
        )];
        let out = inline_leaf_calls(&caller, &module, 0);
        assert!(has_call(&out));
    }

    #[test]
    fn raw_bytes_callee_refuses_before_specialising() {
        // A callee smuggling a raw-bytes literal must not reach the
        // backend past the caller's PR5b gate; the call stays.
        let callee = iir_fn(
            "raw",
            vec![],
            "u8",
            vec![IIRInstr::new(
                "const",
                Some("r".into()),
                vec![Operand::Bytes(vec![0xFF])],
                "u8",
            )],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(callee);
        let caller = vec![CIRInstr::new(
            "call",
            Some("r"),
            vec![CIROperand::Var("raw".into())],
            "u8",
        )];
        let out = inline_leaf_calls(&caller, &module, 0);
        assert!(has_call(&out));
    }

    #[test]
    fn dest_less_call_drops_the_value() {
        let (module, _) = leaf_double();
        // A statement-position call to a value function: the value has
        // nowhere to go, but the splice (and its jump) still lands.
        let caller = vec![CIRInstr::new(
            "call",
            None::<&str>,
            vec![
                CIROperand::Var("double".into()),
                CIROperand::Var("v".into()),
            ],
            "void",
        )];
        let out = inline_leaf_calls(&caller, &module, 0);
        assert!(!has_call(&out));
        assert!(out.iter().any(|i| i.op == "jmp"));
        assert!(out.iter().any(|i| i.op == "label"));
    }

    #[test]
    fn explicit_ret_void_splices_to_jump_and_label() {
        let callee = iir_fn(
            "voided",
            vec![],
            "void",
            vec![IIRInstr::new("ret_void", None, vec![], "void")],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(callee);
        let caller = vec![CIRInstr::new(
            "call",
            None::<&str>,
            vec![CIROperand::Var("voided".into())],
            "void",
        )];
        let out = inline_leaf_calls(&caller, &module, 0);
        assert!(!has_call(&out));
        assert_eq!(out.len(), 2, "just the jump and its label: {out:?}");
        assert_eq!(out[0].op, "jmp");
        assert_eq!(out[1].op, "label");
    }
}
