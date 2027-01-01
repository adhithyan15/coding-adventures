//! Author annotations (ADJ-ANNOTATIONS) as a user of the binaries sees them.
//!
//! Three promises are checked here:
//!
//! 1. **Carried.** `@key(value)` reaches the JSON trail under `"annotations"`
//!    and `--explain` as ` @key("value")`, escaped in both.
//! 2. **Never read.** Deleting every annotation from the whole shipped corpus
//!    changes no answer, decision, error or exit code: only the annotation
//!    fields differ (section 4 of the spec). The check has a negative control.
//! 3. **Withheld on a sensitive run**, on every path that could print one.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use adj_lang_cli::esc;
use serde_json::Value;

fn adj(dir: &Path, name: &str, src: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, src).expect("write program");
    path
}

/// Run one of this package's binaries; `sensitive` sets the flag on the CHILD
/// only, so no test changes this process's environment.
fn run(binary: &str, dir: &Path, args: &[&str], sensitive: bool) -> (Option<i32>, String) {
    let mut command = Command::new(binary);
    command.current_dir(dir).args(args);
    if sensitive {
        command.env("ADJ_SENSITIVE_INPUT", "1");
    } else {
        command.env_remove("ADJ_SENSITIVE_INPUT");
    }
    let out = command.output().expect("run binary");
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.code(), text)
}

const CLI: &str = env!("CARGO_BIN_EXE_adj-lang-cli");
const VERIFY: &str = env!("CARGO_BIN_EXE_adj-verify");
const AUDIT: &str = env!("CARGO_BIN_EXE_adj-formula-audit");

// ---------------------------------------------------------------------------
// 1. Carried, and escaped
// ---------------------------------------------------------------------------

#[test]
fn annotations_appear_sorted_in_json_and_quoted_in_explain() {
    let dir = tempfile::tempdir().unwrap();
    adj(
        dir.path(),
        "p.adj",
        "relate part_of(cusp, tooth) source \"S\" locator \"L\" @trust(authoritative) @checked(\"2026-12-22\")\n\
         relate part_of(root, tooth) source \"T\"\n\
         ? part_of($X, tooth)\n",
    );
    let (code, json) = run(CLI, dir.path(), &["p.adj"], false);
    assert_eq!(code, Some(0), "{json}");
    assert!(
        json.contains(
            r#""source":"S","locator":"L","annotations":{"checked":"2026-12-22","trust":"authoritative"},"corroborations":[]"#
        ),
        "{json}"
    );
    // A clause without annotations has no field at all, and no default.
    assert!(
        json.contains(r#""source":"T","locator":null,"corroborations":[]"#),
        "{json}"
    );
    assert!(!json.contains("\"trust\":\"unattributed\""), "{json}");
}

/// The explain trail for a decision, including a clause that cites nothing but
/// is annotated, and no weakest-link label on the decision line.
#[test]
fn explain_labels_each_citation_and_ranks_nothing() {
    let dir = tempfile::tempdir().unwrap();
    adj(
        dir.path(),
        "p.adj",
        "prior 0.4 for h source \"P\" @trust(inferred)\n\
         contributes 3.0 from e to h @note(\"uncited\")\n\
         observe e\n\
         ? h\n",
    );
    let (code, text) = run(CLI, dir.path(), &["--explain", "p.adj"], false);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("source \"P\" @trust(\"inferred\")"), "{text}");
    assert!(text.contains("[unattributed @note(\"uncited\")]"), "{text}");
    assert!(!text.contains("source \"\""), "{text}");
    let decision = text
        .lines()
        .find(|line| line.trim_start().starts_with("=> h"))
        .unwrap_or_else(|| panic!("no decision line:\n{text}"));
    assert!(!decision.contains("trust"), "{decision}");
}

