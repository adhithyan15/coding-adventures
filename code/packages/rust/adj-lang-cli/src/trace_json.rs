//! JSON projections shared by the answer and verifier commands.

use crate::{esc, query_echo};
use logic_engine::{KnowledgeBase, Provenance, TrustTier};

/// Emit an f64 as a JSON number, or `null` for non-finite (e.g. an infinite
/// single-hypothesis margin) — JSON has no Infinity.
pub fn jnum(x: f64) -> String {
    if x.is_finite() {
        format!("{}", x)
    } else {
        "null".to_string()
    }
}

pub fn exact_operand_json(
    name: &str,
    exact: &Option<logic_engine::compute::ExactRational>,
) -> String {
    exact.as_ref().map_or_else(String::new, |value| {
        format!(
            ",\"{}_exact\":{{\"num\":\"{}\",\"den\":\"{}\"}}",
            name,
            value.numerator(),
            value.denominator()
        )
    })
}

/// Render a compute derivation tree — **how** a `let`/formula value was
/// actually calculated, step by arithmetic step.
///
/// # Why this matters more than it looks
///
/// The engine has always built this tree. It builds one for *every* `let` and
/// every formula application, and until now it was **discarded at the JSON
/// boundary**: the CLI printed the final number and its dimension, and the
/// record of how that number came to be was dropped on the floor. So a reader
/// could see `bmi = 22.86` and its citation, but could not see that it was
/// `70 / (1.75 ^ 2)`, nor which observed facts supplied the 70 and the 1.75.
///
/// The leaves are the important part. A `Leaf` carries a real `FactId`, so it
/// resolves to that fact's `source`/`locator`/`trust` — which means **an
/// arithmetic result is traceable all the way down to bytes**, one operand at a
/// time. That bridge already existed in the engine; this function is what
/// finally lets anyone outside the process walk across it.
///
/// Node kinds, and what each asserts:
/// - `leaf`   — identifies the observed fact by citation, or by ID when the
///   caller already reports each input fact and its citation separately.
/// - `ref`    — points at another named derived value; its own tree explains it.
/// - `lit`    — a constant written in the formula; asserts nothing new.
/// - `op`     — arithmetic over operands; asserts nothing new, and is honest
///   because its operands are (§E.3: a step that computes over already-cited
///   inputs quotes nothing — its justification is its operands').
pub fn derivation_tree_json(
    node: &logic_engine::compute::DerivationNode,
    kb: Option<&KnowledgeBase>,
) -> String {
    use logic_engine::compute::DerivationNode as D;
    match node {
        D::Leaf {
            slot,
            value,
            fact_id,
        } => {
            let evidence = match kb {
                Some(kb) => kb
                    .fact(*fact_id)
                    .map(|f| prov(&f.provenance))
                    .unwrap_or_else(|| UNRESOLVED_PROV.to_string()),
                None => format!("\"fact_id\":{}", fact_id.0),
            };
            format!(
                "{{\"node\":\"leaf\",\"slot\":\"{}\",\"value\":{},{}}}",
                esc(slot),
                jnum(*value),
                evidence
            )
        }
        D::DerivedRef { name, value } => format!(
            "{{\"node\":\"ref\",\"name\":\"{}\",\"value\":{}}}",
            esc(name),
            jnum(*value)
        ),
        D::Lit { value } => format!("{{\"node\":\"lit\",\"value\":{}}}", jnum(*value)),
        D::Op {
            op,
            operands,
            result,
            real,
        } => {
            let kids: Vec<String> = operands
                .iter()
                .map(|o| derivation_tree_json(o, kb))
                .collect();
            // NUM-7: an additive audit companion, present only for a square root of an exact
            // base. Absent for every other op, including a sqrt whose base had no exact sidecar.
            let real_json = match real {
                Some(rc) => format!(
                    ",\"real\":{{\"precision_bits\":{},\"mode\":\"{}\",\"value\":\"{}\"}}",
                    rc.value.precision_bits(),
                    rounding_mode_name(rc.mode),
                    esc(&rc
                        .value
                        .to_decimal_string()
                        .unwrap_or_else(|| rc.value.to_f64().to_string())),
                ),
                None => String::new(),
            };
            format!(
                "{{\"node\":\"op\",\"op\":\"{}\",\"value\":{},\"operands\":[{}]{}}}",
                esc(op.symbol()),
                jnum(*result),
                kids.join(","),
                real_json
            )
        }
        // A `round_to(x, n)` narrowing (NUM-6a): the audit exposes the precision,
        // the rounding mode, the rounded `value`, and the operand subtree it
        // narrowed — so a checker can re-round the operand's exact value under the
        // recorded mode and confirm the rendering (ADJ-NUMERIC-SUBSTRATE §4.3).
        D::Round {
            spec,
            mode,
            operand,
            operand_exact: _,
            result,
        } => {
            // The precision field names the KIND of narrowing: `places` for
            // `round_to` (decimal places), `sig_figures` for `round_sig`.
            let precision = match spec {
                logic_engine::compute::RoundSpec::Places(p) => format!("\"places\":{p}"),
                logic_engine::compute::RoundSpec::SigFigures(n) => {
                    format!("\"sig_figures\":{n}")
                }
            };
            format!(
                "{{\"node\":\"round\",{},\"mode\":\"{}\",\"value\":{},\"operand\":{}}}",
                precision,
                rounding_mode_name(*mode),
                jnum(*result),
                derivation_tree_json(operand, kb)
            )
        }
        // A `to_scientific(x, figures)` rendering (NUM-6c): the audit exposes the
        // significant-figure count, the rounding mode, the `rendered` boundary string,
        // the narrowed numeric `value`, and the operand subtree it narrowed — so a
        // checker can re-narrow the operand's exact value to `figures` significant
        // figures and confirm the rendered form (ADJ-NUMERIC-SUBSTRATE §4.3).
        D::ToScientific {
            figures,
            mode,
            rendered,
            operand,
            operand_exact: _,
            result,
        } => format!(
            "{{\"node\":\"to_scientific\",\"figures\":{},\"mode\":\"{}\",\"rendered\":\"{}\",\"value\":{},\"operand\":{}}}",
            figures,
            rounding_mode_name(*mode),
            esc(rendered),
            jnum(*result),
            derivation_tree_json(operand, kb)
        ),
        // A `to_percent(x, places)` rendering (NUM-6c): the audit exposes the decimal-place
        // count, the rounding mode, the `rendered` `d.dd%` string, the narrowed numeric
        // `value` (the fraction the percentage denotes), and the operand subtree — so a
        // checker can re-scale and re-round the operand's exact value and confirm the
        // rendered form (ADJ-NUMERIC-SUBSTRATE §4.3).
        D::ToPercent {
            places,
            mode,
            rendered,
            operand,
            operand_exact: _,
            result,
        } => format!(
            "{{\"node\":\"to_percent\",\"places\":{},\"mode\":\"{}\",\"rendered\":\"{}\",\"value\":{},\"operand\":{}}}",
            places,
            rounding_mode_name(*mode),
            esc(rendered),
            jnum(*result),
            derivation_tree_json(operand, kb)
        ),
        // A `to_currency(x, code, places)` rendering (NUM-6c): the audit exposes the currency
        // code, the decimal-place count, the rounding mode, the `rendered` `CODE d.dd` string,
        // the narrowed numeric `value` (the rounded amount), and the operand subtree — so a
        // checker can re-round the operand's exact value and confirm the rendered form
        // (ADJ-NUMERIC-SUBSTRATE §4.3).
        D::ToCurrency {
            code,
            places,
            mode,
            rendered,
            operand,
            operand_exact: _,
            result,
        } => format!(
            "{{\"node\":\"to_currency\",\"code\":\"{}\",\"places\":{},\"mode\":\"{}\",\"rendered\":\"{}\",\"value\":{},\"operand\":{}}}",
            esc(code),
            places,
            rounding_mode_name(*mode),
            esc(rendered),
            jnum(*result),
            derivation_tree_json(operand, kb)
        ),
    }
}

