//! Every `*.query.adj` worked example in the ADJ standard libraries, run
//! through the built CLI and compared with a pinned expectation.
//!
//! A worked example is a small program that imports one library and asks it
//! questions. Most of them were run by nothing, so a library could change its
//! answers while its own example went on describing the old ones.
//!
//! ```text
//! <root>/**/*.query.adj  --run CLI-->  one line per result  --==-->  <root>/query-expectations.tsv
//! ```
//!
//! A line is `file <TAB> query <TAB> outcome`, and the file is sorted, so two
//! pull requests that touch different libraries touch different lines. A
//! fourth column, `known-issue #N`, marks an outcome that is pinned although
//! it is wrong, with the issue that tracks it.
//!
//! What is pinned is the *answer*: bindings, abstention reason, computed value,
//! ranked posterior, decision. Citation text is not pinned (the per-library
//! tests do that); an answer that loses its citation is marked `[uncited]`.
//!
//! The test fails closed. It fails when
//!
//! * a query file has no expectation, or an expectation has no query file;
//! * an outcome differs, appears or disappears;
//! * the CLI fails on a file (an error is never something to pin);
//! * a `?` or `lookup` statement has no result of its own name (which is also
//!   what happens when a program applies one formula twice, issue #22612);
//! * the CLI prints a result section this test does not understand.
//!
//! To regenerate after an intended change, run with
//! `ADJ_UPDATE_QUERY_EXPECTATIONS=1`. That rewrites the files, keeps the
//! known-issue column, and then fails on purpose so the mode cannot pass CI.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::Value;

/// The library trees to walk, relative to this crate. When the standard
/// libraries move (to `code/packages/adj/<namespace>/<name>`), change this.
const STDLIB_ROOTS: &[&str] = &[
    "../../../specs/data/adj-facts-stdlib",
    "../../../specs/data/adj-formula-stdlib",
];

const EXPECTATIONS: &str = "query-expectations.tsv";

/// `(query, outcome)`.
type Line = (String, String);
/// File (relative to its root, `/`-separated) to its sorted result lines.
type Results = BTreeMap<String, Vec<Line>>;

/// Collect the query files under `dir`. Symlinks are not followed.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {dir:?}: {e}")) {
        let entry = entry.expect("directory entry");
        let kind = entry.file_type().expect("file type");
        if kind.is_dir() {
            walk(&entry.path(), out);
        } else if kind.is_file() && entry.file_name().to_string_lossy().ends_with(".query.adj") {
            out.push(entry.path());
        }
    }
}

fn text(v: &Value) -> &str {
    v.as_str()
        .unwrap_or_else(|| panic!("expected a string: {v}"))
}

fn list(v: &Value) -> &[Value] {
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| panic!("expected a list: {v}"))
}

/// The outcome of a `recall` or `lookups` entry.
fn answered(entry: &Value) -> String {
    let answers = list(&entry["answers"]);
    if answers.is_empty() {
        return format!("abstain {}", text(&entry["abstention"]["reason"]));
    }
    let mut rows: Vec<String> = answers
        .iter()
        .map(|a| {
            let cited = !list(&a["citations"]).is_empty();
            let mark = if cited { "" } else { " [uncited]" };
            format!("{}{mark}", a["bindings"])
        })
        .collect();
    rows.sort();
    rows.join(" | ")
}

/// Reduce one CLI result to its lines. The second list is the subset that
/// answers a question (the decision and conflict lines do not).
fn summarise(out: &Value) -> (Vec<Line>, Vec<String>) {
    let mut lines = Vec::new();
    let mut extra = Vec::new();
    for (section, body) in out.as_object().expect("the CLI prints an object") {
        match section.as_str() {
            // The echo of the ground queries; each one shows up again below.
            "queries" => {}
            "recall" | "lookups" => {
                for e in list(body) {
                    lines.push((text(&e["query"]).to_string(), answered(e)));
                }
            }
            "derived" => {
                for d in list(body) {
                    let value = match d["exact"].as_object() {
                        Some(x) => format!("{}/{}", text(&x["num"]), text(&x["den"])),
                        None => d["value"].to_string(),
                    };
                    let cited = d["locator"].as_str().is_some_and(|l| !l.is_empty());
                    let mark = if cited { "" } else { " [uncited]" };
                    lines.push((
                        format!("derived {}", text(&d["name"])),
                        format!("{value} {}{mark}", text(&d["dim"])),
                    ));
                }
            }
            "formula_abstentions" => {
                for a in list(body) {
                    lines.push((
                        format!("formula {}", text(&a["name"])),
                        format!("abstain {} {}", text(&a["reason"]), a["precondition"]),
                    ));
                }
            }
            "ranked" => {
                for r in list(body) {
                    let p = r["posterior"].as_f64().expect("posterior");
                    lines.push((
                        format!("ranked {}", text(&r["hypothesis"])),
                        format!("posterior {p:.6}"),
                    ));
                }
            }
            // `governing` restates `recall`; only a conflict adds information.
            "governing" => {
                for g in list(body) {
                    let settled = list(&g["answers"])
                        .iter()
                        .all(|a| a["status"] == "governing");
                    if !settled || g["has_conflict"] != Value::Bool(false) {
                        extra.push((format!("conflict {}", text(&g["query"])), g.to_string()));
                    }
                }
            }
            "decision" => {
                let kind = text(&body["type"]);
                if kind != "empty" {
                    let leader = body["leader"].as_str().unwrap_or("-");
                    extra.push(("decision".to_string(), format!("{kind} {leader}")));
                }
            }
            other => panic!("unknown result section {other:?}: teach this test to read it"),
        }
    }
    let answering = lines.iter().map(|(query, _)| query.clone()).collect();
    lines.extend(extra);
    lines.sort();
    (lines, answering)
}

