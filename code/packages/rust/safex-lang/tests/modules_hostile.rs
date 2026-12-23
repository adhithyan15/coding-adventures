//! MH3: the hostile suite for snippets and modules, and the attack list of
//! SAFEX23 §11. Every case must end in a value or a typed diagnostic.

#[path = "support/meter.rs"]
mod meter;
#[path = "support/work.rs"]
mod work;

use safex_lang::{
    compile_with, explain_with, Code, CompiledPattern, Diagnostics, LoadError, Lock, MemoryLoader,
    ModuleId, ModuleLoader, Modules, Options, Parameters,
};
use std::cell::RefCell;

/// The most bytes one compile may ask for. The most any here takes is about
/// 220 MB. The work is metered and not timed: a loaded machine is not a
/// defect.
const WORK: u64 = 512 << 20;

fn build_with(
    source: &str,
    modules: &Modules<'_>,
    options: &Options,
) -> Result<CompiledPattern, Diagnostics> {
    let mut out = None;
    let asked = meter::asked(|| {
        out = Some(work::counted_modules("build", source, modules, |modules| {
            compile_with(source, None, &Parameters::new(), options, modules)
        }));
    });
    assert!(asked < WORK, "{asked} bytes allocated");
    out.expect("the work ran")
}

fn build(source: &str, loader: &dyn ModuleLoader) -> Result<CompiledPattern, Diagnostics> {
    build_with(source, &Modules::from_loader(loader), &Options::default())
}

fn codes(source: &str, loader: &dyn ModuleLoader) -> Vec<Code> {
    build(source, loader)
        .err()
        .map_or(Vec::new(), |e| e.codes())
}

fn pattern(step: &str) -> String {
    format!("pattern p:\n    whole text\n    {step}\n")
}

fn memory(modules: &[(String, String)]) -> MemoryLoader {
    let mut out = MemoryLoader::new();
    for (name, source) in modules {
        out.insert(name, source.clone().into_bytes())
            .expect("a name");
    }
    out
}

/// A loader that remembers what it was asked.
struct Spy<L> {
    inner: L,
    asked: RefCell<Vec<(String, usize)>>,
}

impl<L: ModuleLoader> Spy<L> {
    fn new(inner: L) -> Self {
        Spy {
            inner,
            asked: RefCell::new(Vec::new()),
        }
    }

    fn names(&self) -> Vec<String> {
        self.asked.borrow().iter().map(|a| a.0.clone()).collect()
    }
}

impl<L: ModuleLoader> ModuleLoader for Spy<L> {
    fn load(&self, id: &ModuleId, max_bytes: usize) -> Result<Vec<u8>, LoadError> {
        self.asked.borrow_mut().push((id.to_string(), max_bytes));
        self.inner.load(id, max_bytes)
    }
}

/// Any answer at all, whatever was asked.
struct Answer(Result<Vec<u8>, LoadError>);

impl ModuleLoader for Answer {
    fn load(&self, _: &ModuleId, _: usize) -> Result<Vec<u8>, LoadError> {
        self.0.clone()
    }
}

/// Different bytes each time it is asked.
struct Shifting(RefCell<u32>);

impl ModuleLoader for Shifting {
    fn load(&self, _: &ModuleId, _: usize) -> Result<Vec<u8>, LoadError> {
        let mut n = self.0.borrow_mut();
        *n += 1;
        Ok(format!("snippet s:\n    \"v{n}\"\n").into_bytes())
    }
}

// ---------------------------------------------------------------- cycles

/// `m0 -> m1 -> ... -> m(n-1) -> m0`, entered from the file.
fn ring(n: usize) -> Vec<(String, String)> {
    (0..n)
        .map(|i| {
            (
                format!("m{i}"),
                format!("use \"m{}\" as q\nsnippet s{i}:\n    \"a\"\n", (i + 1) % n),
            )
        })
        .collect()
}

#[test]
fn import_cycles_of_every_length() {
    work::watched(|| {
        for n in 1..=64 {
            let held = memory(&ring(n));
            let e = build(&format!("use \"m0\" as q\n{}", pattern("\"a\"")), &held)
                .expect_err("a cycle");
            assert_eq!(e.codes(), [Code::ImportCycle], "{n}");
            assert!(e.to_string().contains("m0"), "{e}");
            assert!(e.to_string().len() < 1000, "the message stays short");
        }
    });
}

