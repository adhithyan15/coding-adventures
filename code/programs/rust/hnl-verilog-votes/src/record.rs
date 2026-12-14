//! # The results record (spec section 11, item 8)
//!
//! One JSON file per design, committed under `results/`.  It binds every
//! outcome to the **exact bytes** that were checked:
//!
//! ```json
//! {
//!   "schema": "hnl-verilog-votes 1",
//!   "name": "all_cells",
//!   "hnlf_sha256": "<hex of the HNLF file>",
//!   "verilog_header_hnlf_sha256": "<hex read from the Verilog's own header>",
//!   "verilog_sha256": "<hex of the Verilog file the tools read>",
//!   "gold_sha256": "...",   "testbench_sha256": "...",
//!   "strict_async": "accepted",
//!   "tools": { "yosys": "Yosys 0.33 ...", ... },
//!   "votes": { "yosys_equiv": {"outcome": "pass", "detail": "..."}, ... }
//! }
//! ```
//!
//! The Verilog SHA-256 sits **next to** the header's `hnlf-sha256`, so a result
//! is bound to the file and not to a header that could be stale (a header says
//! which HNLF file a Verilog file was written from, not that the Verilog is
//! the file the tools saw).
//!
//! ## One value per line
//!
//! The file is written in one fixed layout and read back by looking at one line
//! at a time; there is no general JSON parser in this program and none is
//! needed.  Free text (tool versions, details) is cleaned to printable ASCII
//! without quotes or backslashes, so a line can always be split safely.

use hnl_flat::identity;

use crate::plan::Plan;

/// SHA-256 of the one sky130 liberty file the post-mapping vote is pinned to.
pub const SKY130_LIBERTY_SHA256: &str =
    "ec0e1067a35c8bf20b11e58d1e8ac53326067e4dac84a125cc1b917a3518d0d9";

/// The `schema` value.
pub const SCHEMA: &str = "hnl-verilog-votes 1";

/// One vote's outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vote {
    pub id: String,
    /// `pass`, `omitted` or `fail`.
    pub outcome: String,
    pub detail: String,
}

/// A parsed or to-be-written record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub role: String,
    pub hnlf_sha256: String,
    pub header_hnlf_sha256: String,
    pub verilog_sha256: String,
    pub gold_sha256: String,
    pub testbench_sha256: String,
    /// `none` when the design has no Verilator time-zero testbench.
    pub xedge_testbench_sha256: String,
    pub strict_async: String,
    pub tools: Vec<(String, String)>,
    pub votes: Vec<Vote>,
}

/// Lower-case hex SHA-256 of `bytes` (hnl-flat's own digest, the one the HNLF
/// identity uses).
pub fn sha256_hex(bytes: &[u8]) -> String {
    identity(bytes)
        .trim_start_matches("hnlf-sha256:")
        .to_string()
}

/// Printable ASCII only, no `"` and no `\`, at most 400 bytes.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '"' => '\'',
            '\\' => '/',
            c if (' '..='~').contains(&c) => c,
            _ => ' ',
        })
        .take(400)
        .collect::<String>()
        .trim()
        .to_string()
}

/// The hex digest on line 2 of a Verilog file (`// source hnlf-sha256:<hex>`).
pub fn header_hex(verilog: &str) -> Option<String> {
    verilog
        .lines()
        .nth(1)?
        .strip_prefix("// source hnlf-sha256:")
        .map(str::to_string)
}

