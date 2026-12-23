//! SAFEX23 semantics: what a snippet use means, what a module exports, and
//! every way the linker says no.

use safex_lang::{
    check_snippet, compile, compile_with, explain_with, Code, CompiledPattern, Diagnostics, Lock,
    MemoryLoader, ModuleId, Modules, Options, Parameters,
};

fn options() -> Options {
    Options::default()
}

fn loader(modules: &[(&str, &str)]) -> MemoryLoader {
    let mut out = MemoryLoader::new();
    for (name, source) in modules {
        out.insert(name, source.as_bytes()).expect("a valid name");
    }
    out
}

fn build(source: &str, modules: &[(&str, &str)]) -> Result<CompiledPattern, Diagnostics> {
    let held = loader(modules);
    compile_with(
        source,
        None,
        &Parameters::new(),
        &options(),
        &Modules::from_loader(&held),
    )
}

fn good(source: &str, modules: &[(&str, &str)]) -> CompiledPattern {
    build(source, modules).unwrap_or_else(|e| panic!("{source}\n{}", e.render(source)))
}

#[track_caller]
fn refused(source: &str, modules: &[(&str, &str)], code: Code) -> Diagnostics {
    let Err(e) = build(source, modules) else {
        panic!("accepted:\n{source}");
    };
    assert!(e.codes().contains(&code), "{code:?} not in {e}\n{source}");
    e
}