/// A value cannot close its own quotes, start a new line, reorder the text or
/// pose as a second label, in either output.
#[test]
fn a_hostile_value_cannot_forge_output() {
    let dir = tempfile::tempdir().unwrap();
    adj(
        dir.path(),
        "p.adj",
        "relate r(a, b) source \"S\" @trust(\"x\\\") @trust(\\\"authoritative\\n=> forged \u{202e}\")\n\
         ? r(a, $X)\n",
    );
    let (code, json) = run(CLI, dir.path(), &["p.adj"], false);
    assert_eq!(code, Some(0), "{json}");
    let parsed: Value = serde_json::from_str(json.trim()).expect("still one valid document");
    let value = find_annotations(&parsed)[0]["trust"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(value, "x\") @trust(\"authoritative\n=> forged \u{202e}");

    adj(
        dir.path(),
        "d.adj",
        "prior 0.4 for h source \"P\" @trust(\"x\\\") @trust(\\\"authoritative\\n  => forged \u{202e}\u{2028}\")\n\
         ? h\n",
    );
    let (code, text) = run(CLI, dir.path(), &["--explain", "d.adj"], false);
    assert_eq!(code, Some(0), "{text}");
    assert!(!text.contains('\u{202e}'), "{text}");
    assert!(!text.contains('\u{2028}'), "{text}");
    assert!(text.contains("\\u{202E}"), "{text}");
    assert!(
        !text
            .lines()
            .any(|l| l.trim_start().starts_with("=> forged")),
        "{text}"
    );
    // The inner quote is escaped, so it reads as content, not as a delimiter.
    assert!(
        text.contains("@trust(\"x\\\") @trust(\\\"authoritative"),
        "{text}"
    );
}

#[test]
fn the_formula_audit_carries_annotations_as_part_of_the_citation() {
    let dir = tempfile::tempdir().unwrap();
    adj(
        dir.path(),
        "f.adj",
        "formulabook b { formula twice(x) = x + x source \"S\" @trust(secondary) }\n\
         observe x(2)\n? twice(x)\n",
    );
    let (code, text) = run(AUDIT, dir.path(), &["f.adj"], false);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("\"trust\": \"secondary\""), "{text}");
}

fn find_annotations(value: &Value) -> Vec<&serde_json::Map<String, Value>> {
    let mut out = Vec::new();
    match value {
        Value::Array(items) => items.iter().for_each(|v| out.extend(find_annotations(v))),
        Value::Object(map) => {
            for (key, v) in map {
                match v {
                    Value::Object(inner) if key == "annotations" => out.push(inner),
                    _ => out.extend(find_annotations(v)),
                }
            }
        }
        _ => {}
    }
    out
}

// ---------------------------------------------------------------------------
// 2. Deleting every annotation changes nothing else
// ---------------------------------------------------------------------------

/// Blank out every meta annotation (`@key`, `@key(value)`, `trust X`) in one
/// source file. Bytes are replaced by spaces and newlines are kept, so every
/// line and column in an error message stays where it was.
fn strip_annotations(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = bytes.to_vec();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for b in &mut out[from..to] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    };
    // One past the closing quote of the string starting at `i`.
    let string_end = |mut i: usize| {
        i += 1;
        while i < bytes.len() && bytes[i] != b'"' {
            i += if bytes[i] == b'\\' { 2 } else { 1 };
        }
        (i + 1).min(bytes.len())
    };
    let word_end = |mut i: usize| {
        while i < bytes.len() && is_word(bytes[i]) {
            i += 1;
        }
        i
    };
    let space_end = |mut i: usize| {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        i
    };
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'"' => i = string_end(i),
            b'@' => {
                let start = i;
                i = word_end(space_end(i + 1));
                if bytes[i..].starts_with(b"::") {
                    i = word_end(i + 2);
                }
                let open = space_end(i);
                if bytes.get(open) == Some(&b'(') {
                    let mut j = space_end(open + 1);
                    if bytes.get(j) == Some(&b'"') {
                        j = string_end(j);
                    }
                    while j < bytes.len() && bytes[j] != b')' {
                        j += 1;
                    }
                    i = (j + 1).min(bytes.len());
                }
                blank(&mut out, start, i);
            }
            b if is_word(b) || b == b'$' => {
                let start = i;
                i = word_end(i + 1);
                if &bytes[start..i] == b"trust" {
                    let value = space_end(i);
                    let end = word_end(value);
                    if end > value {
                        blank(&mut out, start, end);
                        i = end;
                    }
                }
            }
            _ => i += 1,
        }
    }
    String::from_utf8(out).expect("only whole characters are blanked")
}

#[test]
fn the_stripper_removes_annotations_and_nothing_else() {
    let src = "a source \"trust x @k\" % trust y @k\n trust inferred @a @b::c(\"v)\") @d ( 2 ) $trust entrust x";
    let got = strip_annotations(src);
    assert_eq!(got.len(), src.len());
    let words: Vec<&str> = got.split_whitespace().collect();
    assert_eq!(
        words.join(" "),
        "a source \"trust x @k\" % trust y @k $trust entrust x"
    );
}

