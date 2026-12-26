//! The corpus: `corpus/cases.json` (format: BF08 §3).
//!
//! Every byte is spelled in hex and every long program as repeated pieces, so
//! the file stays readable and no editor can change what a case means.

use serde_json::Value;

/// What a case says must be observed (BF08 §1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    /// The program ends; exit status 0.
    Returned { stdout: Vec<u8> },
    /// The program traps with `kind` after writing `stdout`.
    Trapped { stdout: Vec<u8>, kind: String },
    /// The front end refuses the source.  `at` is `(line, column)`.
    Refused { reason: String, at: Option<(u32, u32)> },
}

#[derive(Clone, Debug)]
pub struct Case {
    pub id: String,
    pub source: String,
    pub stdin: Vec<u8>,
    pub expect: Expect,
}

pub fn data_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/brainfuck_conformance")
}

/// `"0a41"` → `[10, 65]`.  A malformed string is a corpus defect.
pub fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2) && s.is_ascii(), "bad hex {s:?}");
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("bad hex digit"))
        .collect()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A piece is a string, or `[string, count]` for the string repeated.
fn piece(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => {
            let s = a[0].as_str().expect("repeated piece");
            let n = a[1].as_u64().expect("repeat count");
            assert!(n <= 100_000, "repeat count {n} is not a small program");
            s.repeat(n as usize)
        }
        other => panic!("bad source piece {other}"),
    }
}

fn case(v: &Value) -> Case {
    let text = |k: &str| v[k].as_str().unwrap_or_else(|| panic!("case {v}: no string {k}"));
    let e = &v["expect"];
    let out = || unhex(e["stdout_hex"].as_str().expect("stdout_hex"));
    let expect = match e["ending"].as_str() {
        Some("returned") => {
            assert_eq!(e["exit"], 0, "a returned case exits 0");
            Expect::Returned { stdout: out() }
        }
        Some("trapped") => {
            assert_eq!(e["exit"], "nonzero", "a trapped case exits non-zero");
            Expect::Trapped { stdout: out(), kind: e["trap"].as_str().expect("trap").to_string() }
        }
        Some("refused") => Expect::Refused {
            reason: e["reason"].as_str().expect("reason").to_string(),
            at: e["line"].as_u64().map(|l| (l as u32, e["column"].as_u64().expect("column") as u32)),
        },
        other => panic!("bad ending {other:?}"),
    };
    Case {
        id: text("id").to_string(),
        source: v["source"].as_array().expect("source list").iter().map(piece).collect(),
        stdin: unhex(text("stdin_hex")),
        expect,
    }
}

/// Load every case, in file order.  Ids are unique.
pub fn load() -> Vec<Case> {
    let path = data_dir().join("corpus/cases.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let v: Value = serde_json::from_str(&text).expect("cases.json is JSON");
    let cases: Vec<Case> = v["cases"].as_array().expect("cases").iter().map(case).collect();
    let mut ids: Vec<&str> = cases.iter().map(|c| c.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), cases.len(), "duplicate case id");
    cases
}
