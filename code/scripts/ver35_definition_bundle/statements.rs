//! Typed statement categories share the parent's final compiler context.
//!
//! Category names do not project operand/place/type or implicit effects.
//! Every count is bounded before collection; late context drift must be refused
//! by the independent receiver rather than repaired with foreign numeric IDs.
use super::*;

fn statement_rvalue_tag(value: &rustc_middle::mir::Rvalue<'_>) -> &'static str {
    use rustc_middle::mir::Rvalue;
    match value {
        Rvalue::Use(..) => "use",
        Rvalue::Repeat(..) => "repeat",
        Rvalue::Ref(..) => "ref",
        Rvalue::ThreadLocalRef(..) => "thread-local-ref",
        Rvalue::RawPtr(..) => "raw-ptr",
        Rvalue::Cast(..) => "cast",
        Rvalue::BinaryOp(..) => "binary-op",
        Rvalue::UnaryOp(..) => "unary-op",
        Rvalue::Discriminant(..) => "discriminant",
        Rvalue::Aggregate(..) => "aggregate",
        Rvalue::CopyForDeref(..) => "copy-for-deref",
        Rvalue::WrapUnsafeBinder(..) => "wrap-unsafe-binder",
        Rvalue::Reborrow(..) => "reborrow",
    }
}

fn statement_category_row(
    value: &rustc_middle::mir::StatementKind<'_>,
    index: usize,
    locals: usize,
) -> Result<String, Refusal> {
    use rustc_middle::mir::{NonDivergingIntrinsic, StatementKind};
    let mut rvalue = "null".to_owned();
    let mut intrinsic = "null".to_owned();
    let mut local = "null".to_owned();
    let kind = match value {
        StatementKind::Assign(pair) => {
            rvalue = format!("\"{}\"", statement_rvalue_tag(&pair.1));
            "assign"
        }
        StatementKind::FakeRead(..) => "fake-read",
        StatementKind::SetDiscriminant { .. } => "set-discriminant",
        StatementKind::StorageLive(number) | StatementKind::StorageDead(number) => {
            if number.as_usize() >= locals {
                return Err(Refusal::Premise);
            }
            local = number.as_u32().to_string();
            if matches!(value, StatementKind::StorageLive(_)) {
                "storage-live"
            } else {
                "storage-dead"
            }
        }
        StatementKind::PlaceMention(..) => "place-mention",
        StatementKind::AscribeUserType(..) => "ascribe-user-type",
        StatementKind::Coverage(..) => "coverage",
        StatementKind::Intrinsic(inner) => {
            let tag = match inner.as_ref() {
                NonDivergingIntrinsic::Assume(..) => "assume",
                NonDivergingIntrinsic::CopyNonOverlapping(..) => "copy-non-overlapping",
            };
            intrinsic = format!("\"{tag}\"");
            "intrinsic"
        }
        StatementKind::ConstEvalCounter => "const-eval-counter",
        StatementKind::Nop => "nop",
        StatementKind::BackwardIncompatibleDropHint { .. } => "backward-incompatible-drop-hint",
    };
    Ok(format!("{{\"index\":{index},\"intrinsic\":{intrinsic},\"kind\":\"{kind}\",\"local\":{local},\"rvalue\":{rvalue}}}"))
}

pub(super) fn projection(tcx: TyCtxt<'_>, crate_name: &'static str) -> Result<String, Refusal> {
    let keys = tcx.mir_keys(());
    if keys.len() > MAX_ROWS as usize {
        return Err(Refusal::DefinitionBudget);
    }
    let mut keys: Vec<_> = keys.iter().copied().collect();
    keys.sort_by_key(|key| key.local_def_index.as_u32());
    let mut bodies = Vec::new();
    let (mut total_locals, mut total_blocks, mut total_statements, mut wire_bytes) =
        (0_usize, 0_usize, 0_usize, 0_usize);
    for key in keys {
        if !matches!(tcx.def_kind(key), DefKind::Fn | DefKind::AssocFn) {
            continue;
        }
        // All statement queries occur before the final combined context.
        // The independent receiver rejects any subsequent snapshot drift.
        let body = tcx.optimized_mir(key.to_def_id());
        let local_count = body.local_decls.len();
        total_locals += local_count;
        total_blocks += body.basic_blocks.len();
        if body.tainted_by_errors.is_some()
            || body.basic_blocks.is_empty()
            || local_count == 0
            || local_count > 4096
            || total_locals > 65536
            || total_blocks > 2048
        {
            return Err(Refusal::Premise);
        }
        let mut blocks = Vec::new();
        for (index, block) in body.basic_blocks.iter_enumerated() {
            total_statements += block.statements.len();
            if total_statements > 65536 {
                return Err(Refusal::Premise);
            }
            let mut rows = Vec::new();
            for (number, statement) in block.statements.iter().enumerate() {
                let row = statement_category_row(&statement.kind, number, local_count)?;
                wire_bytes += row.len() + 1;
                if wire_bytes > MAX_BYTES {
                    return Err(Refusal::Premise);
                }
                rows.push(row);
            }
            let index = index.as_u32();
            let record = format!(
                "{{\"index\":{index},\"statements\":[{rows}]}}",
                rows = rows.join(",")
            );
            wire_bytes += record.len() - rows.iter().map(String::len).sum::<usize>() + 1;
            if wire_bytes > MAX_BYTES {
                return Err(Refusal::Premise);
            }
            blocks.push(record);
        }
        let owner = key.local_def_index.as_u32();
        let record = format!(
            "{{\"blocks\":[{blocks}],\"local_count\":{local_count},\"owner\":{owner}}}",
            blocks = blocks.join(",")
        );
        wire_bytes += record.len() - blocks.iter().map(String::len).sum::<usize>() + 1;
        if wire_bytes > MAX_BYTES {
            return Err(Refusal::Premise);
        }
        bodies.push(record);
    }
    // Never substitute a callee/import snapshot from another invocation.
    let nested = callee_import_context(tcx, crate_name)?;
    let nested = nested.strip_suffix('\n').ok_or(Refusal::Premise)?;
    let output = format!(
        concat!(
            "{{\"bodies\":[{bodies}],\"capability_verdict\":\"not-evaluated\",",
            "\"context\":{nested},\"context_relation\":\"single-compiler-context-data\",",
            "\"eligibility\":\"not-evaluated\",\"profile\":\"core-alloc-v1\",",
            "\"schema\":\"ver35-mir-statement-categories-v1\",",
            "\"scope\":\"local-function-and-associated-function-statement-categories\",",
            "\"semantic_completeness\":\"not-established\"}}\n"
        ),
        bodies = bodies.join(","),
        nested = nested
    );
    if output.len() > MAX_BYTES {
        return Err(Refusal::Premise);
    }
    Ok(output)
}