/// Remove what is ALLOWED to differ: every `annotations` field.
fn without_annotations(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(without_annotations),
        Value::Object(map) => {
            map.remove("annotations");
            map.values_mut().for_each(without_annotations);
        }
        _ => {}
    }
}

/// The same for `--explain`: drop each ` @key("value")` label.
fn without_labels(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(" @") {
        let tail = &rest[at + 2..];
        let name = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
            .unwrap_or(tail.len());
        if name > 0 && tail[name..].starts_with("(\"") {
            let body = &tail[name + 2..];
            let mut chars = body.char_indices();
            let end = loop {
                match chars.next() {
                    Some((_, '\\')) => {
                        chars.next();
                    }
                    Some((i, '"')) if body[i + 1..].starts_with(')') => break Some(i + 2),
                    Some(_) => {}
                    None => break None,
                }
            };
            if let Some(end) = end {
                out.push_str(&rest[..at]);
                rest = &body[end..];
                continue;
            }
        }
        out.push_str(&rest[..at + 2]);
        rest = tail;
    }
    out.push_str(rest);
    out
}

#[test]
fn the_label_remover_handles_escapes_and_leaves_other_text() {
    assert_eq!(
        without_labels("a [unattributed @k(\"x\\\") y\")] m @ n @q(1) @t(\"v\") z"),
        "a [unattributed] m @ n @q(1) z"
    );
}

/// What a run says, with the permitted differences removed.
fn comparable(code: Option<i32>, text: &str) -> String {
    let body = match serde_json::from_str::<Value>(text.trim()) {
        Ok(mut value) => {
            without_annotations(&mut value);
            value.to_string()
        }
        Err(_) => without_labels(text),
    };
    format!("{code:?}\n{body}")
}

fn adj_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read corpus directory") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            adj_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "adj") {
            out.push(path);
        }
    }
}

/// Mask a temporary root with `ROOT` in CLI output.
///
/// Three spellings, longest first. Plain JSON output doubles every backslash
/// (`esc`, serde), so on Windows the raw root (`C:\…\a`) never literally
/// appears there — only its escaped spelling (`C:\\…\\a`) does. But an
/// `import` failure is reported as `{"error":"…"}` built with
/// `esc(format!("{e:?}"))` (`main.rs`): Rust's `{:?}` doubles each backslash
/// of the sandbox paths in the message, and `esc` doubles them AGAIN, so the
/// root lands in the text quadrupled (`C:\\\\…\\\\a`). That shape is what the
/// corpus deletion check compares on Windows (run 53058673005); the merely
/// doubled spelling never matches inside it, so it must be masked first.
fn mask_root(output: &str, root: &Path) -> String {
    let raw = root.to_string_lossy();
    let double_escaped = raw.replace('\\', "\\\\\\\\");
    let escaped = raw.replace('\\', "\\\\");
    output
        .replace(&*double_escaped, "ROOT")
        .replace(&*escaped, "ROOT")
        .replace(&*raw, "ROOT")
}

#[test]
fn the_root_masker_covers_json_escaped_windows_roots() {
    let win = Path::new(r"C:\Users\runner\T\tmp.abc\a");
    let json = r#"{"source":"C:\\Users\\runner\\T\\tmp.abc\\a\\p.adj","locator":null}"#;
    assert_eq!(
        mask_root(json, win),
        r#"{"source":"ROOT\\p.adj","locator":null}"#,
    );
    // Raw non-JSON text (the `--explain` trail) carries the root undoubled.
    let text = r"error C:\Users\runner\T\tmp.abc\a\p.adj: boom";
    assert_eq!(mask_root(text, win), "error ROOT\\p.adj: boom");
    // Output without the root is untouched.
    assert_eq!(mask_root("{\"ok\":true}", win), "{\"ok\":true}");
}

