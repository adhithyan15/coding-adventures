//! # Who implements `BoardHal` (BVM22a, step 3.1a)
//!
//! Step 3.2 changes the shape of `BoardHal`, which breaks every
//! implementation at once. So the implementations are counted: the ports, and
//! the two in the shared fake (`support/fake_hal.rs`). A test that wants a
//! board writes a `HalModel` for the shared fake, not another `impl`.
//!
//! This file reads every Rust source under `code/` that could hold one and
//! requires the list to be **exactly** [`ALLOWED`]: a new implementation
//! fails, and so does a listed one that has gone, so the list cannot rot.
//!
//! ```text
//!   source text --strip comments, strings--> tokens --find--> offences
//!       an offence is:  impl ... BoardHal (<..>)? for X      (an implementation)
//!                       BoardHal as Other                    (hides later ones)
//!                       name!(.. BoardHal ..)                 (a macro may write one)
//! ```
//!
//! It is a lexical scan, not a compiler: a macro that builds the trait's name
//! from pieces would get past it. It also runs only when `board-vm-runtime`
//! is tested, so an `impl` added elsewhere is caught the next time this crate
//! is built, not necessarily by the change that added it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use board_vm_runtime as hal_runtime;
use board_vm_runtime::{BoardHal, HalError, Level};
#[path = "support/fake_hal.rs"]
mod fake_hal;
use fake_hal::{FakeHal, Fault, HalModel, FALLIBLE};

/// Every file that may implement `BoardHal`, and how many times.
const ALLOWED: &[(&str, usize)] = &[
    // The shared fakes: `FakeHal` and `BareHal`.
    (
        "packages/rust/board-vm-runtime/tests/support/fake_hal.rs",
        2,
    ),
    // The ports.
    ("packages/rust/board-vm-arduino/src/lib.rs", 1),
    ("packages/rust/board-vm-esp32/src/lib.rs", 1),
    ("packages/rust/board-vm-loopback/src/lib.rs", 1),
    ("packages/rust/board-vm-pico/src/lib.rs", 1),
    ("packages/rust/board-vm-uno-r4/src/lib.rs", 1),
    // The BVM20 benchmark: the device's HAL, and the host's reference HAL
    // that records the trace the device is compared against. Both are part of
    // the benchmark program, not test fakes.
    ("fixtures/board-vm/esp32-bench/firmware/src/lib.rs", 1),
    ("fixtures/board-vm/esp32-bench/host/src/recording.rs", 1),
];

/// BVM22a's design proof defines a `BoardHal` trait of its own. It does not
/// implement the runtime's, and step 3.2 deletes it.
const OWN_TRAIT: &str = "fixtures/board-vm/bvm22-image-poc/";

