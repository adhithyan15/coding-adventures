//! # The committed receipt, `receipts/abc-votes.txt`
//!
//! ```text
//!   ingot4-abc-votes 1
//!   tool UC Berkeley, ABC 1.01 (compiled Apr  1 2024 04:53:45)
//!   rows 56
//!   row gate/ingot4/alu/miter miter aiger <sha256> inputs 13 ands 384 cnf <sha256> ours unsat iprove unsat dsat unsat
//!   row gate/ingot4/alu/miter control c0/kind-or4 aiger <sha256> inputs 13 ands 384 cnf <sha256> ours sat iprove sat dsat sat
//!   ...
//!   end
//! ```
//!
//! * `aiger` is the SHA-256 of the file ABC was given; `check` regenerates the file and compares.
//! * `cnf` is the SHA-256 of the DIMACS of the CNF the in-repository pipeline solves for the same
//!   obligation. For a `miter` row it equals the `cnf` field of the row of the same id in
//!   `ingot4-proofs/receipts/blocks.txt` (`check` requires it), which ties this vote to the
//!   committed evidence.
//! * `ours` is the in-repository solver's verdict, `iprove` and `dsat` are ABC's two.
//! * A `miter` row must read `unsat` three times, a `control` row `sat` three times: nothing
//!   else is ever written (`record` refuses a disagreement) or accepted (`check` refuses it).
//!
//! The text is plain ASCII, one line per row, and is compared **byte for byte**.

use crate::plan::{Kind, Ours, Vote};
use crate::Failed;

/// The first line.
pub const MAGIC: &str = "ingot4-abc-votes 1";

/// ABC's verdict on one file by one engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Abc {
    /// The output can be 1: a counterexample exists.
    Sat,
    /// The output is constant 0.
    Unsat,
}

impl Abc {
    /// The receipt word.
    pub fn word(self) -> &'static str {
        match self {
            Abc::Sat => "sat",
            Abc::Unsat => "unsat",
        }
    }

    fn from_word(w: &str) -> Option<Abc> {
        match w {
            "sat" => Some(Abc::Sat),
            "unsat" => Some(Abc::Unsat),
            _ => None,
        }
    }

    /// Whether this is the same answer as ours.
    pub fn agrees(self, ours: Ours) -> bool {
        matches!(
            (self, ours),
            (Abc::Sat, Ours::Sat) | (Abc::Unsat, Ours::Unsat)
        )
    }
}

/// ABC's two verdicts on one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdicts {
    /// `iprove`.
    pub iprove: Abc,
    /// `dsat`.
    pub dsat: Abc,
}

/// Read the verdict out of one engine's log. The log must contain exactly one line that is
/// `UNSATISFIABLE` or `SATISFIABLE` (optionally followed by more text), nothing else counts.
pub fn parse_log(text: &str) -> Result<Abc, Failed> {
    let mut found: Option<Abc> = None;
    for line in text.lines() {
        let verdict = if line.starts_with("UNSATISFIABLE") {
            Abc::Unsat
        } else if line.starts_with("SATISFIABLE") {
            Abc::Sat
        } else {
            continue;
        };
        if found.replace(verdict).is_some() {
            return Err(Failed("the log holds more than one verdict line".into()));
        }
    }
    found.ok_or_else(|| Failed("the log holds no verdict line".into()))
}

/// ABC echoes the command it ran, `ABC command line: "read_aiger <dir>/<file>; strash; <engine>".`
/// Require that echo to name this very file and engine, so a log cannot be paired with the wrong
/// file by a slip in the shell loop.
pub fn check_echo(text: &str, file: &str, engine: &str) -> Result<(), Failed> {
    let tail = format!("/{file}; strash; {engine}\".");
    let ok = text.lines().any(|l| {
        l.strip_prefix("ABC command line: \"read_aiger ")
            .is_some_and(|rest| rest.ends_with(&tail))
    });
    if ok {
        Ok(())
    } else {
        Err(Failed(format!(
            "the log does not echo `read_aiger .../{file}; strash; {engine}`"
        )))
    }
}

/// The tool line: ABC's own banner, `UC Berkeley, ABC <version> (compiled <date>)`.
pub fn parse_tool(text: &str) -> Result<String, Failed> {
    let line = text
        .lines()
        .find(|l| l.starts_with("UC Berkeley, ABC "))
        .ok_or_else(|| Failed("the version log has no `UC Berkeley, ABC` line".into()))?;
    check_tool_line(line)?;
    Ok(line.to_string())
}

/// The one grammar of the tool line, used when it is read from ABC's log and again when it is
/// read back from the committed receipt: `UC Berkeley, ABC ...`, short printable ASCII.
fn check_tool_line(line: &str) -> Result<(), Failed> {
    let printable = line.bytes().all(|b| (0x20..0x7f).contains(&b));
    if !line.starts_with("UC Berkeley, ABC ") || !printable || line.len() > 120 {
        return Err(Failed(
            "the tool line is not an ABC banner (`UC Berkeley, ABC ...`, short printable ASCII)"
                .into(),
        ));
    }
    Ok(())
}

/// One committed row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The obligation's row id.
    pub id: String,
    /// `miter` or `control <mutant id>`.
    pub kind: Kind,
    /// SHA-256 of the AIGER file.
    pub aiger: String,
    /// Declared inputs.
    pub inputs: usize,
    /// Gates written.
    pub ands: usize,
    /// SHA-256 of the DIMACS of the CNF.
    pub cnf: String,
    /// Our verdict.
    pub ours: Ours,
    /// ABC's two.
    pub abc: Verdicts,
}