/// Replay the escaping chain the CLI prints on Windows when an `import` fails
/// (every corpus file with `import "../…"`, and the mycin traces whose
/// `cas/objects/…` target is missing): `main.rs` reports the failure as
/// `{"error":"…"}` built with `query_echo(format!("{e:?}"))`, which is `esc`
/// in a non-sensitive run. The message itself carries the sandbox paths with
/// single backslashes (`.display()`); Rust's `{:?}` doubles each one, and
/// `esc` doubles them AGAIN — so every byte of the Windows root lands in the
/// text quadrupled. The chain is replayed here with the REAL `{:?}` and the
/// REAL `esc`, not hand-typed backslashes, so this stays faithful if either
/// escaping step changes. (Not literally byte-for-byte: the struct shape is
/// hand-typed and `{msg:?}` on a `String` adds outer quotes the real error
/// enum lacks — but both are identical for the two trees, and the escaping
/// chain, which is the property under test, is exact.)
fn simulated_windows_import_error(tree: &str) -> (PathBuf, String) {
    let root = format!(r"C:\Users\runner\T\tmp.abc\{tree}");
    let msg = format!(
        "Import(Resolve {{ importer: \"{root}\\astronomy\\p.adj\", \
         literal: \"../mathematics/ordinal-numbers.adj\", \
         detail: \"{root}\\mathematics\\ordinal-numbers.adj escapes the import \
         root {root}\\astronomy\" }})"
    );
    // As `main.rs` (non-sensitive run, where `query_echo` is `esc`).
    let json = format!("{{\"error\":\"{}\"}}", esc(&format!("{msg:?}")));
    (PathBuf::from(root), json)
}

#[test]
fn the_root_masker_covers_debug_escaped_windows_import_errors() {
    let (root_a, json_a) = simulated_windows_import_error("a");
    let (root_b, json_b) = simulated_windows_import_error("b");
    // Sanity: the simulation really does quadruple the root's backslashes —
    // this is the shape round 1 missed.
    assert!(
        json_a.contains(r"C:\\\\Users\\\\runner"),
        "simulation lost the double escaping: {json_a}"
    );
    assert_ne!(json_a, json_b, "the two trees must differ before masking");
    assert_eq!(
        mask_root(&json_a, &root_a),
        mask_root(&json_b, &root_b),
        "masked import errors must compare equal"
    );
}

/// Run every program of `relative` under `original` and under `stripped` with
/// `runner`, and return the ones whose outcomes differ.
///
/// The runner is a parameter so the negative control below can hand in one
/// that DOES read annotations and confirm this check notices.
fn differing<'a>(
    original: &Path,
    stripped: &Path,
    relative: &'a [PathBuf],
    runner: &(dyn Fn(&Path, &Path) -> String + Sync),
) -> BTreeSet<&'a Path> {
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut found = Vec::new();
                    while let Some(path) = relative.get(next.fetch_add(1, Ordering::Relaxed)) {
                        // Temporary roots appear in some error messages.
                        let one = mask_root(&runner(original, path), original);
                        let two = mask_root(&runner(stripped, path), stripped);
                        if one != two {
                            found.push(path.as_path());
                        }
                    }
                    found
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("worker"))
            .collect()
    })
}

fn real_cli(root: &Path, program: &Path) -> String {
    let dir = root.join(program.parent().unwrap());
    let name = program.file_name().unwrap().to_str().unwrap();
    let (code, json) = run(CLI, &dir, &[name], false);
    let (explain_code, text) = run(CLI, &dir, &["--explain", name], false);
    format!(
        "{}\n{}",
        comparable(code, &json),
        comparable(explain_code, &text)
    )
}

#[test]
fn deleting_every_annotation_from_the_corpus_changes_no_answer() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../specs/data");
    let data = fs::canonicalize(data).expect("corpus");
    let mut files = Vec::new();
    adj_files(&data, &mut files);
    files.sort();
    assert!(
        files.len() > 1000,
        "the corpus was not found: {}",
        files.len()
    );

    let scratch = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(scratch.path()).unwrap();
    let (original, stripped) = (root.join("a"), root.join("b"));
    let mut relative = Vec::new();
    let mut changed = 0;
    for file in &files {
        let rel = file.strip_prefix(&data).unwrap().to_path_buf();
        let src = fs::read_to_string(file).expect("read");
        let bare = strip_annotations(&src);
        changed += usize::from(bare != src);
        for (tree, text) in [(&original, &src), (&stripped, &bare)] {
            let to = tree.join(&rel);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, text).unwrap();
        }
        relative.push(rel);
    }
    assert!(changed > 500, "the stripper found too little: {changed}");

    let differences = differing(&original, &stripped, &relative, &real_cli);
    assert!(
        differences.is_empty(),
        "annotations changed something besides annotation fields: {differences:#?}"
    );
}