/// The source without its `%` comments. A `%` inside a string is text.
fn code_only(source: &str) -> String {
    let mut out = String::new();
    for line in source.lines() {
        let (mut quoted, mut escaped) = (false, false);
        for c in line.chars() {
            if c == '%' && !quoted {
                break;
            }
            quoted ^= c == '"' && !escaped;
            escaped = c == '\\' && !escaped;
            out.push(c);
        }
        out.push('\n');
    }
    out
}

/// The name each `?` or `lookup` statement asks about, wherever on a line it is.
fn asked(source: &str) -> Vec<String> {
    let code = code_only(source);
    let mut words = code.split_whitespace();
    let mut names = Vec::new();
    let mut quoted = false;
    while let Some(word) = words.next() {
        if !quoted && (word == "?" || word == "lookup") {
            let mut term = words.next().unwrap_or("");
            // `? lookup table ...` asks about the table.
            if word == "?" && term == "lookup" {
                term = words.next().unwrap_or("");
            }
            names.push(head(term));
        }
        quoted ^= word.matches('"').count() % 2 == 1;
    }
    names
}

/// The leading identifier of a term: `name(...)` gives `name`.
fn head(term: &str) -> String {
    term.chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect()
}

/// The names asked more often than they were answered. A result line's query
/// is `name(...)`, `lookup table ...` or `<section> name`.
fn unanswered(asked: &[String], answering: &[String]) -> Vec<String> {
    let mut have: BTreeMap<String, usize> = BTreeMap::new();
    for query in answering {
        let rest = ["lookup ", "derived ", "formula ", "ranked "]
            .iter()
            .find_map(|prefix| query.strip_prefix(prefix))
            .unwrap_or(query);
        *have.entry(head(rest)).or_default() += 1;
    }
    asked
        .iter()
        .filter(|name| match have.get_mut(*name) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .cloned()
        .collect()
}

/// Run one example. Any problem is returned as text, never pinned.
fn run_one(path: &Path) -> Result<Vec<Line>, String> {
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(path)
        .env_remove("ADJ_SENSITIVE_INPUT")
        .output()
        .map_err(|e| format!("could not run the CLI: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("CLI failed: {stdout}{stderr}"));
    }
    let json: Value = serde_json::from_str(&stdout).map_err(|e| format!("not JSON: {e}"))?;
    let (lines, answering) = summarise(&json);
    let source = std::fs::read_to_string(path).map_err(|e| format!("read: {e}"))?;
    let missing = unanswered(&asked(&source), &answering);
    if answering.is_empty() || !missing.is_empty() {
        return Err(format!("questions without a result: {missing:?}"));
    }
    Ok(lines)
}

/// Run every example under `root`, several at a time.
fn run_root(root: &Path) -> (Results, Vec<String>) {
    let mut files = Vec::new();
    walk(root, &mut files);
    files.sort();
    let results = Mutex::new(Results::new());
    let errors = Mutex::new(Vec::new());
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let name = path
                        .strip_prefix(root)
                        .expect("under the root")
                        .to_string_lossy()
                        .replace('\\', "/");
                    match run_one(path) {
                        Ok(lines) => {
                            results.lock().unwrap().insert(name, lines);
                        }
                        Err(e) => errors.lock().unwrap().push(format!("{name}: {e}")),
                    }
                }
            });
        }
    });
    let mut errors = errors.into_inner().unwrap();
    errors.sort();
    (results.into_inner().unwrap(), errors)
}

/// The pinned file: results, plus the known-issue marks by line.
struct Pinned {
    results: Results,
    known: BTreeMap<(String, String), String>,
}

