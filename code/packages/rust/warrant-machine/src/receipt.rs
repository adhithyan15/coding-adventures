//! # The receipt of a document: `gen` and `check`
//!
//! A receipt is `<document stem>.receipt` beside the `.warrant`: a short header, then the rows
//! of every `refines` claim in `hw_proof` receipt row text, deterministic byte for byte.
//!
//! ```text
//!   warrant-machine-receipt 1
//!   chip <stem>
//!   document warrant:<sha256 of the bytes>
//!   budget conflicts <n> check-work <n> refine-ands <n>
//!   assumes <ids>
//!   <one row per line>
//! ```
//!
//! `check` recomputes **everything from the document**: it parses, checks, blasts, solves,
//! re-runs `drat-check` on every certificate, renders the rows and compares bytes. It trusts no
//! line of the committed file. Any difference, a missing line or an extra one, fails.
//! (A receipt stores no certificate, so there is nothing stored to re-check.)

use crate::diag::Diagnostic;
use crate::discharge::{discharge_checked, ClaimReport, ASSUMPTIONS};
use crate::limits::DischargeLimits;
use crate::load::with_document;
use coding_adventures_sha256::sha256_hex;
use hw_proof::Rung;

/// The first line of a receipt.
pub const HEADER: &str = "warrant-machine-receipt 1";

/// A generated receipt and the report of each claim.
#[derive(Debug)]
pub struct Generated {
    /// The receipt text.
    pub text: String,
    /// `(claim, report)`, in claim-name order.
    pub claims: Vec<(String, ClaimReport)>,
}

/// Refuse a stem that could not be a chip name in a receipt (`[A-Za-z0-9_-]`, 1 to 64).
pub fn check_stem(stem: &str) -> Result<(), Diagnostic> {
    let ok = (1..=64).contains(&stem.len())
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(Diagnostic::new(
            "usage",
            "a document stem is 1 to 64 characters of letters, digits, `_` and `-`",
        ))
    }
}

/// Discharge every claim of `bytes` and write the receipt text. Any claim that fails means no
/// receipt.
pub fn generate(
    bytes: &[u8],
    stem: &str,
    limits: &DischargeLimits,
) -> Result<Generated, Diagnostic> {
    check_stem(stem)?;
    let sha = sha256_hex(bytes);
    let claims = with_document(bytes, |file, checked| {
        checked
            .refinements
            .keys()
            .map(|name| {
                discharge_checked(file, checked, name, &sha, limits, None)
                    .map(|r| (name.clone(), r))
            })
            .collect::<Result<Vec<_>, _>>()
    })??;
    let text = render(stem, &sha, limits, &claims)?;
    Ok(Generated { text, claims })
}

/// The receipt text of discharged `claims`. A receipt says `checked`: any claim at a weaker
/// rung, and no claim at all, means no receipt.
fn render(
    stem: &str,
    sha: &str,
    limits: &DischargeLimits,
    claims: &[(String, ClaimReport)],
) -> Result<String, Diagnostic> {
    if let Some((name, report)) = claims.iter().find(|(_, r)| r.rung != Rung::Checked) {
        return Err(Diagnostic::new(
            "receipt",
            format!(
                "claim `{name}` reached only the rung {}, not checked: there is no receipt for it",
                format!("{:?}", report.rung).to_lowercase()
            ),
        ));
    }
    if claims.is_empty() {
        return Err(Diagnostic::new(
            "receipt",
            "the document has no `refines` claim: there is nothing to put in a receipt",
        ));
    }
    let mut text = format!(
        "{HEADER}\nchip {stem}\ndocument warrant:{sha}\nbudget conflicts {} check-work {} refine-ands {}\nassumes {}\n",
        limits.hw.max_conflicts,
        limits.hw.max_check_work,
        limits.hw.max_refine_ands,
        ASSUMPTIONS.join(" ")
    );
    for (_, report) in claims {
        for row in &report.rows {
            let line = row
                .render()
                .map_err(|e| Diagnostic::new("W0821", format!("the engine cannot run: {e}")))?;
            text.push_str(line.trim_end_matches('\n'));
            text.push('\n');
        }
    }
    Ok(text)
}

/// Recompute the receipt of `bytes` and compare it with `committed`, byte for byte.
pub fn verify_receipt(
    bytes: &[u8],
    stem: &str,
    committed: &[u8],
    limits: &DischargeLimits,
) -> Result<Generated, Diagnostic> {
    let generated = generate(bytes, stem, limits)?;
    if generated.text.as_bytes() == committed {
        return Ok(generated);
    }
    let mut want = generated.text.as_bytes().split(|&b| b == b'\n');
    let mut got = committed.split(|&b| b == b'\n');
    let mut line = 1usize;
    let what = loop {
        match (want.next(), got.next()) {
            (Some(a), Some(b)) if a == b => line += 1,
            (Some(_), Some(_)) => break "differs from the recomputed row",
            (Some(_), None) => break "is missing",
            (None, _) => break "is extra",
        }
    };
    Err(Diagnostic::new(
        "receipt",
        format!("the committed receipt does not match: line {line} {what}"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_checked_claims_make_a_receipt() {
        let limits = DischargeLimits::default();
        let report = |rung| ClaimReport {
            rows: Vec::new(),
            controls: Vec::new(),
            rung,
            label: String::new(),
            assumptions: Vec::new(),
        };
        let claim = |name: &str, rung| (name.to_string(), report(rung));
        for weaker in [Rung::Tested, Rung::Bounded(4), Rung::Exhaustive] {
            let claims = [claim("a", Rung::Checked), claim("b", weaker)];
            let d = render("x", "0", &limits, &claims).unwrap_err();
            assert_eq!(d.code, "receipt");
            assert!(d.detail.contains("claim `b` reached only the rung"), "{d}");
            assert_eq!(hw_proof::labels::forbidden_word_in(&d.to_string()), None);
        }
        assert!(render("x", "0", &limits, &[]).is_err());
        let text = render("x", "0", &limits, &[claim("a", Rung::Checked)]).unwrap();
        assert!(text.starts_with(HEADER));
    }
}