/// The stable JSON spelling of a rounding mode for the audit trail — a checker
/// keys off these, so they are fixed identifiers, not `Debug`.
fn rounding_mode_name(mode: logic_engine::RoundingMode) -> &'static str {
    use logic_engine::RoundingMode as M;
    match mode {
        M::Down => "down",
        M::Up => "up",
        M::Floor => "floor",
        M::Ceiling => "ceiling",
        M::HalfUp => "half_up",
        M::HalfDown => "half_down",
        M::HalfEven => "half_even",
    }
}

fn trust(t: &TrustTier) -> &'static str {
    match t {
        TrustTier::Consensus => "consensus",
        TrustTier::Authoritative => "authoritative",
        TrustTier::Empirical => "empirical",
        TrustTier::Inferred => "inferred",
        TrustTier::Unattributed => "unattributed",
    }
}

/// The `"source"/"locator"/"trust"/"corroborations"` fields of a clause's
/// provenance. `corroborations` (ADJ-A9) is an array of co-equal citations for
/// the same fact — empty in the common single-citation case.
pub fn prov(p: &Provenance) -> String {
    let loc = match &p.locator {
        Some(l) => format!("\"{}\"", query_echo(l)),
        None => "null".to_string(),
    };
    let corro = p
        .corroborations
        .iter()
        .map(|c| {
            format!(
                "{{\"source\":\"{}\",\"locator\":\"{}\"}}",
                query_echo(&c.source),
                query_echo(&c.locator)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    // #14979: the pinned verbatim span rides with its citation — omitted
    // entirely when the clause carries none, so quoteless output stays
    // byte-for-byte unchanged.
    let quote = match (p.quote.text(), p.quote.byte_offset()) {
        (Some(text), Some(at)) => {
            format!(
                ",\"quote\":{{\"text\":\"{}\",\"byte_offset\":{at}}}",
                query_echo(text)
            )
        }
        (Some(text), None) => format!(",\"quote\":{{\"text\":\"{}\"}}", query_echo(text)),
        (None, _) => String::new(),
    };
    let snapshot = match &p.snapshot {
        Some(h) => format!(",\"snapshot\":\"{}\"", h.as_hex()),
        None => String::new(),
    };
    format!(
        "\"source\":\"{}\",\"locator\":{},\"trust\":\"{}\",\"corroborations\":[{corro}]{quote}{snapshot}",
        query_echo(&p.source),
        loc,
        trust(&p.trust_tier),
    )
}

/// The provenance rendered for a step whose clause could not be resolved in the
/// KB. This should not happen — a step names a clause the engine just used —
/// but if it ever does, the trail must say "unattributed", never invent one.
pub const UNRESOLVED_PROV: &str =
    "\"source\":\"\",\"locator\":null,\"trust\":\"unattributed\",\"corroborations\":[]";