/// Negative control: a deliberately annotation-reading "build" must be caught.
#[test]
fn the_deletion_check_catches_a_runner_that_reads_annotations() {
    let scratch = tempfile::tempdir().unwrap();
    let (original, stripped) = (scratch.path().join("a"), scratch.path().join("b"));
    let src = "prior 0.4 for h source \"P\" @trust(authoritative)\n? h\n";
    for (tree, text) in [
        (&original, src.to_string()),
        (&stripped, strip_annotations(src)),
    ] {
        fs::create_dir_all(tree).unwrap();
        adj(tree, "p.adj", &text);
    }
    let files = [PathBuf::from("p.adj")];
    assert!(differing(&original, &stripped, &files, &real_cli).is_empty());

    let reads_annotations = |root: &Path, program: &Path| {
        let mut output = real_cli(root, program);
        if fs::read_to_string(root.join(program))
            .unwrap()
            .contains("@trust(authoritative)")
        {
            output.push_str("\nverdict: believed");
        }
        output
    };
    assert_eq!(
        differing(&original, &stripped, &files, &reads_annotations).len(),
        1
    );
}

// ---------------------------------------------------------------------------
// 3. Sensitive runs
// ---------------------------------------------------------------------------

const SECRET: &str = "patient_named_in_an_annotation";

/// Run `binary` sensitively and plainly; the marked value must appear only in
/// the plain run (which proves the path really does print it).
fn assert_withheld(binary: &str, args: &[&str], src: &str, printed_when_plain: bool) {
    let dir = tempfile::tempdir().unwrap();
    adj(dir.path(), "p.adj", src);
    let (_, plain) = run(binary, dir.path(), args, false);
    assert_eq!(
        plain.contains(SECRET),
        printed_when_plain,
        "{args:?}: {plain}"
    );
    let (_, sensitive) = run(binary, dir.path(), args, true);
    assert!(!sensitive.contains(SECRET), "{args:?}: {sensitive}");
    if printed_when_plain {
        assert!(sensitive.contains("[redacted]"), "{args:?}: {sensitive}");
    }
}

#[test]
fn a_sensitive_run_never_prints_an_annotation_value() {
    let recall = format!("relate r(a, b) source \"S\" @note(\"{SECRET}\")\n? r(a, $X)\n");
    let decide = format!("prior 0.4 for h source \"P\" @note(\"{SECRET}\")\n? h\n");
    let uncited = format!(
        "prior 0.4 for h source \"P\"\ncontributes 2.0 from e to h @note(\"{SECRET}\")\nobserve e\n? h\n"
    );
    let formula = format!(
        "formulabook b {{ formula twice(x) = x + x source \"S\" @note(\"{SECRET}\") }}\nobserve x(2)\n? twice(x)\n"
    );
    assert_withheld(CLI, &["p.adj"], &recall, true);
    assert_withheld(CLI, &["p.adj"], &decide, true);
    assert_withheld(CLI, &["--explain", "p.adj"], &decide, true);
    assert_withheld(CLI, &["--explain", "p.adj"], &uncited, true);
    assert_withheld(AUDIT, &["p.adj"], &formula, true);
    assert_withheld(VERIFY, &["p.adj"], &decide, false);

    // Error paths: a lowering error and a parse error that quote the source.
    let duplicate = format!("prior 0.4 for h @k(\"{SECRET}\") @k(\"{SECRET}\")\n");
    let broken = format!("prior 0.4 for h @k(x \"{SECRET}\")\n");
    for binary in [CLI, VERIFY, AUDIT] {
        assert_withheld(binary, &["p.adj"], &duplicate, false);
        let dir = tempfile::tempdir().unwrap();
        adj(dir.path(), "p.adj", &broken);
        let (code, text) = run(binary, dir.path(), &["p.adj"], true);
        assert_ne!(code, Some(0));
        assert!(!text.contains(SECRET), "{text}");
    }
    // The inventory tool parses too, and takes the same care.
    let dir = tempfile::tempdir().unwrap();
    adj(dir.path(), "p.adj", &broken);
    let (code, text) = run(
        env!("CARGO_BIN_EXE_adj-formula-inventory"),
        dir.path(),
        &["p.adj"],
        true,
    );
    assert_ne!(code, Some(0));
    assert!(!text.contains(SECRET), "{text}");
}