#[test]
fn snippet_cycles_direct_indirect_and_through_an_argument() {
    work::watched(|| {
        for body in [
            "snippet f:\n    f\n",
            "snippet f:\n    g\nsnippet g:\n    h\nsnippet h:\n    \"x\", f\n",
            "snippet f:\n    g (f)\nsnippet g (x):\n    x\n",
            "snippet f:\n    g (g (f))\nsnippet g (x):\n    x\n",
            // Never reached by substitution of `p`, and still rejected.
            "snippet f:\n    f\nsnippet ok:\n    \"x\"\n",
        ] {
            let e = build(&format!("{body}{}", pattern("\"a\"")), &MemoryLoader::new())
                .expect_err(body);
            assert_eq!(e.codes(), [Code::SnippetCycle], "{body}");
            assert!(e.to_string().contains("->"), "{e}");
        }
    });
}

// ---------------------------------------------------------------- chains

/// A chain of imports `n` long, ending in a snippet used from the top.
fn import_chain(n: usize) -> Vec<(String, String)> {
    (0..n)
        .map(|i| {
            let source = if i + 1 == n {
                format!("snippet s{i}:\n    \"a\"\n")
            } else {
                format!(
                    "use s{next} from \"m{next}\"\nsnippet s{i}:\n    s{next}\n",
                    next = i + 1
                )
            };
            (format!("m{i}"), source)
        })
        .collect()
}

#[test]
fn import_depth_at_the_limit_and_one_past() {
    work::watched(|| {
        for (n, accepted) in [(16, true), (17, false)] {
            let out = build(
                &format!("use s0 from \"m0\"\n{}", pattern("s0")),
                &memory(&import_chain(n)),
            );
            match out {
                Ok(p) => assert!(accepted && p.is_match("a").unwrap(), "{n}"),
                Err(e) => assert!(!accepted && e.codes() == [Code::ModuleLimit], "{n}: {e}"),
            }
        }
    });
}

fn use_chain(n: usize) -> String {
    let mut out = String::new();
    for i in 0..n - 1 {
        out.push_str(&format!("snippet s{i}:\n    s{}\n", i + 1));
    }
    out.push_str(&format!("snippet s{}:\n    \"a\"\n", n - 1));
    out
}

#[test]
fn use_depth_at_the_limit_and_one_past() {
    work::watched(|| {
        for (n, accepted) in [(32, true), (33, false), (3000, false)] {
            let out = codes(
                &format!("{}{}", use_chain(n), pattern("s0")),
                &MemoryLoader::new(),
            );
            if accepted {
                assert_eq!(out, [], "{n}");
            } else {
                assert!(
                    out == [Code::CompileLimit] || out == [Code::SourceTooLarge],
                    "{n}: {out:?}"
                );
            }
        }
    });
}

// ------------------------------------------------------------- expansion

/// SAFEX23 §11.2: each body uses the next twice.
fn body_doubling(levels: usize, leaf: &str) -> String {
    let mut out = String::new();
    for i in 0..levels {
        out.push_str(&format!("snippet s{i}:\n    s{n}\n    s{n}\n", n = i + 1));
    }
    out.push_str(&format!("snippet s{levels}:\n    {leaf}\n"));
    out
}

/// SAFEX23 §11.2: each passes its argument doubled.
fn argument_doubling(levels: usize) -> String {
    let mut out = String::new();
    for i in 0..levels {
        out.push_str(&format!("snippet s{i} (x):\n    s{} ((x, x))\n", i + 1));
    }
    out.push_str(&format!("snippet s{levels} (x):\n    x\n"));
    out
}

#[test]
fn thirty_levels_of_doubling_are_refused_by_size() {
    work::watched(|| {
        for source in [
            format!("{}{}", body_doubling(30, "\"a\""), pattern("s0")),
            format!("{}{}", argument_doubling(30), pattern("s0 (\"a\")")),
            // Enough to overflow 64 bits, were the arithmetic not saturating.
            {
                let mut wide = String::new();
                for i in 0..30 {
                    let uses = vec![format!("s{}", i + 1); 10].join(", ");
                    wide.push_str(&format!("snippet s{i}:\n    {uses}\n"));
                }
                format!("{wide}snippet s30:\n    \"a\"\n{}", pattern("s0"))
            },
        ] {
            assert_eq!(codes(&source, &MemoryLoader::new()), [Code::ExpansionLimit]);
        }
    });
}