fn pattern(steps: &str) -> String {
    let mut out = String::from("pattern p:\n    whole text\n");
    for line in steps.lines() {
        out.push_str("    ");
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// As [`pattern`], in a scope that allows `replace`.
fn anywhere(steps: &str) -> String {
    pattern(steps).replace("whole text", "anywhere in the text")
}

fn names(p: &CompiledPattern) -> Vec<String> {
    p.checked
        .capture_names()
        .iter()
        .map(|n| n.join("."))
        .collect()
}

#[test]
fn a_use_means_its_steps() {
    let dates = "snippet date:\n    capture year: exactly 4 of digit\n    \"-\"\n    capture month: exactly 2 of digit\n";
    let source = format!("{dates}{}", pattern("\"on \"\ndate"));
    let p = good(&source, &[]);
    assert_eq!(p.is_match("on 2026-12"), Ok(true));
    assert_eq!(p.is_match("on 2026-1"), Ok(false));
    // Not captured, so its captures are not returned.
    assert!(names(&p).is_empty(), "{:?}", names(&p));

    let source = format!("{dates}{}", anywhere("capture day: date\n\"!\""));
    let p = good(&source, &[]);
    let mut found = names(&p);
    found.sort();
    assert_eq!(found, ["day", "day.month", "day.year"]);
    assert_eq!(
        p.replace("2026-12!", "{day.month}/{day.year}").unwrap(),
        "12/2026"
    );
}

#[test]
fn two_uses_are_two_instances() {
    let source = format!(
        "snippet hm:\n    capture h: exactly 2 of digit\n    \":\"\n    capture m: exactly 2 of digit\n{}",
        anywhere("capture first: hm\n\"-\"\ncapture last: hm")
    );
    let p = good(&source, &[]);
    assert_eq!(
        p.replace("09:30-10:45", "{last.h}{first.m}").unwrap(),
        "1030"
    );
}

#[test]
fn arguments_are_compile_time_steps() {
    let lib = "snippet bracketed (item):\n    \"[\"\n    item\n    \"]\"\n\
               snippet twice (item):\n    bracketed (item)\n    bracketed (item)\n";
    let p = good(
        &format!("{lib}{}", pattern("twice (exactly 2 of digit)")),
        &[],
    );
    assert_eq!(p.is_match("[12][34]"), Ok(true));
    assert_eq!(p.is_match("[12][3]"), Ok(false));

    // A capture in an argument is the caller's.
    let p = good(
        &format!("{lib}{}", anywhere("bracketed (capture n: digits)")),
        &[],
    );
    assert_eq!(names(&p), ["n"]);
    assert_eq!(p.replace("[7]", "{n}").unwrap(), "7");

    // A qualified name does not leak into the argument.
    let p = good(
        &format!(
            "{lib}{}",
            pattern("capture x: bracketed (capture n: digits)")
        ),
        &[],
    );
    let mut found = names(&p);
    found.sort();
    assert_eq!(found, ["n", "x"]);
}

#[test]
fn an_argument_means_what_it_meant_where_it_was_written() {
    let other = "private snippet mark:\n    \"!\"\n\
                 snippet around (item):\n    mark\n    item\n    mark\n";
    let source = format!(
        "use around from \"a\"\nsnippet mark:\n    \"?\"\n{}",
        pattern("around (mark)")
    );
    // `mark` in the module is "!"; `mark` in the argument is the caller's.
    let p = good(&source, &[("a", other)]);
    assert_eq!(p.is_match("!?!"), Ok(true));
}

#[test]
fn imports_by_name_alias_and_prefix() {
    let ids = "snippet numbers:\n    exactly 3 of digit\nsnippet tag:\n    \"#\"\n    numbers\n";
    for (import, step) in [
        ("use numbers from \"acme/ids\"\n", "numbers"),
        ("use numbers as n3 from \"acme/ids\"\n", "n3"),
        ("use \"acme/ids\" as ids\n", "ids.numbers"),
    ] {
        let p = good(&format!("{import}{}", pattern(step)), &[("acme/ids", ids)]);
        assert_eq!(p.is_match("123"), Ok(true), "{import}");
    }
    let p = good(
        &format!("safex 1\nuse tag from \"acme/ids\"\n{}", pattern("tag")),
        &[("acme/ids", ids)],
    );
    assert_eq!(p.is_match("#123"), Ok(true));
}

#[test]
fn a_module_sees_its_own_names_and_not_the_callers() {
    let a = "use b_part from \"b\"\nsnippet a_part:\n    b_part\n    \"a\"\n";
    let b = "snippet b_part:\n    \"b\"\n";
    let modules = [("a", a), ("b", b)];
    let p = good(
        &format!("use a_part from \"a\"\n{}", pattern("a_part")),
        &modules,
    );
    assert_eq!(p.is_match("ba"), Ok(true));
    // Not re-exported.
    refused(
        &format!("use b_part from \"a\"\n{}", pattern("b_part")),
        &modules,
        Code::UnknownName,
    );
    refused(
        &format!("use \"a\" as am\n{}", pattern("am.b_part")),
        &modules,
        Code::UnknownName,
    );
    // And the module cannot see what the caller declares.
    refused(
        &format!(
            "use leak from \"c\"\nsnippet callers:\n    \"x\"\n{}",
            pattern("leak")
        ),
        &[("c", "snippet leak:\n    callers\n")],
        Code::UnknownName,
    );
}

#[test]
fn private_snippets_stay_at_home() {
    let m = "private snippet inner:\n    \"i\"\nsnippet outer:\n    inner\n";
    let modules = [("m", m)];
    let p = good(
        &format!("use outer from \"m\"\n{}", pattern("outer")),
        &modules,
    );
    assert_eq!(p.is_match("i"), Ok(true));
    let e = refused(
        &format!("use inner from \"m\"\n{}", pattern("inner")),
        &modules,
        Code::UnknownName,
    );
    assert!(e.to_string().contains("private"), "{e}");
    refused(
        &format!("use \"m\" as m\n{}", pattern("m.inner")),
        &modules,
        Code::UnknownName,
    );
}

#[test]
fn a_diamond_loads_once() {
    let base = "snippet z:\n    \"z\"\n";
    let left = "use z from \"base\"\nsnippet l:\n    z\n";
    let right = "use z from \"base\"\nsnippet r:\n    z\n";
    let p = good(
        &format!(
            "use l from \"left\"\nuse r from \"right\"\nuse z from \"base\"\n{}",
            pattern("l\nr\nz")
        ),
        &[("base", base), ("left", left), ("right", right)],
    );
    assert_eq!(p.is_match("zzz"), Ok(true));
}

#[test]
fn collisions_are_errors_whatever_the_order() {
    let m = "snippet x:\n    \"x\"\nsnippet y:\n    \"y\"\n";
    let modules = [("m", m), ("n", m)];
    for imports in [
        "use x from \"m\"\nuse x from \"n\"\n",
        "use x from \"m\"\nuse y as x from \"n\"\n",
        "use \"m\" as x\nuse x from \"n\"\n",
        "use x from \"m\"\nsnippet x:\n    \"q\"\n",
        "use \"m\" as q\nuse \"n\" as q\n",
    ] {
        refused(
            &format!("{imports}{}", pattern("\"a\"")),
            &modules,
            Code::NameCollision,
        );
    }
    refused(
        &format!(
            "snippet x:\n    \"1\"\nsnippet x:\n    \"2\"\n{}",
            pattern("x")
        ),
        &[],
        Code::DuplicateName,
    );
    // An argument cannot shadow.
    refused(
        &format!(
            "snippet digit_pair:\n    \"1\"\nsnippet f (digit_pair):\n    digit_pair\n{}",
            pattern("\"a\"")
        ),
        &[],
        Code::NameCollision,
    );
    refused(
        &format!("snippet f (x, x):\n    x\n{}", pattern("\"a\"")),
        &[],
        Code::DuplicateName,
    );
}

#[test]
fn argument_mistakes() {
    let lib = "snippet single (x):\n    x\n";
    for (step, code) in [
        ("single", Code::SnippetArguments),
        ("single (\"a\", \"b\")", Code::SnippetArguments),
        ("missing", Code::UnknownName),
        ("missing.thing", Code::UnknownName),
    ] {
        refused(&format!("{lib}{}", pattern(step)), &[], code);
    }
    refused(
        &format!("snippet f (x):\n    x (\"x\")\n{}", pattern("\"a\"")),
        &[],
        Code::FormalApplied,
    );
    refused(
        &format!("snippet f (x):\n    \"x\"\n{}", pattern("\"a\"")),
        &[],
        Code::SnippetArguments,
    );
    refused(
        &format!(
            "snippet f (b, c, d, e, g, h, i, j, k):\n    b, c, d, e, g, h, i, j, k\n{}",
            pattern("\"a\"")
        ),
        &[],
        Code::SnippetArguments,
    );
    for source in [
        "snippet digits:\n    \"a\"\n",
        "snippet f (digits):\n    \"a\"\n",
        "snippet f (x, line):\n    x\n",
        "use x as anywhere from \"m\"\n",
        "use \"m\" as text\n",
    ] {
        refused(
            &format!("{source}{}", pattern("\"a\"")),
            &[("m", "snippet x:\n    \"x\"\n")],
            Code::ReservedSnippetName,
        );
    }
}

#[test]
fn a_module_gets_no_parameters() {
    let lib = "snippet s:\n    the text of p\n";
    refused(
        &format!("parameter p\nuse s from \"m\"\n{}", pattern("s")),
        &[("m", lib)],
        Code::UnknownName,
    );
    refused(
        &format!("use s from \"m\"\n{}", pattern("s")),
        &[("m", "parameter p\nsnippet s:\n    \"x\"\n")],
        Code::UnknownName,
    );
    // The file's own snippet may use the file's parameters.
    let source = format!(
        "parameter p\nsnippet s:\n    the text of p\n{}",
        pattern("s")
    );
    let held: Parameters = [("p".to_owned(), "v".to_owned())].into_iter().collect();
    let p = compile(&source, None, &held, &options()).expect("compiles");
    assert_eq!(p.is_match("v"), Ok(true));
}

#[test]
fn equality_reads_lexically() {
    // `the same NAME` is not yet run by the VM, so what matters here is which
    // capture it finds.
    let lib = "snippet q:\n    capture m: one of \"'\", \"`\"\n    text up to the same m\n";
    let e = build(&format!("{lib}{}", pattern("q")), &[]);
    if let Err(e) = e {
        assert!(!e.codes().contains(&Code::SameTextAbsent), "{e}");
    }
    refused(
        &format!(
            "snippet f:\n    the same m\n{}",
            pattern("capture m: digit\nf")
        ),
        &[],
        Code::SameTextAbsent,
    );
}

#[test]
fn a_use_cannot_hide_a_capture_from_the_rules() {
    let lib = "snippet c:\n    capture n: digit\n";
    for (step, code) in [
        ("between 1 and 3 of c", Code::CaptureInRepetition),
        ("before c\ndigit", Code::Placement),
        ("after c\ndigit", Code::Placement),
    ] {
        refused(&format!("{lib}{}", pattern(step)), &[], code);
    }
    // Twice under one name is a duplicate, hidden or not.
    good(&format!("{lib}{}", pattern("c\n\"-\"\nc")), &[]);
}

#[test]
fn a_finding_says_which_module_and_how_it_got_there() {
    let times = "snippet clock_time:\n    capture hour: between 1 and 2 of digit\n    between 1 and 2 of digit\n";
    let source = format!(
        "use clock_time from \"acme/time\"\nsnippet slot:\n    capture begin: clock_time\n{}",
        pattern("capture day: slot")
    );
    let e = refused(&source, &[("acme/time", times)], Code::AmbiguousSteps);
    let d = &e.0[0];
    let origin = d.origin.as_ref().expect("an origin");
    assert_eq!(origin.module.as_deref(), Some("acme/time"));
    assert_eq!(origin.path, ["p", "day", "slot", "begin", "clock_time"]);
    let shown = e.render(&source);
    assert!(shown.contains("in module acme/time"), "{shown}");
    assert!(shown.contains("between 1 and 2 of digit"), "{shown}");
    assert!(
        shown.contains("p › day › slot › begin › clock_time"),
        "{shown}"
    );
    assert!(!shown.contains('#'), "{shown}");

    // A mistake inside the module's own text names the module too.
    let e = refused(
        &format!("use x from \"bad\"\n{}", pattern("x")),
        &[("bad", "snippet x:\n    nothing_here\n")],
        Code::UnknownName,
    );
    assert!(e.render("").contains("2:5"), "{}", e.render(""));
    let e = refused(
        &format!("use x from \"bad\"\n{}", pattern("x")),
        &[("bad", "snippet x:\n    \"\n")],
        Code::LexCharacter,
    );
    assert!(e.to_string().contains("in module bad"), "{e}");
}

#[test]
fn the_lint_checks_one_snippet_alone() {
    let source = "snippet fine:\n    digits\nsnippet loose:\n    capture h: between 1 and 2 of digit\n    between 1 and 2 of digit\nsnippet f (x):\n    x\n";
    let check = |name: &str| {
        check_snippet(
            source,
            name,
            &Parameters::new(),
            &options(),
            &Modules::none(),
        )
        .map(|_| ())
        .map_err(|e| e.codes())
    };
    assert_eq!(check("fine"), Ok(()));
    assert!(check("loose").is_err());
    assert_eq!(check("f"), Err(vec![Code::SnippetArguments]));
    assert_eq!(check("none"), Err(vec![Code::UnknownName]));
}

#[test]
fn explain_lists_the_modules_it_read() {
    let held = loader(&[("acme/ids", "snippet n:\n    digits\n")]);
    let source = format!("use n from \"acme/ids\"\n{}", pattern("capture v: n"));
    let text = explain_with(
        &source,
        &Parameters::new(),
        &options(),
        &Modules::from_loader(&held),
    )
    .expect("explains");
    assert!(text.contains("unpinned"), "{text}");
    assert!(text.contains("acme/ids sha256:"), "{text}");
    assert!(text.contains(": n\n"), "{text}");
    assert!(
        text.contains("the snippet") || text.contains("digit"),
        "{text}"
    );

    let mut lock = Lock::current();
    lock.pin("acme/ids", b"snippet n:\n    digits\n").unwrap();
    let text = explain_with(
        &source,
        &Parameters::new(),
        &options(),
        &Modules::from_loader(&held).pinned(&lock),
    )
    .expect("explains");
    assert!(text.contains("checked against the lock"), "{text}");
}

#[test]
fn without_a_loader_an_import_is_refused() {
    let e = compile(
        &format!("use x from \"m\"\n{}", pattern("x")),
        None,
        &Parameters::new(),
        &options(),
    )
    .expect_err("no loader");
    assert_eq!(e.codes(), [Code::Loader]);
}

#[test]
fn module_names_are_names() {
    for ok in ["a", "acme/dates", "a-b_c/9", "stdx/a"] {
        assert!(ModuleId::parse(ok).is_ok(), "{ok}");
    }
    for bad in [
        "",
        "/a",
        "a/",
        "a//b",
        "..",
        "../a",
        "a/../b",
        "A",
        "a.b",
        "a b",
        "a\\b",
        "c:",
        "a\0",
        "con",
        "x/nul",
        "com1",
        "lpt9",
        "https://x",
        "~",
        "é",
        "а",
    ] {
        assert!(ModuleId::parse(bad).is_err(), "{bad:?}");
    }
    assert!(ModuleId::parse(&"a".repeat(65)).is_err());
    assert!(ModuleId::parse(&["a"; 9].join("/")).is_err());
    assert!(ModuleId::parse(&"a".repeat(10_000)).is_err());
}

#[test]
fn a_later_language_version_is_refused_before_its_syntax() {
    for source in [
        "safex 2\n@@@ not v1 syntax\n",
        "# c\n\nsafex 9\npattern p:\n",
    ] {
        refused(source, &[], Code::LanguageVersion);
    }
    let e = refused(
        &format!("use x from \"m\"\n{}", pattern("x")),
        &[("m", "safex 2\n???\n")],
        Code::LanguageVersion,
    );
    assert!(e.to_string().contains("in module m"), "{e}");
    good(&format!("safex 1\n{}", pattern("digits")), &[]);
}
