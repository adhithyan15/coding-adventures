//! Per-step provenance access for end-to-end tests (#14745).
//!
//! The CLI prints, for every answer, a proof DAG flattened into `steps`:
//!
//! ```text
//! recall[q].answers[a].steps = [
//!   { "kind":"rule", "step":0, "depth":0, "goal":"head(..)",  source, locator, trust, corroborations },
//!   { "kind":"fact", "step":1, "depth":1, "goal":"body1(..)", source, locator, trust, corroborations },
//!   { "kind":"fact", "step":2, "depth":1, "goal":"body2(..)", source, locator, trust, corroborations },
//! ]
//! ```
//!
//! Why this exists. A `rule` that composes cited libraries may carry an inline
//! COPY of one library's citation. A whole-output `out.contains(needle)` is
//! then satisfied by either copy, so editing the library's own citation leaves
//! the test green: the pin is a pin on the duplicate. Asserting each step's
//! citation INDIVIDUALLY removes that blind spot, because a step can only be
//! satisfied by its own envelope.
//!
//! Steps are identified by the predicate NAME of their `goal` (the text before
//! the first `(`), not by array position, so reordering the body does not
//! matter. [`Steps::by_predicate`] insists on exactly one match, so an
//! ambiguous or missing step fails loudly instead of checking the wrong one.
//!
//! Pulled in per test file with `#[path = "common/steps.rs"] mod steps;`, like
//! `scratch.rs`, so every including binary uses it and `-D warnings` stays clean.

use serde_json::Value;

/// One proof step's citation envelope, exactly as printed.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// `"rule"` or `"fact"`.
    pub kind: String,
    /// The goal text, e.g. `ordinal_number(Number, Ordinal)`.
    pub goal: String,
    pub source: String,
    pub locator: String,
    pub trust: String,
    /// The raw corroboration array (empty for an uncorroborated citation).
    pub corroborations: Vec<Value>,
}

impl Step {
    /// The predicate name of the goal: everything before the first `(`.
    pub fn predicate(&self) -> &str {
        self.goal.split('(').next().unwrap_or(&self.goal).trim()
    }

    /// Assert this step's citation is exactly the given one, with NO
    /// corroborations. Panics with the step's goal named, so a failure says
    /// which composed library drifted.
    pub fn assert_citation(&self, kind: &str, source: &str, locator: &str, trust: &str) {
        let got = (
            self.kind.as_str(),
            self.source.as_str(),
            self.locator.as_str(),
            self.trust.as_str(),
            self.corroborations.is_empty(),
        );
        assert_eq!(
            got,
            (kind, source, locator, trust, true),
            "citation of step `{}` (corroborations must be empty) drifted: {:?}",
            self.goal,
            self
        );
    }
}

/// The steps of ONE answer's proof.
#[derive(Debug)]
pub struct Steps(Vec<Step>);

impl Steps {
    /// Parse the CLI's stdout and take `recall[0].answers[0].steps`.
    pub fn from_cli_output(out: &str) -> Steps {
        let v: Value =
            serde_json::from_str(out).unwrap_or_else(|e| panic!("stdout is JSON: {e}: {out}"));
        Steps::from_json(&v["recall"][0]["answers"][0]["steps"])
    }

    /// Parse a `steps` array value.
    pub fn from_json(steps: &Value) -> Steps {
        let arr = steps
            .as_array()
            .unwrap_or_else(|| panic!("`steps` is an array: {steps}"));
        let text = |s: &Value, k: &str| -> String {
            s[k].as_str()
                .unwrap_or_else(|| panic!("step field `{k}` is a string: {s}"))
                .to_string()
        };
        Steps(
            arr.iter()
                .map(|s| Step {
                    kind: text(s, "kind"),
                    goal: text(s, "goal"),
                    source: text(s, "source"),
                    locator: text(s, "locator"),
                    trust: text(s, "trust"),
                    corroborations: s["corroborations"]
                        .as_array()
                        .unwrap_or_else(|| panic!("`corroborations` is an array: {s}"))
                        .clone(),
                })
                .collect(),
        )
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// The single step whose goal predicate is `name`; panics on zero or many.
    pub fn by_predicate(&self, name: &str) -> &Step {
        let hits: Vec<&Step> = self.0.iter().filter(|s| s.predicate() == name).collect();
        assert_eq!(
            hits.len(),
            1,
            "expected exactly one step for `{name}`, found {}: {:?}",
            hits.len(),
            self.0
        );
        hits[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!([
            {"kind":"rule","goal":"p(X, Y)","source":"S0","locator":"L0","trust":"consensus","corroborations":[]},
            {"kind":"fact","goal":"q(X, N)","source":"S1","locator":"L1","trust":"authoritative","corroborations":[]},
            {"kind":"fact","goal":"r(N, Y)","source":"S2","locator":"L2","trust":"consensus","corroborations":[{"source":"x"}]}
        ])
    }

    #[test]
    fn finds_steps_by_predicate_regardless_of_order() {
        let s = Steps::from_json(&sample());
        assert_eq!(s.len(), 3);
        assert_eq!(s.by_predicate("q").source, "S1");
        assert_eq!(s.by_predicate("p").kind, "rule");
    }

    #[test]
    #[should_panic(expected = "exactly one step")]
    fn missing_predicate_panics() {
        Steps::from_json(&sample()).by_predicate("nope");
    }

    #[test]
    #[should_panic(expected = "exactly one step")]
    fn ambiguous_predicate_panics() {
        let mut v = sample();
        v.as_array_mut().unwrap().push(json!({"kind":"fact","goal":"q(A, B)","source":"","locator":"","trust":"t","corroborations":[]}));
        Steps::from_json(&v).by_predicate("q");
    }

    #[test]
    fn assert_citation_accepts_exact_match() {
        Steps::from_json(&sample())
            .by_predicate("q")
            .assert_citation("fact", "S1", "L1", "authoritative");
    }

    #[test]
    #[should_panic(expected = "drifted")]
    fn assert_citation_rejects_changed_source() {
        Steps::from_json(&sample())
            .by_predicate("q")
            .assert_citation("fact", "S1x", "L1", "authoritative");
    }

    #[test]
    #[should_panic(expected = "drifted")]
    fn assert_citation_rejects_corroborations() {
        Steps::from_json(&sample())
            .by_predicate("r")
            .assert_citation("fact", "S2", "L2", "consensus");
    }
}