#[test]
fn expansion_at_the_budget_and_one_past() {
    work::watched(|| {
        // `s0` is `n` literals; the size counts each and the use itself.
        let lib = |n: usize| {
            format!(
                "snippet s0:\n    {}\n{}",
                vec!["\"a\""; n].join(", "),
                pattern("s0")
            )
        };
        let options = Options {
            modules: safex_lang::ModuleLimits {
                max_inline_expansion: 11,
                ..Default::default()
            },
            ..Default::default()
        };
        for (n, accepted) in [(10, true), (11, false)] {
            let out = build_with(&lib(n), &Modules::none(), &options);
            assert_eq!(out.is_ok(), accepted, "{n}: {:?}", out.err());
        }
    });
}

#[test]
fn bytes_are_budgeted_as_well_as_steps() {
    work::watched(|| {
        // Few steps, long text.
        let literal = format!("\"{}\"", "a".repeat(2000));
        let source = format!("{}{}", body_doubling(10, &literal), pattern("s0"));
        assert_eq!(codes(&source, &MemoryLoader::new()), [Code::ExpansionLimit]);
        // Long names, which grow with every qualification.
        let name = "n".repeat(3000);
        let source = format!(
            "{}{}",
            body_doubling(10, &format!("capture {name}: digit, \"-\"")),
            pattern("s0")
        );
        assert_eq!(codes(&source, &MemoryLoader::new()), [Code::ExpansionLimit]);
        // Long snippet names are not copied per instance.
        let name = "m".repeat(20_000);
        let source = format!(
            "snippet {name}:\n    \"a\"\nsnippet w:\n    {name}, {name}\n{}{}",
            body_doubling(9, "w"),
            pattern("s0")
        );
        let out = codes(&source, &MemoryLoader::new());
        assert!(
            out.is_empty()
                || out.contains(&Code::WorkspaceLimit)
                || out.contains(&Code::CompileLimit)
                || out.contains(&Code::AmbiguityCheckLimit),
            "{out:?}"
        );
    });
}

#[test]
fn expansion_across_modules_is_counted_together() {
    work::watched(|| {
        let modules: Vec<(String, String)> = (0..16)
        .map(|i| {
            let source = if i == 15 {
                format!("snippet s{i}:\n    \"a\"\n")
            } else {
                let n = i + 1;
                format!("use s{n} from \"m{n}\"\nuse s{n} as t{n} from \"m{n}\"\nsnippet s{i}:\n    s{n}, t{n}, s{n}, t{n}\n")
            };
            (format!("m{i}"), source)
        })
        .collect();
        let held = Spy::new(memory(&modules));
        let out = codes(&format!("use s0 from \"m0\"\n{}", pattern("s0")), &held);
        assert_eq!(out, [Code::ExpansionLimit]);
        assert_eq!(held.names().len(), 16);
    });
}

/// Each module imports the next twice. 2^16 paths; 16 loads.
#[test]
fn exponential_diamonds_cost_one_load_a_module() {
    work::watched(|| {
        let modules: Vec<(String, String)> = (0..16)
        .map(|i| {
            let source = if i == 15 {
                format!("snippet s{i}:\n    \"a\"\n")
            } else {
                let n = i + 1;
                format!("use s{n} from \"m{n}\"\nuse s{n} as t{n} from \"m{n}\"\nsnippet s{i}:\n    either s{n} or t{n}\n")
            };
            (format!("m{i}"), source)
        })
        .collect();
        let held = Spy::new(memory(&modules));
        let out = build(
            &format!(
                "use s0 from \"m0\"\nuse s0 as t0 from \"m0\"\n{}",
                pattern("\"b\"")
            ),
            &held,
        );
        assert!(out.is_ok(), "{:?}", out.err());
        assert_eq!(held.names().len(), 16);
    });
}

// ------------------------------------------------------------ many things

#[test]
fn module_count_at_the_limit_and_one_past() {
    work::watched(|| {
        for (n, accepted) in [(64, true), (65, false), (2000, false)] {
            let modules: Vec<(String, String)> = (0..n)
                .map(|i| (format!("m{i}"), format!("snippet s{i}:\n    \"a\"\n")))
                .collect();
            let imports: String = (0..n)
                .map(|i| format!("use s{i} from \"m{i}\"\n"))
                .collect();
            let held = Spy::new(memory(&modules));
            let out = codes(&format!("{imports}{}", pattern("s0")), &held);
            if accepted {
                assert_eq!(out, [], "{n}");
            } else {
                assert_eq!(out, [Code::ModuleLimit], "{n}");
                assert_eq!(held.names().len(), 64, "nothing is loaded past the limit");
            }
        }
    });
}