fn parse(tsv: &str) -> Result<Pinned, String> {
    let mut results = Results::new();
    let mut known = BTreeMap::new();
    for (i, line) in tsv.lines().enumerate() {
        if line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        let marked = cells.len() == 4
            && cells[3]
                .strip_prefix("known-issue #")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if cells.len() != 3 && !marked {
            return Err(format!("line {}: expected `file, query, outcome`", i + 1));
        }
        if marked {
            known.insert((cells[0].into(), cells[1].into()), cells[3].to_string());
        }
        results
            .entry(cells[0].to_string())
            .or_default()
            .push((cells[1].into(), cells[2].into()));
    }
    results.values_mut().for_each(|v| v.sort());
    Ok(Pinned { results, known })
}

fn render(results: &Results, known: &BTreeMap<(String, String), String>) -> String {
    let mut out = String::from(
        "# Pinned answers of every *.query.adj under this directory: file, query, outcome.\n\
         # Checked by adj-lang-cli/tests/stdlib_query_examples_e2e.rs.\n",
    );
    for (file, lines) in results {
        for (query, outcome) in lines {
            out.push_str(&format!("{file}\t{query}\t{outcome}"));
            if let Some(mark) = known.get(&(file.clone(), query.clone())) {
                out.push_str(&format!("\t{mark}"));
            }
            out.push('\n');
        }
    }
    out
}

/// Every way `actual` and `pinned` disagree.
fn differences(actual: &Results, pinned: &Results) -> Vec<String> {
    let files: BTreeSet<&String> = actual.keys().chain(pinned.keys()).collect();
    let mut out = Vec::new();
    for file in files {
        match (actual.get(file), pinned.get(file)) {
            (Some(_), None) => out.push(format!("{file}: query file has no expectation")),
            (None, Some(_)) => out.push(format!("{file}: expectation for a file that did not run")),
            (Some(a), Some(p)) if a != p => out.push(format!(
                "{file}: outcome changed\n  pinned: {p:?}\n  actual: {a:?}"
            )),
            _ => {}
        }
    }
    out
}

#[test]
fn every_stdlib_query_example_gives_its_pinned_answer() {
    let update = std::env::var_os("ADJ_UPDATE_QUERY_EXPECTATIONS").is_some();
    let mut problems = Vec::new();
    for relative in STDLIB_ROOTS {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
        let (actual, errors) = run_root(&root);
        // A file that errored has no lines, so never rewrite from a partial run.
        let complete = errors.is_empty();
        problems.extend(errors);
        assert!(!actual.is_empty(), "no query examples ran under {root:?}");
        let file = root.join(EXPECTATIONS);
        let tsv = std::fs::read_to_string(&file).unwrap_or_default();
        let pinned = parse(&tsv).unwrap_or_else(|e| panic!("{file:?}: {e}"));
        if update && complete {
            std::fs::write(&file, render(&actual, &pinned.known)).expect("write expectations");
        } else {
            problems.extend(differences(&actual, &pinned.results));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(
        !update,
        "expectations rewritten; unset ADJ_UPDATE_QUERY_EXPECTATIONS and run again"
    );
}

/// Negative control: the comparison must notice each kind of disagreement,
/// starting from a real example and its real pinned line.
#[test]
fn a_changed_missing_or_orphaned_expectation_is_a_failure() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(STDLIB_ROOTS[0]);
    let tsv = std::fs::read_to_string(root.join(EXPECTATIONS)).expect("pinned file");
    let pinned = parse(&tsv).expect("well formed").results;
    let (name, lines) = pinned.iter().next().expect("at least one example");
    let lines_now = run_one(&root.join(name)).expect("the example runs");
    let actual = Results::from([(name.clone(), lines_now)]);
    let right = Results::from([(name.clone(), lines.clone())]);
    assert!(differences(&actual, &right).is_empty(), "control baseline");

    let mut wrong = right.clone();
    wrong.get_mut(name).unwrap()[0].1.push_str(" changed");
    assert_eq!(differences(&actual, &wrong).len(), 1, "changed answer");
    assert_eq!(
        differences(&actual, &Results::new()).len(),
        1,
        "no expectation"
    );
    assert_eq!(differences(&Results::new(), &right).len(), 1, "orphan");
    assert!(parse("a\tb\tc\tignore-me\n").is_err(), "unmarked column");
}

/// Negative control: a second question about one name needs its own result,
/// wherever on a line it is written, and comments ask nothing.
#[test]
fn every_question_needs_its_own_result() {
    let source = "% ? ignored(x)\nobserve a(1) ? f(a)\nobserve a(2) ? f(a) % ? no\n";
    assert_eq!(asked(source), ["f", "f"]);
    let one = vec!["derived f".to_string()];
    assert_eq!(unanswered(&asked(source), &one), ["f"]);
    let both = vec!["f(1, X)".to_string(), "lookup f k = 1".to_string()];
    assert_eq!(asked("? lookup t k = 1\n"), ["t"]);
    assert!(unanswered(&asked(source), &both).is_empty());
}