/// Blank out comments, string literals and character literals, keeping
/// everything else, so that only code can match.
fn code_only(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '/' && at(i + 1) == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && at(i + 1) == '*' {
            // Block comments nest in Rust.
            let mut depth = 0;
            loop {
                if at(i) == '/' && at(i + 1) == '*' {
                    depth += 1;
                    i += 2;
                } else if at(i) == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
                if depth == 0 || i >= chars.len() {
                    break;
                }
            }
            out.push(' ');
        } else if c == 'r' && (at(i + 1) == '"' || at(i + 1) == '#') && raw_hashes(&chars, i) {
            // r"..", r#".."#, and br".." (the `b` was copied as code).
            let mut hashes = 0;
            i += 1;
            while at(i) == '#' {
                hashes += 1;
                i += 1;
            }
            i += 1;
            while i < chars.len() && !(chars[i] == '"' && (1..=hashes).all(|k| at(i + k) == '#')) {
                i += 1;
            }
            i += 1 + hashes;
            out.push(' ');
        } else if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            out.push(' ');
        } else if c == '\'' && (at(i + 1) == '\\' || at(i + 2) == '\'') {
            // A character literal, not a lifetime.
            i += 2;
            while i < chars.len() && chars[i] != '\'' {
                i += 1;
            }
            i += 1;
            out.push(' ');
        } else if word(c) {
            // Copy a whole word, so an `r` inside one never starts a string.
            while word(at(i)) {
                out.push(at(i));
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// Whether the `r` at `i` really opens a raw string (`r#ident` does not).
fn raw_hashes(chars: &[char], i: usize) -> bool {
    let mut j = i + 1;
    while chars.get(j) == Some(&'#') {
        j += 1;
    }
    chars.get(j) == Some(&'"')
}

/// Words and single punctuation characters.
fn tokens(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in code.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        if !c.is_whitespace() {
            out.push(c.to_string());
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// How many offences a source file holds.
fn offences(source: &str) -> usize {
    let t = tokens(&code_only(source));
    let is = |i: usize, s: &str| t.get(i).is_some_and(|x| x == s);
    let mut found = 0;
    // For each open delimiter, whether it is inside a macro invocation.
    let mut groups: Vec<bool> = Vec::new();
    for i in 0..t.len() {
        match t[i].as_str() {
            "(" | "[" | "{" => {
                let invoked = i >= 1 && is(i - 1, "!");
                let inside = groups.last().copied().unwrap_or(false);
                groups.push(inside || invoked);
            }
            ")" | "]" | "}" => {
                groups.pop();
            }
            "BoardHal" => {
                // Skip the trait's generic arguments, should it grow any.
                let mut j = i + 1;
                if is(j, "<") {
                    let mut depth = 0;
                    while j < t.len() {
                        depth += i32::from(t[j] == "<") - i32::from(t[j] == ">");
                        j += 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
                let after_impl = t[..i]
                    .iter()
                    .rev()
                    .take_while(|x| !matches!(x.as_str(), "{" | "}" | ";"))
                    .any(|x| x == "impl");
                let implementation = is(j, "for") && after_impl;
                // `<H as BoardHal>` is a path; `BoardHal as X` is a rename.
                let renamed = is(i + 1, "as");
                // Anywhere inside a macro invocation the macro may turn the
                // name into an `impl`, whatever surrounds it. Only a path
                // into the trait (`BoardHal::now_ms`), `<H as BoardHal>` and
                // a last generic argument (`BoardHal>`) are plainly uses.
                let path = is(i + 1, ":") && is(i + 2, ":");
                let argument = groups.last().copied().unwrap_or(false)
                    && !(i >= 1 && is(i - 1, "as"))
                    && !path
                    && !is(i + 1, ">");
                found += usize::from(implementation || renamed || argument);
            }
            _ => {}
        }
    }
    found
}

/// Every `.rs` file below `dir`, skipping build output.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let entry = entry.expect("directory entry");
        let path = entry.path();
        let kind = entry.file_type().expect("file type");
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if kind.is_dir() {
            if name != "target" && name != "node_modules" && !name.starts_with('.') {
                rust_files(&path, out);
            }
        } else if kind.is_file() && name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// What differs between the tree and [`ALLOWED`]; empty when they agree.
fn differences(found: &BTreeMap<String, usize>) -> Vec<String> {
    let allowed: BTreeMap<&str, usize> = ALLOWED.iter().copied().collect();
    let mut out = Vec::new();
    for (path, count) in found {
        let expected = allowed.get(path.as_str()).copied().unwrap_or(0);
        if *count != expected {
            out.push(format!("{path}: {count} found, {expected} allowed"));
        }
    }
    for (path, expected) in &allowed {
        if !found.contains_key(*path) {
            out.push(format!("{path}: 0 found, {expected} allowed"));
        }
    }
    out
}

fn code_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

#[test]
fn only_the_ports_and_the_shared_fake_implement_board_hal() {
    let root = code_root();
    let mut files = Vec::new();
    for area in ["packages/rust", "fixtures", "programs"] {
        let dir = root.join(area);
        // A sparse checkout may leave `programs` out; the other two hold
        // files the list names, so their absence fails below.
        if dir.is_dir() {
            rust_files(&dir, &mut files);
        }
    }
    let mut found = BTreeMap::new();
    for file in files {
        let relative = file
            .strip_prefix(&root)
            .expect("under code/")
            .to_string_lossy()
            .replace('\\', "/");
        if relative.starts_with(OWN_TRAIT) {
            continue;
        }
        let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{relative}: {e}"));
        let source = String::from_utf8_lossy(&bytes);
        if !source.contains("BoardHal") {
            continue;
        }
        let count = offences(&source);
        if count > 0 {
            found.insert(relative, count);
        }
    }
    let differences = differences(&found);
    assert!(
        differences.is_empty(),
        "BoardHal implementations changed. A test board is a `HalModel` for the \
         shared fake, not a new `impl BoardHal`:\n{}",
        differences.join("\n")
    );
}

/// The control: the scan sees what it must, ignores what it must, and a new
/// file makes the comparison fail.
#[test]
fn the_scan_finds_a_new_implementation() {
    for offending in [
        "impl BoardHal for Extra {}",
        "impl<B: Backend> board_vm_runtime::BoardHal\n    for Extra<B> where B: Copy {}",
        "use board_vm_runtime::BoardHal as Hal; impl Hal for Extra {}",
        "backend!(board_vm_runtime::BoardHal, Extra);",
        "hal_impl!(BoardHal for Extra { });",
        "m!{ BoardHal; Extra }",
        "m!(Extra => board_vm_runtime::BoardHal { .. });",
        "macro_rules! m { ($n:ident) => { impl BoardHal for $n {} } }",
        "let q = '\"'; impl BoardHal for Extra {}",
    ] {
        assert!(offences(offending) > 0, "missed: {offending}");
    }
    for innocent in [
        "// impl BoardHal for Extra {}",
        "/* /* */ impl BoardHal for Extra {} */",
        "/// impl BoardHal for Extra {}\nfn f() {}",
        "let s = \"impl BoardHal for Extra\";",
        "let s = r#\"a \" impl BoardHal for Extra\"#;",
        "impl<H: BoardHal> Runtime<H> {}",
        "assert_eq!(BoardHal::now_ms(&h), <H as BoardHal>::now_ms(&h));",
        "impl<H: BoardHal + 'static> Drop for Server<H> {}",
        "fn f<'a, H>(h: &'a H) where H: BoardHal { <H as BoardHal>::now_ms(h); }",
    ] {
        assert_eq!(offences(innocent), 0, "false alarm: {innocent}");
    }

    let mut tree: BTreeMap<String, usize> = ALLOWED
        .iter()
        .map(|&(path, count)| (path.to_string(), count))
        .collect();
    assert!(differences(&tree).is_empty());
    tree.insert("packages/rust/board-vm-device/tests/new.rs".into(), 1);
    assert_eq!(differences(&tree).len(), 1, "a new file must be reported");
    tree.remove("packages/rust/board-vm-device/tests/new.rs");
    tree.insert(ALLOWED[0].0.into(), ALLOWED[0].1 + 1);
    assert_eq!(differences(&tree).len(), 1, "one more in a listed file");
    tree.remove(ALLOWED[0].0);
    assert_eq!(differences(&tree).len(), 1, "a listed one that has gone");
}

/// Every method name declared in `pub trait BoardHal`.
fn trait_methods(runtime: &str) -> Vec<String> {
    let t = tokens(&code_only(runtime));
    let start = t
        .windows(3)
        .position(|w| w == ["trait", "BoardHal", "{"])
        .expect("the trait");
    let mut depth = 0;
    let mut names = Vec::new();
    for i in start + 2..t.len() {
        match t[i].as_str() {
            "{" => depth += 1,
            "}" => depth -= 1,
            "fn" if depth == 1 => names.push(t[i + 1].clone()),
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    names
}

/// The shared fake must implement every method, or a test would get the
/// trait's default without the call being recorded or failed.
#[test]
fn the_shared_fake_writes_every_method_of_the_trait() {
    let methods = trait_methods(include_str!("../src/lib.rs"));
    assert!(methods.len() > 60, "only {} methods seen", methods.len());
    let fake = tokens(&code_only(include_str!("support/fake_hal.rs")));
    let end = fake
        .windows(3)
        .position(|w| w == ["pub", "struct", "BareHal"])
        .expect("BareHal follows FakeHal");
    let written = |name: &str| fake[..end].windows(2).any(|w| w[0] == "fn" && w[1] == name);
    let missing: Vec<&String> = methods.iter().filter(|name| !written(name)).collect();
    assert!(missing.is_empty(), "not in FakeHal: {missing:?}");
    assert!(!written("a_method_nobody_wrote"));
}

/// A board that only remembers how often its pin was written.
#[derive(Default)]
struct Writes(u32);

impl HalModel for Writes {
    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        self.0 += 1;
        Ok(())
    }
}

/// The fake itself: every call is in the journal, and a planned fault fails
/// exactly as many calls as it says, before or after the board acts.
#[test]
fn the_shared_fake_records_every_call_and_fails_where_told() {
    let mut hal: FakeHal<Writes> = FakeHal::default();
    for after_driving in [false, true] {
        hal.fail(Fault {
            method: "gpio_write",
            error: HalError::BoardFault,
            times: 1,
            after_driving,
        });
        let before = hal.0;
        assert_eq!(hal.gpio_write(1, Level::High), Err(HalError::BoardFault));
        assert_eq!(hal.0, before + u32::from(after_driving));
        assert_eq!(hal.gpio_write(1, Level::Low), Ok(()), "recovered");
    }
    assert_eq!(hal.now_ms(), 0);
    let journal = hal.journal();
    assert_eq!(journal.len(), 5);
    assert_eq!(
        (journal[0].method, journal[0].args.as_slice()),
        ("gpio_write", &[1, 1][..])
    );
    assert_eq!(journal[4].method, "now_ms");
}

/// A fault that names no fallible method is refused: it could never fire.
#[test]
#[should_panic(expected = "no method `gpio_wrtie`")]
fn a_misspelt_fault_is_refused() {
    let mut hal: FakeHal<Writes> = FakeHal::default();
    hal.fail(Fault {
        method: "gpio_wrtie",
        error: HalError::BoardFault,
        times: 1,
        after_driving: false,
    });
}

/// A test that plans a failure and never reaches it has injected nothing.
#[test]
#[should_panic(expected = "planned faults never fired")]
fn an_unused_fault_fails_the_test() {
    let mut hal: FakeHal<Writes> = FakeHal::default();
    assert!(FALLIBLE.contains(&"gpio_write"));
    assert!(!FALLIBLE.contains(&"now_ms"));
    hal.fail(Fault {
        method: "gpio_write",
        error: HalError::BoardFault,
        times: 2,
        after_driving: false,
    });
    assert!(hal.gpio_write(1, Level::High).is_err());
}