#[test]
fn many_names_in_long_lists_are_looked_up_not_scanned() {
    work::watched(|| {
        let names: Vec<String> = (0..1200).map(|i| format!("s{i}")).collect();
        let module: String = names
            .iter()
            .map(|n| format!("snippet {n}:\n    \"a\"\n"))
            .collect();
        let source = format!("use {} from \"m\"\n{}", names.join(", "), pattern("s0"));
        let out = codes(&source, &memory(&[("m".into(), module)]));
        assert_eq!(out, []);
    });
}

#[test]
fn bytes_and_tokens_are_shared_by_the_whole_set() {
    work::watched(|| {
        let big = format!("snippet s:\n    \"a\"\n{}", "# pad\n".repeat(10_000));
        let held = Spy::new(memory(&[
            ("a".into(), big.clone()),
            ("b".into(), big.clone()),
        ]));
        let source = format!("use \"a\" as a_m\nuse \"b\" as b_m\n{}", pattern("\"x\""));
        let total = 100_000;
        let options = Options {
            modules: safex_lang::ModuleLimits {
                max_total_source_bytes: total,
                ..Default::default()
            },
            ..Default::default()
        };
        let e = build_with(&source, &Modules::from_loader(&held), &options)
            .expect_err("over the total");
        assert_eq!(e.codes(), [Code::Loader]);
        let asked = held.asked.borrow();
        assert_eq!(asked[1].1, total - source.len() - big.len(), "what is left");

        let steps = format!("snippet s:\n    {}\n", vec!["digit"; 40].join(", "));
        let held = memory(&[("a".into(), steps.clone()), ("b".into(), steps)]);
        let options = Options {
            source: safex_lang::SourceLimits {
                max_tokens: 150,
                ..Default::default()
            },
            ..Default::default()
        };
        let e = build_with(&source, &Modules::from_loader(&held), &options).expect_err("tokens");
        assert_eq!(e.codes(), [Code::TooComplex], "{e}");
    });
}

// ----------------------------------------------------------------- names

#[test]
fn std_names_never_reach_a_loader() {
    work::watched(|| {
        for name in ["std", "std/datetime", "std/anything/at/all"] {
            let held = Spy::new(Answer(Ok(b"snippet s:\n    \"a\"\n".to_vec())));
            let out = codes(&format!("use s from \"{name}\"\n{}", pattern("s")), &held);
            assert_eq!(out, [Code::ModuleName], "{name}");
            assert!(held.names().is_empty(), "{name}");
        }
    });
}

#[test]
fn bad_names_never_reach_a_loader() {
    work::watched(|| {
        for name in [
            "..",
            "../secret",
            "a/../../etc/passwd",
            "/etc/passwd",
            "C:/x",
            "a\\\\b",
            "http://x",
            "a%2e%2e",
            "CON",
            "nul",
            "a/com1",
            "a.safex",
            "a\\u{0}",
            "\\u{0430}cme",
            "",
            "a//b",
        ] {
            let held = Spy::new(Answer(Err(LoadError::NotFound)));
            let out = codes(&format!("use s from \"{name}\"\n{}", pattern("s")), &held);
            assert!(
                out == [Code::ModuleName]
                    || out == [Code::LexEscape]
                    || out == [Code::LexCharacter],
                "{name:?}: {out:?}"
            );
            assert!(held.names().is_empty(), "{name:?}");
        }
    });
}

#[test]
fn similar_module_names_are_different_modules() {
    work::watched(|| {
        let held = memory(&[
            ("a-b".into(), "snippet s:\n    \"dash\"\n".into()),
            ("a_b".into(), "snippet s:\n    \"under\"\n".into()),
        ]);
        let p = build(&format!("use s from \"a_b\"\n{}", pattern("s")), &held).expect("compiles");
        assert_eq!(p.is_match("under"), Ok(true));
        // And two names for two modules cannot silently be one snippet.
        let out = codes(
            &format!("use s from \"a_b\"\nuse s from \"a-b\"\n{}", pattern("s")),
            &held,
        );
        assert_eq!(out, [Code::NameCollision]);
    });
}

// --------------------------------------------------------------- loaders