impl Record {
    /// The fixed layout.
    pub fn render(&self) -> String {
        let mut s = String::from("{\n");
        let mut kv = |k: &str, v: &str| s.push_str(&format!("  \"{k}\": \"{}\",\n", clean(v)));
        kv("schema", SCHEMA);
        kv("name", &self.name);
        kv("role", &self.role);
        kv("hnlf_sha256", &self.hnlf_sha256);
        kv("verilog_header_hnlf_sha256", &self.header_hnlf_sha256);
        kv("verilog_sha256", &self.verilog_sha256);
        kv("gold_sha256", &self.gold_sha256);
        kv("testbench_sha256", &self.testbench_sha256);
        kv("xedge_testbench_sha256", &self.xedge_testbench_sha256);
        kv("strict_async", &self.strict_async);
        s.push_str("  \"tools\": {\n");
        for (i, (k, v)) in self.tools.iter().enumerate() {
            let comma = if i + 1 == self.tools.len() { "" } else { "," };
            s.push_str(&format!("    \"{}\": \"{}\"{comma}\n", clean(k), clean(v)));
        }
        s.push_str("  },\n  \"votes\": {\n");
        for (i, v) in self.votes.iter().enumerate() {
            let comma = if i + 1 == self.votes.len() { "" } else { "," };
            s.push_str(&format!(
                "    \"{}\": {{\"outcome\": \"{}\", \"detail\": \"{}\"}}{comma}\n",
                clean(&v.id),
                clean(&v.outcome),
                clean(&v.detail)
            ));
        }
        s.push_str("  }\n}\n");
        s
    }

    /// Read a record written by [`Record::render`].
    pub fn parse(text: &str) -> Result<Record, String> {
        let lines: Vec<&str> = text.lines().collect();
        if lines.first() != Some(&"{") || lines.last() != Some(&"}") {
            return Err("not a record: missing braces".to_string());
        }
        let field = |key: &str| -> Result<String, String> {
            let head = format!("  \"{key}\": \"");
            lines
                .iter()
                .find_map(|l| l.strip_prefix(head.as_str()))
                .and_then(|r| r.strip_suffix("\","))
                .map(str::to_string)
                .ok_or_else(|| format!("missing field {key}"))
        };
        let schema = field("schema")?;
        if schema != SCHEMA {
            return Err(format!("unknown schema {schema}"));
        }
        let section = |name: &str| -> Result<Vec<&str>, String> {
            let open = format!("  \"{name}\": {{");
            let at = lines
                .iter()
                .position(|l| *l == open)
                .ok_or_else(|| format!("missing section {name}"))?;
            Ok(lines[at + 1..]
                .iter()
                .take_while(|l| !l.starts_with("  }"))
                .copied()
                .collect())
        };
        let mut tools = Vec::new();
        for l in section("tools")? {
            let (k, v) = l
                .trim()
                .trim_end_matches(',')
                .strip_prefix('"')
                .and_then(|r| r.split_once("\": \""))
                .and_then(|(k, v)| v.strip_suffix('"').map(|v| (k, v)))
                .ok_or_else(|| format!("bad tool line {l}"))?;
            tools.push((k.to_string(), v.to_string()));
        }
        let mut votes = Vec::new();
        for l in section("votes")? {
            let t = l.trim().trim_end_matches(',');
            let (id, rest) = t
                .strip_prefix('"')
                .and_then(|r| r.split_once("\": {\"outcome\": \""))
                .ok_or_else(|| format!("bad vote line {l}"))?;
            let (outcome, rest) = rest
                .split_once("\", \"detail\": \"")
                .ok_or_else(|| format!("bad vote line {l}"))?;
            let detail = rest
                .strip_suffix("\"}")
                .ok_or_else(|| format!("bad vote line {l}"))?;
            votes.push(Vote {
                id: id.to_string(),
                outcome: outcome.to_string(),
                detail: detail.to_string(),
            });
        }
        Ok(Record {
            name: field("name")?,
            role: field("role")?,
            hnlf_sha256: field("hnlf_sha256")?,
            header_hnlf_sha256: field("verilog_header_hnlf_sha256")?,
            verilog_sha256: field("verilog_sha256")?,
            gold_sha256: field("gold_sha256")?,
            testbench_sha256: field("testbench_sha256")?,
            xedge_testbench_sha256: field("xedge_testbench_sha256")?,
            strict_async: field("strict_async")?,
            tools,
            votes,
        })
    }
}

/// The record value for the time-zero testbench hash.
pub fn xedge_hash(plan: &Plan) -> String {
    plan.xedge_tb
        .as_ref()
        .map_or_else(|| "none".to_string(), |t| sha256_hex(t.as_bytes()))
}

