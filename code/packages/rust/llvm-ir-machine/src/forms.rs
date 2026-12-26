//! The committed table of instruction forms the machine models (LANG110
//! SM12). `tests/forms.rs` fails if this table and the set of tested forms
//! differ (SM22).

use crate::ir::{BinOp, CastOp, FBinOp, FCmp, ICmp, Op};

/// Every modelled instruction form.
pub const FORMS: &[&str] = &[
    "add", "sub", "mul", "udiv", "sdiv", "urem", "srem", "shl", "lshr", "ashr", "and", "or",
    "xor", "fadd", "fsub", "fmul", "fdiv", "frem", "fneg", "icmp eq", "icmp ne", "icmp slt",
    "icmp sle", "icmp sgt", "icmp sge", "icmp ult", "icmp ule", "icmp ugt", "icmp uge",
    "fcmp oeq", "fcmp one", "fcmp olt", "fcmp ole", "fcmp ogt", "fcmp oge", "trunc", "zext",
    "sext", "bitcast", "ptrtoint", "inttoptr", "sitofp", "fptosi", "alloca", "load", "store",
    "getelementptr", "getelementptr inbounds", "select", "phi", "extractvalue", "call", "br",
    "br i1", "ret", "ret void", "unreachable",
];

/// The table row an instruction belongs to.
pub fn form_name(op: &Op) -> &'static str {
    match op {
        Op::Bin { op, .. } => match op {
            BinOp::Add => "add",
            BinOp::Sub => "sub",
            BinOp::Mul => "mul",
            BinOp::UDiv => "udiv",
            BinOp::SDiv => "sdiv",
            BinOp::URem => "urem",
            BinOp::SRem => "srem",
            BinOp::Shl => "shl",
            BinOp::LShr => "lshr",
            BinOp::AShr => "ashr",
            BinOp::And => "and",
            BinOp::Or => "or",
            BinOp::Xor => "xor",
        },
        Op::FBin { op, .. } => match op {
            FBinOp::Add => "fadd",
            FBinOp::Sub => "fsub",
            FBinOp::Mul => "fmul",
            FBinOp::Div => "fdiv",
            FBinOp::Rem => "frem",
        },
        Op::FNeg { .. } => "fneg",
        Op::ICmp { pred, .. } => match pred {
            ICmp::Eq => "icmp eq",
            ICmp::Ne => "icmp ne",
            ICmp::Slt => "icmp slt",
            ICmp::Sle => "icmp sle",
            ICmp::Sgt => "icmp sgt",
            ICmp::Sge => "icmp sge",
            ICmp::Ult => "icmp ult",
            ICmp::Ule => "icmp ule",
            ICmp::Ugt => "icmp ugt",
            ICmp::Uge => "icmp uge",
        },
        Op::FCmp { pred, .. } => match pred {
            FCmp::Oeq => "fcmp oeq",
            FCmp::One => "fcmp one",
            FCmp::Olt => "fcmp olt",
            FCmp::Ole => "fcmp ole",
            FCmp::Ogt => "fcmp ogt",
            FCmp::Oge => "fcmp oge",
        },
        Op::Cast { op, .. } => match op {
            CastOp::Trunc => "trunc",
            CastOp::Zext => "zext",
            CastOp::Sext => "sext",
            CastOp::Bitcast => "bitcast",
            CastOp::PtrToInt => "ptrtoint",
            CastOp::IntToPtr => "inttoptr",
            CastOp::SiToFp => "sitofp",
            CastOp::FpToSi => "fptosi",
        },
        Op::Alloca { .. } => "alloca",
        Op::Load { .. } => "load",
        Op::Store { .. } => "store",
        Op::Gep { inbounds: false, .. } => "getelementptr",
        Op::Gep { inbounds: true, .. } => "getelementptr inbounds",
        Op::Select { .. } => "select",
        Op::Phi { .. } => "phi",
        Op::ExtractValue { .. } => "extractvalue",
        Op::Call { .. } => "call",
        Op::Br { .. } => "br",
        Op::CondBr { .. } => "br i1",
        Op::Ret { value: Some(_) } => "ret",
        Op::Ret { value: None } => "ret void",
        Op::Unreachable => "unreachable",
    }
}