#[test]
fn a_module_is_read_once_and_what_is_hashed_is_what_is_parsed() {
    work::watched(|| {
        let held = Spy::new(Shifting(RefCell::new(0)));
        let source = format!(
            "use s from \"m\"\nuse s as t from \"m\"\n{}",
            pattern("s, t")
        );
        let p = build(&source, &held).expect("compiles");
        assert_eq!(held.names(), ["m"]);
        assert_eq!(p.is_match("v1v1"), Ok(true));

        let shifting = Shifting(RefCell::new(0));
        let mut lock = Lock::current();
        lock.pin("m", b"snippet s:\n    \"v1\"\n").unwrap();
        let pinned = Modules::from_loader(&shifting).pinned(&lock);
        assert!(build_with(&source, &pinned, &Options::default()).is_ok());
        // The second compilation gets other bytes, and the lock notices.
        let e = build_with(&source, &pinned, &Options::default()).expect_err("changed");
        assert_eq!(e.codes(), [Code::LockMismatch]);
    });
}

#[test]
fn a_lock_is_checked_before_a_byte_is_parsed_or_shown() {
    work::watched(|| {
        let secret = "SECRET-CONTENT ??? \"unterminated";
        let held = memory(&[("m".into(), secret.into())]);
        let source = format!("use s from \"m\"\n{}", pattern("s"));
        let good = {
            let mut l = Lock::current();
            l.pin("m", secret.as_bytes()).unwrap();
            l
        };
        let mut wrong_hash = good.clone();
        wrong_hash.pin("m", b"other").unwrap();
        let mut unlisted = good.clone();
        unlisted.modules.clear();
        let mut core = good.clone();
        core.core_version = "9.9.9".into();
        let mut std_version = good.clone();
        std_version.std_version = "7".into();
        for (lock, asked) in [
            (&wrong_hash, 1),
            (&unlisted, 0),
            (&core, 0),
            (&std_version, 0),
        ] {
            let spy = Spy::new(held.clone());
            let e = build_with(
                &source,
                &Modules::from_loader(&spy).pinned(lock),
                &Options::default(),
            )
            .expect_err("locked");
            assert_eq!(e.codes(), [Code::LockMismatch], "{e}");
            assert!(!e.render(&source).contains("SECRET"), "{e}");
            assert_eq!(spy.names().len(), asked);
        }
        // With the right lock the module is parsed, and is then refused for
        // what it says.
        let out = build_with(
            &source,
            &Modules::from_loader(&held).pinned(&good),
            &Options::default(),
        )
        .expect_err("not SafeX");
        assert_ne!(out.codes(), [Code::LockMismatch]);
    });
}

#[test]
fn a_loader_that_fails_over_returns_or_lies_is_refused() {
    work::watched(|| {
        let source = format!("use s from \"m\"\n{}", pattern("s"));
        let huge = vec![b'#'; 2 << 20];
        for answer in [
            Err(LoadError::NotFound),
            Err(LoadError::TooLarge),
            Err(LoadError::Refused("disk on fire".into())),
            Err(LoadError::Refused(format!(
                "\u{1b}[2J\u{202e}{}",
                "x".repeat(10_000)
            ))),
            Ok(huge),
        ] {
            let loader = Answer(answer);
            let e = build(&source, &loader).expect_err("refused");
            assert_eq!(e.codes(), [Code::Loader], "{e}");
            let shown = e.to_string();
            assert!(shown.len() < 1000, "{}", shown.len());
            assert!(
                !shown.contains('\u{1b}') && !shown.contains('\u{202e}'),
                "{shown}"
            );
        }
        // Bytes that are not text.
        let e = build(&source, &Answer(Ok(vec![0xff, 0xfe]))).expect_err("not UTF-8");
        assert_eq!(e.codes(), [Code::LexCharacter]);
    });
}

#[test]
fn a_modules_hidden_characters_are_refused_as_in_any_source() {
    work::watched(|| {
        for text in [
            "snippet s:\n    \"a\u{202e}\"\n",
            "snippet s:\n    \"a\u{200b}\"\n",
        ] {
            let out = codes(
                &format!("use s from \"m\"\n{}", pattern("s")),
                &memory(&[("m".into(), text.into())]),
            );
            assert_eq!(out, [Code::LexInvisible]);
        }
    });
}

// ----------------------------------------------------- captures and seams

/// SAFEX23 §4.3: a hidden capture that a comparison reads stays in the tree
/// that is checked. The VM does not run the comparison yet, so the matching
/// behaviour on `"xxxx!"` cannot be tested.
#[test]
fn the_hidden_equality_example_is_refused() {
    work::watched(|| {
        let source = format!(
        "snippet s:\n    capture m: between 1 and 2 of \"x\"\n    optional \"x\"\n    the same text as m\n    \"!\"\n{}",
        pattern("s")
    );
        assert_eq!(
            codes(&source, &MemoryLoader::new()),
            // The rule that would be lost if the hidden capture were dropped
            // before the check.
            [Code::SameTextPrefixSplit]
        );
    });
}