/// Every way `rec` fails to match what the writer produces **now**.  An empty
/// list is a pass.  No external tool is needed: this is the staleness guard CI
/// runs.
pub fn problems(plan: &Plan, rec: &Record) -> Vec<String> {
    let mut p = Vec::new();
    let mut want = |what: &str, got: &str, expected: &str| {
        if got != expected {
            p.push(format!(
                "{}: {what} is {got}, the writer now produces {expected}",
                plan.name
            ));
        }
    };
    want("name", &rec.name, &plan.name);
    want(
        "hnlf_sha256",
        &rec.hnlf_sha256,
        plan.hnlf_identity.trim_start_matches("hnlf-sha256:"),
    );
    let header = header_hex(&plan.verilog).unwrap_or_default();
    want(
        "verilog header hnlf-sha256",
        &rec.header_hnlf_sha256,
        &header,
    );
    want(
        "verilog_sha256 (the Verilog bytes)",
        &rec.verilog_sha256,
        &sha256_hex(plan.verilog.as_bytes()),
    );
    want(
        "gold_sha256",
        &rec.gold_sha256,
        &sha256_hex(plan.gold.as_bytes()),
    );
    want(
        "testbench_sha256",
        &rec.testbench_sha256,
        &sha256_hex(plan.tb.as_bytes()),
    );
    want(
        "xedge_testbench_sha256",
        &rec.xedge_testbench_sha256,
        &xedge_hash(plan),
    );
    want(
        "strict_async",
        &rec.strict_async,
        &clean(&plan.strict.text()),
    );
    let ids: Vec<&str> = rec.votes.iter().map(|v| v.id.as_str()).collect();
    if ids != plan.votes() {
        p.push(format!(
            "{}: votes are {ids:?}, expected {:?}",
            plan.name,
            plan.votes()
        ));
    }
    for v in &rec.votes {
        if !plan.allowed(&v.id).contains(&v.outcome.as_str()) {
            p.push(format!(
                "{}: vote {} has outcome {:?} (allowed: {:?})",
                plan.name,
                v.id,
                v.outcome,
                plan.allowed(&v.id)
            ));
        }
        if v.outcome == "omitted" && v.detail.is_empty() {
            p.push(format!(
                "{}: omitted vote {} gives no reason",
                plan.name, v.id
            ));
        }
        if v.outcome != "omitted" && v.detail.is_empty() {
            p.push(format!("{}: vote {} has no detail", plan.name, v.id));
        }
    }
    for tool in ["iverilog", "verilator", "yosys"] {
        if !rec.tools.iter().any(|(k, v)| k == tool && !v.is_empty()) {
            p.push(format!(
                "{}: tool version of {tool} is not recorded",
                plan.name
            ));
        }
    }
    if rec
        .votes
        .iter()
        .any(|v| v.id == "sky130_postmap" && v.outcome == "pass")
        && !rec
            .tools
            .iter()
            .any(|(k, v)| k == "sky130_liberty_sha256" && v == SKY130_LIBERTY_SHA256)
    {
        p.push(format!(
            "{}: a sky130 pass needs the pinned liberty SHA-256 in tools",
            plan.name
        ));
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::corpus;
    use crate::plan::plan;

    fn sample(p: &Plan) -> Record {
        Record {
            name: p.name.clone(),
            role: p.role.to_string(),
            hnlf_sha256: p
                .hnlf_identity
                .trim_start_matches("hnlf-sha256:")
                .to_string(),
            header_hnlf_sha256: header_hex(&p.verilog).unwrap(),
            verilog_sha256: sha256_hex(p.verilog.as_bytes()),
            gold_sha256: sha256_hex(p.gold.as_bytes()),
            testbench_sha256: sha256_hex(p.tb.as_bytes()),
            xedge_testbench_sha256: xedge_hash(p),
            strict_async: clean(&p.strict.text()),
            tools: ["iverilog", "verilator", "yosys", "sky130_liberty_sha256"]
                .iter()
                .map(|t| {
                    let v = if *t == "sky130_liberty_sha256" {
                        SKY130_LIBERTY_SHA256.to_string()
                    } else {
                        format!("{t} 1.0")
                    };
                    (t.to_string(), v)
                })
                .collect(),
            votes: p
                .votes()
                .iter()
                .map(|id| Vote {
                    id: id.to_string(),
                    outcome: p.allowed(id)[0].to_string(),
                    detail: "ok".to_string(),
                })
                .collect(),
        }
    }

    fn some_plan(name: &str) -> Plan {
        let c = corpus().unwrap();
        plan(c.iter().find(|e| e.name == name).unwrap()).unwrap()
    }

    #[test]
    fn render_parse_round_trip_and_clean_sample_has_no_problem() {
        let p = some_plan("all_cells");
        let r = sample(&p);
        let text = r.render();
        assert_eq!(Record::parse(&text).unwrap(), r);
        assert!(problems(&p, &r).is_empty(), "{:?}", problems(&p, &r));
    }

    #[test]
    fn staleness_is_reported_for_every_hash() {
        let p = some_plan("all_cells");
        let good = sample(&p);
        type Edit = fn(&mut Record);
        let cases: [(&str, Edit); 8] = [
            ("verilog_sha256", |r: &mut Record| {
                r.verilog_sha256 = "00".into()
            }),
            ("gold_sha256", |r: &mut Record| r.gold_sha256 = "00".into()),
            ("testbench_sha256", |r: &mut Record| {
                r.testbench_sha256 = "00".into()
            }),
            ("hnlf_sha256", |r: &mut Record| r.hnlf_sha256 = "00".into()),
            ("header", |r: &mut Record| {
                r.header_hnlf_sha256 = "00".into()
            }),
            ("strict_async", |r: &mut Record| {
                r.strict_async = "refused: x".into()
            }),
            ("xedge", |r: &mut Record| {
                r.xedge_testbench_sha256 = "00".into()
            }),
            ("name", |r: &mut Record| r.name = "other".into()),
        ];
        for (what, mutate) in cases {
            let mut r = good.clone();
            mutate(&mut r);
            assert!(!problems(&p, &r).is_empty(), "{what} must be caught");
        }
    }

    #[test]
    fn vote_set_outcome_detail_and_tools_are_checked() {
        let p = some_plan("all_cells");
        let good = sample(&p);
        let mut r = good.clone();
        r.votes.pop();
        assert!(problems(&p, &r).iter().any(|m| m.contains("votes are")));
        let mut r = good.clone();
        r.votes[0].outcome = "fail".into();
        assert!(problems(&p, &r).iter().any(|m| m.contains("outcome")));
        let mut r = good.clone();
        r.votes[0].detail.clear();
        assert!(problems(&p, &r).iter().any(|m| m.contains("no detail")));
        let mut r = good.clone();
        let last = r.votes.len() - 1;
        r.votes[last].outcome = "omitted".into();
        r.votes[last].detail.clear();
        assert!(problems(&p, &r).iter().any(|m| m.contains("no reason")));
        let mut r = good.clone();
        r.tools.retain(|(k, _)| k != "sky130_liberty_sha256");
        assert!(problems(&p, &r).iter().any(|m| m.contains("liberty")));
        // a different hash is as bad as none
        let mut r = good.clone();
        for t in r
            .tools
            .iter_mut()
            .filter(|(k, _)| k == "sky130_liberty_sha256")
        {
            t.1 = "00".repeat(32);
        }
        assert!(problems(&p, &r)
            .iter()
            .any(|m| m.contains("pinned liberty")));
        let mut r = good;
        r.tools.clear();
        assert!(problems(&p, &r).iter().any(|m| m.contains("tool version")));
    }

    #[test]
    fn parse_refuses_garbage() {
        assert!(Record::parse("nope").is_err());
        assert!(Record::parse("{\n}\n").is_err());
        let p = some_plan("all_cells");
        let text = sample(&p).render().replace(SCHEMA, "other 9");
        assert!(Record::parse(&text).unwrap_err().contains("schema"));
        let text = sample(&p)
            .render()
            .replace("\"outcome\": \"pass\", ", "\"outcome\" \"pass\", ");
        assert!(Record::parse(&text).is_err());
    }

    #[test]
    fn clean_makes_a_line_safe() {
        assert_eq!(clean("a\"b\\c\nd\u{e9}"), "a'b/c d");
        assert_eq!(clean(&"x".repeat(900)).len(), 400);
        assert_eq!(
            header_hex("a\n// source hnlf-sha256:abc\n"),
            Some("abc".into())
        );
        assert_eq!(header_hex("a\nb\n"), None);
    }
}