/// The row of `vote` with ABC's verdicts `abc`.
pub fn row_of(vote: &Vote, abc: Verdicts) -> Row {
    Row {
        id: vote.id.clone(),
        kind: vote.kind.clone(),
        aiger: vote.aiger_sha.clone(),
        inputs: vote.inputs,
        ands: vote.ands,
        cnf: vote.cnf_sha.clone(),
        ours: vote.ours,
        abc,
    }
}

impl Row {
    fn render(&self) -> String {
        let kind = match &self.kind {
            Kind::Miter => "miter".to_string(),
            Kind::Control(m) => format!("control {m}"),
        };
        format!(
            "row {} {} aiger {} inputs {} ands {} cnf {} ours {} iprove {} dsat {}\n",
            self.id,
            kind,
            self.aiger,
            self.inputs,
            self.ands,
            self.cnf,
            self.ours.word(),
            self.abc.iprove.word(),
            self.abc.dsat.word()
        )
    }
}

/// The whole receipt text.
pub fn render(tool: &str, rows: &[Row]) -> String {
    let mut out = format!("{MAGIC}\ntool {tool}\nrows {}\n", rows.len());
    for r in rows {
        out.push_str(&r.render());
    }
    out.push_str("end\n");
    out
}

/// The word for a row kind in a message.
fn kind_word(k: &Kind) -> &'static str {
    match k {
        Kind::Miter => "miter",
        Kind::Control(_) => "control",
    }
}

/// Every disagreement between ABC and the in-repository solver in `rows`, as messages.
pub fn disagreements(rows: &[Row]) -> Vec<String> {
    let mut out = Vec::new();
    for r in rows {
        let (id, kind, ours) = (&r.id, kind_word(&r.kind), r.ours.word());
        for (engine, v) in [("iprove", r.abc.iprove), ("dsat", r.abc.dsat)] {
            if !v.agrees(r.ours) {
                let abc = v.word();
                out.push(format!(
                    "{id} ({kind}): ABC {engine} says {abc}, the in-repository solver says {ours}"
                ));
            }
        }
        // The expected answer: a miter is refuted, a control is satisfiable.
        let expected = if r.kind == Kind::Miter {
            Ours::Unsat
        } else {
            Ours::Sat
        };
        if r.ours != expected {
            let want = expected.word();
            out.push(format!(
                "{id}: the in-repository verdict is {ours}, a {kind} must be {want}"
            ));
        }
    }
    out
}

fn hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Parse a committed receipt, strictly: the exact grammar of [`render`], nothing else.
pub fn parse(text: &str) -> Result<(String, Vec<Row>), Failed> {
    let bad = |n: usize, why: &str| Failed(format!("receipt line {n}: {why}"));
    let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l));
    let (n, l) = lines.next().ok_or_else(|| Failed("empty receipt".into()))?;
    if l != MAGIC {
        return Err(bad(n, "not an ingot4-abc-votes receipt"));
    }
    let (n, l) = lines.next().ok_or_else(|| bad(2, "missing tool line"))?;
    let tool = l
        .strip_prefix("tool ")
        .ok_or_else(|| bad(n, "expected `tool ...`"))?
        .to_string();
    check_tool_line(&tool).map_err(|e| bad(n, &e.0))?;
    let (n, l) = lines.next().ok_or_else(|| bad(3, "missing rows line"))?;
    let count: usize = l
        .strip_prefix("rows ")
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| bad(n, "expected `rows N`"))?;
    if count > 10_000 {
        return Err(bad(n, "too many rows"));
    }
    let mut rows = Vec::with_capacity(count);
    for _ in 0..count {
        let (n, l) = lines
            .next()
            .ok_or_else(|| Failed("receipt ends early".into()))?;
        let w: Vec<&str> = l.split(' ').collect();
        let (kind, rest) = match w.as_slice() {
            ["row", _, "miter", rest @ ..] => (Kind::Miter, rest),
            ["row", _, "control", m, rest @ ..] => (Kind::Control((*m).to_string()), rest),
            _ => return Err(bad(n, "expected `row <id> miter|control <mutant> ...`")),
        };
        let [ka, aiger, ki, inputs, kn, ands, kc, cnf, ko, ours, kp, ip, kd, ds] = rest else {
            return Err(bad(n, "wrong number of fields"));
        };
        if [*ka, *ki, *kn, *kc, *ko, *kp, *kd]
            != ["aiger", "inputs", "ands", "cnf", "ours", "iprove", "dsat"]
        {
            return Err(bad(n, "field names out of order"));
        }
        if !hex64(aiger) || !hex64(cnf) {
            return Err(bad(n, "a digest is not 64 lower-case hex digits"));
        }
        let number = |s: &str| {
            s.parse::<usize>()
                .map_err(|_| bad(n, "a count is not a number"))
        };
        let ours = match *ours {
            "unsat" => Ours::Unsat,
            "sat" => Ours::Sat,
            _ => return Err(bad(n, "ours is not sat or unsat")),
        };
        let verdict =
            |s: &str| Abc::from_word(s).ok_or_else(|| bad(n, "ABC's verdict is not sat or unsat"));
        rows.push(Row {
            id: w[1].to_string(),
            kind,
            aiger: (*aiger).to_string(),
            inputs: number(inputs)?,
            ands: number(ands)?,
            cnf: (*cnf).to_string(),
            ours,
            abc: Verdicts {
                iprove: verdict(ip)?,
                dsat: verdict(ds)?,
            },
        });
    }
    match (lines.next(), lines.next()) {
        (Some((_, "end")), None) => Ok((tool, rows)),
        _ => Err(Failed(
            "the receipt must end with `end` and nothing after it".into(),
        )),
    }
}