#[test]
fn every_kind_of_ambiguity_at_a_seam_names_the_path() {
    work::watched(|| {
        for (lib, steps, code) in [
        (
            "snippet left:\n    optional \"a\"\nsnippet right:\n    optional \"a\"\n",
            "capture x: left\n    capture y: right",
            Code::AmbiguousSteps,
        ),
        (
            "snippet any_digits:\n    digits\nsnippet one_digit:\n    \"1\"\n",
            "either any_digits or one_digit",
            Code::AmbiguousChoice,
        ),
        (
            "snippet maybe:\n    optional capture v: optional \"a\"\n",
            "capture o: maybe",
            Code::AmbiguousRepetition,
        ),
        (
            "snippet words:\n    letters, repeated, separated by \",\"\nsnippet tail:\n    capture t: optional \",x\"\n",
            "words\n    capture z: tail",
            Code::AmbiguousSeparator,
        ),
    ] {
        let e = build(&format!("{lib}{}", pattern(steps)), &MemoryLoader::new())
            .expect_err(steps);
        assert!(e.codes().contains(&code), "{steps}: {e}");
        assert!(e.to_string().contains("(via p › "), "{e}");
    }
    });
}

#[test]
fn placement_and_duplicate_rules_apply_through_snippets() {
    work::watched(|| {
        let lib =
            "snippet c:\n    capture n: digit\nsnippet repeated_x (x):\n    any number of x\n";
        for (step, code) in [
            ("any number of c", Code::CaptureInRepetition),
            ("any number of (c, \";\")", Code::CaptureInRepetition),
            // Through a parenthesized argument, repeated by the snippet.
            (
                "repeated_x ((capture m: digit, \";\"))",
                Code::CaptureInRepetition,
            ),
            ("not after c\n    digit", Code::Placement),
            ("not before (\"x\", c)\n    digit", Code::Placement),
            ("any character except c", Code::Syntax),
            (
                "capture d: c\n    \"-\"\n    capture d: c",
                Code::CaptureDuplicate,
            ),
        ] {
            let out = codes(&format!("{lib}{}", pattern(step)), &MemoryLoader::new());
            assert!(out.contains(&code), "{step}: {out:?}");
        }
    });
}

// ----------------------------------------------------------------- stacks

/// The README's stacks: a release build, and an unoptimised one.
const STACK: usize = if cfg!(debug_assertions) {
    2 * 1024 * 1024
} else {
    256 * 1024
};

#[test]
fn the_documented_stack_is_enough_for_the_deepest_linking() {
    work::watched(|| {
        // Deep bodies, chained: the written-out tree is far deeper than any one
        // body, and must be stopped while it is being written.
        let chain = |levels: usize, wraps: usize| {
            let mut out = String::new();
            for i in 0..levels {
                out.push_str(&format!(
                    "snippet s{i}:\n    {}s{}\n",
                    "optional ".repeat(wraps),
                    i + 1
                ));
            }
            out.push_str(&format!("snippet s{levels}:\n    digit\n"));
            format!("{out}{}", pattern("s0"))
        };
        let forwarding = {
            let mut out = String::new();
            for i in 0..31 {
                out.push_str(&format!("snippet f{i} (x):\n    f{} (x)\n", i + 1));
            }
            format!("{out}snippet f31 (x):\n    x\n{}", pattern("f0 (\"a\")"))
        };
        let sources = vec![
            chain(1, 30),
            chain(31, 1),
            chain(31, 30),
            forwarding,
            format!("{}{}", use_chain(32), pattern("s0")),
        ];
        std::thread::Builder::new()
            .stack_size(STACK)
            .spawn(move || {
                for source in sources {
                    let loader = MemoryLoader::new();
                    let modules = Modules::from_loader(&loader);
                    work::counted_modules("deepest", &source, &modules, |modules| {
                        let none = Parameters::new();
                        let _ = compile_with(&source, None, &none, &Options::default(), modules);
                    });
                    work::counted_modules("deepest, explained", &source, &modules, |modules| {
                        let none = Parameters::new();
                        let _ = explain_with(&source, &none, &Options::default(), modules);
                    });
                }
            })
            .expect("thread")
            .join()
            .expect("no overflow");
    });
}
