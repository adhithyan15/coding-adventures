#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # What the required-binding walk may cost (#22372, UI34 §5.1.1)
//!
//! Before any inlining, the resolver walks every call site it can reach and
//! asks whether it binds every required slot of the component it mounts.
//! The work it did at each call site had no limit. It scanned every slot of
//! the callee and built a whole `SlotBindingMissing` (the call-site path
//! joined into a string) for every missing one, and only then threw the
//! error away if the report was already full. 38,000 required slots ×
//! 5,000 call sites built 190 million errors in 67 s.
//!
//! | CWE      | attack                                             | test |
//! |----------|----------------------------------------------------|------|
//! | CWE-400  | many call sites × many required slots, none bound  | `misses_past_the_report_cap_*` |
//! | CWE-400  | a layout of nothing but call sites                 | `a_layout_of_nothing_*` |
//! | CWE-400  | an undeclared package past the report cap          | `an_undeclared_*` |
//! | CWE-770  | a 720 KB call-site path, 400,000 misses            | `a_long_call_site_path_*` |
//!
//! It visits each layout once, so its visits are linear in what it read;
//! the total read is #22377. Its visits do not spend `max_nodes`: a
//! forwarding alias is two visits and one output node.
//!
//! The fix must not change the report: the same errors, in the same order,
//! with the same `omitted` count. The equivalence tests below pin that
//! against an independent model of the report.
//!
//! Large cases run on a 1 MB thread, as the other hostile tests do.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use mosaic_package_resolver::{
    LayoutPackageResolver, LayoutResolveError, ResolveBudget, MAX_CALL_SITE_SEGMENTS,
    MAX_ERROR_NAME_BYTES, MAX_REPORTED_ERRORS,
};
use moslayout_compiler::LayoutDef;
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-walk";
const ONE_MEGABYTE: usize = 1 << 20;

/// Write `PKG` with `components`: (name, `.mil`, `.mll`).
fn write_package(root: &Path, components: &[(String, String, String)]) {
    let pkg = root.join(PKG);
    fs::create_dir_all(pkg.join("src")).unwrap();
    let exports = components
        .iter()
        .map(|(name, _, _)| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    fs::write(
        pkg.join("mosaic-package.toml"),
        format!(
            "[package]\nname = \"{PKG}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
             license = \"MIT\"\n\n[components]\nexports = [{exports}]\n\n\
             [dependencies]\n\n[kernel]\nversion = \"1\"\n"
        ),
    )
    .unwrap();
    for (name, mil, mll) in components {
        fs::write(pkg.join(format!("src/{name}.mil")), mil).unwrap();
        fs::write(pkg.join(format!("src/{name}.mll")), mll).unwrap();
    }
}

/// Resolve `consumer` against `components` under `budget`, on a 1 MB stack.
fn resolve(
    components: Vec<(String, String, String)>,
    consumer: String,
    budget: ResolveBudget,
) -> Result<LayoutDef, LayoutResolveError> {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), &components);
    let root = tmp.path().to_path_buf();
    std::thread::Builder::new()
        .stack_size(ONE_MEGABYTE)
        .spawn(move || {
            let ast = moslayout_compiler::parse_layout(&consumer).expect("consumer parses");
            let mut layout = moslayout_compiler::analyze(&ast).expect("consumer analyzes");
            LayoutPackageResolver::new(vec![root])
                .with_budget(budget)
                .resolve(&mut layout)
                .map(|()| layout)
        })
        .unwrap()
        .join()
        .expect("resolution must not panic")
}

fn component(name: &str, mil: &str, mll: &str) -> (String, String, String) {
    (name.to_string(), mil.to_string(), mll.to_string())
}

/// A consumer whose root `Column` holds each of `calls`, in order.
fn consumer(calls: &[String]) -> String {
    let body = calls
        .iter()
        .map(|call| format!("pkg::{PKG}::{call}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!("layout Demo {{ Column {{\n{body}\n}} }}")
}

/// `V` with `n` required text slots `s0 … s(n-1)` and a one-node layout.
fn many_required(n: usize) -> (String, String, String) {
    let slots: String = (0..n).map(|k| format!("slot s{k} : text ; ")).collect();
    component(
        "V",
        &format!("component V {{ {slots}}}"),
        "layout V { Box }",
    )
}

/// The misses of a `Multiple` (or of a single miss), as (call site, slot).
fn misses(error: &LayoutResolveError) -> (Vec<(String, String)>, usize) {
    let one = |error: &LayoutResolveError| match error {
        LayoutResolveError::SlotBindingMissing {
            call_site, slot, ..
        } => (call_site.clone(), slot.clone()),
        other => panic!("expected SlotBindingMissing, got {other:?}"),
    };
    match error {
        LayoutResolveError::Multiple { errors, omitted } => {
            (errors.iter().map(one).collect(), *omitted)
        }
        error => (vec![one(error)], 0),
    }
}

// ---------------------------------------------------------------------------
// The report does not change
// ---------------------------------------------------------------------------

/// The report an independent model expects: call sites in order, and at each
/// the unbound required slots in declaration order; the first
/// `MAX_REPORTED_ERRORS` kept, the rest counted.
fn expected_report(call_sites: &[(String, Vec<&str>)]) -> (Vec<(String, String)>, usize) {
    let all: Vec<(String, String)> = call_sites
        .iter()
        .flat_map(|(site, missing)| {
            missing
                .iter()
                .map(move |slot| (site.clone(), slot.to_string()))
        })
        .collect();
    let kept = all.len().min(MAX_REPORTED_ERRORS);
    (all[..kept].to_vec(), all.len() - kept)
}

/// Mixed call sites around the cap: some bind everything, some bind a
/// defaulted slot only (which must not count as binding a required one),
/// some bind part of what is required. The report is exactly the model's.
#[test]
fn the_report_is_unchanged_around_the_cap() {
    let v = component(
        "V",
        "component V { slot a : text ; slot d : text = \"\" ; slot b : number ; slot c : bool ; }",
        "layout V { Box }",
    );
    // 30 rounds × 4 shapes = 120 call sites, 30 × (0 + 3 + 2 + 1) = 180
    // misses: 80 past the cap.
    let shapes: [(&str, Vec<&str>); 4] = [
        (r#"V ( a: "x", b: 1, c: true )"#, vec![]),
        (r#"V ( d: "x" )"#, vec!["a", "b", "c"]),
        (r#"V ( b: 2 )"#, vec!["a", "c"]),
        (r#"V ( c: false, a: "y" )"#, vec!["b"]),
    ];
    let mut calls = Vec::new();
    let mut sites = Vec::new();
    for round in 0..30 {
        for (k, (call, missing)) in shapes.iter().enumerate() {
            let index = round * shapes.len() + k + 1;
            calls.push(call.to_string());
            sites.push((format!("Column > pkg::{PKG}::V#{index}"), missing.clone()));
        }
    }
    let error = resolve(vec![v], consumer(&calls), ResolveBudget::DEFAULT).expect_err("180 misses");
    let (kept, omitted) = misses(&error);
    let (want, want_omitted) = expected_report(&sites);
    assert_eq!(
        want.len(),
        MAX_REPORTED_ERRORS,
        "the model fills the report"
    );
    assert_eq!(want_omitted, 80, "the model is past the cap");
    assert_eq!(kept, want);
    assert_eq!(omitted, want_omitted);
}

/// Below the cap every miss is reported, and a single call site whose misses
/// straddle the cap is cut exactly at it.
#[test]
fn a_call_site_straddling_the_cap_is_cut_exactly() {
    for n in [
        1,
        MAX_REPORTED_ERRORS - 1,
        MAX_REPORTED_ERRORS,
        MAX_REPORTED_ERRORS + 1,
        250,
    ] {
        let v = many_required(n);
        let names: Vec<String> = (0..n).map(|k| format!("s{k}")).collect();
        let sites = vec![(
            format!("Column > pkg::{PKG}::V#1"),
            names.iter().map(String::as_str).collect(),
        )];
        let error = resolve(
            vec![v],
            consumer(&["V".to_string()]),
            ResolveBudget::DEFAULT,
        )
        .expect_err("misses");
        let (kept, omitted) = misses(&error);
        let (want, want_omitted) = expected_report(&sites);
        assert_eq!((kept, omitted), (want, want_omitted), "n = {n}");
    }
}

/// A prop under a required slot's camelCase spelling does not bind it, and
/// a prop that names no slot binds nothing: counting props must not count
/// these.
#[test]
fn only_a_required_slot_s_own_name_binds_it() {
    let v = component(
        "V",
        "component V { slot body-value : text ; slot other : text ; }",
        "layout V { Box }",
    );
    let error = resolve(
        vec![v],
        consumer(&[r#"V ( bodyValue: "x", other: "y" )"#.to_string()]),
        ResolveBudget::DEFAULT,
    )
    .expect_err("body-value is unbound");
    // The camelCase prop is refused in its own right (#23294); the misses
    // are what is left.
    let LayoutResolveError::Multiple { errors, omitted } = error else {
        panic!("expected both errors, got {error:?}");
    };
    let (unknown, errors): (Vec<_>, Vec<_>) = errors
        .into_iter()
        .partition(|e| matches!(e, LayoutResolveError::UnknownSlotBinding(_)));
    assert_eq!(unknown.len(), 1, "{unknown:?}");
    let (kept, omitted) = misses(&LayoutResolveError::Multiple { errors, omitted });
    assert_eq!(
        (kept, omitted),
        (
            vec![(
                format!("Column > pkg::{PKG}::V#1"),
                "body-value".to_string()
            )],
            0
        )
    );
}

/// The slot a layout mounts its children into is never required of props.
#[test]
fn the_child_mount_slot_is_not_required() {
    let v = component(
        "V",
        "component V { slot body : list<node> ; slot a : text ; }",
        "layout V { Column { slot: body } }",
    );
    let error = resolve(
        vec![v],
        consumer(&["V".to_string()]),
        ResolveBudget::DEFAULT,
    )
    .expect_err("a is unbound");
    let (kept, omitted) = misses(&error);
    assert_eq!(
        (kept, omitted),
        (
            vec![(format!("Column > pkg::{PKG}::V#1"), "a".to_string())],
            0
        )
    );
}

// ---------------------------------------------------------------------------
// The cost is bounded
// ---------------------------------------------------------------------------

/// Time `resolve` of `calls` call sites of a component with `slots` required
/// slots, none bound, and check the report's arithmetic.
fn time_misses(slots: usize, calls: usize) -> Duration {
    let started = Instant::now();
    let error = resolve(
        vec![many_required(slots)],
        consumer(&vec!["V".to_string(); calls]),
        ResolveBudget::DEFAULT,
    )
    .expect_err("every slot is missing");
    let elapsed = started.elapsed();
    let (kept, omitted) = misses(&error);
    assert_eq!(kept.len(), MAX_REPORTED_ERRORS.min(slots * calls));
    assert_eq!(kept.len() + omitted, slots * calls, "every miss is counted");
    elapsed
}

/// 20,000 required slots × 2,000 call sites is 40 million misses. Building
/// each one took about 14 s; counting them costs about what loading the
/// component costs. The baseline is the same component mounted once, so the
/// bound is about this walk, not the machine.
#[test]
fn misses_past_the_report_cap_are_counted_not_built() {
    let once = time_misses(20_000, 1);
    let many = time_misses(20_000, 2_000);
    let bound = once * 4 + Duration::from_millis(500);
    assert!(
        many <= bound,
        "2,000 call sites took {many:?}; one took {once:?} (bound {bound:?})"
    );
}

/// The review's other shape: a component that is nothing but call sites.
/// 20,000 call sites of a component with 1,000 required slots is 20
/// million misses; with one required slot it is 20,000. Building every miss
/// made the first about a thousand times the second's work. Counting them
/// makes both one count per call site.
#[test]
fn a_layout_of_nothing_but_call_sites_costs_one_count_per_call_site() {
    let run = |slots: usize| {
        let w_body = "V\n".repeat(20_000);
        let components = vec![
            many_required(slots),
            component(
                "W",
                "component W { }",
                &format!("layout W {{ Column {{\n{w_body}}} }}"),
            ),
        ];
        let started = Instant::now();
        let error = resolve(
            components,
            consumer(&["W".to_string()]),
            ResolveBudget::DEFAULT,
        )
        .expect_err("every call site misses every slot");
        let elapsed = started.elapsed();
        let (kept, omitted) = misses(&error);
        assert_eq!(kept.len(), MAX_REPORTED_ERRORS);
        assert_eq!(kept.len() + omitted, slots * 20_000);
        elapsed
    };
    let one = run(1);
    let thousand = run(1_000);
    let bound = one * 4 + Duration::from_millis(500);
    assert!(
        thousand <= bound,
        "1,000 slots took {thousand:?}; 1 slot took {one:?} (bound {bound:?})"
    );
}

/// The review's long-path shape: the call sites sit under 12 nested
/// `Column`s whose part names are 60,000 characters each, so every call
/// site's path is 720 KB, more than a cache holds. An error copies its
/// path, so building errors only to discard them copied it 400,000 times
/// (the review measured 21 µs an error). Only the errors kept may copy it.
/// The baseline is the same layout with one-character part names.
#[test]
fn a_long_call_site_path_is_copied_only_into_errors_kept() {
    const LEVELS: usize = 12;
    let run = |part_len: usize| {
        let mut w_body = "V\n".repeat(4_000);
        for level in 0..LEVELS {
            let part: String =
                std::iter::repeat_n(char::from(b'a' + level as u8), part_len).collect();
            w_body = format!("Column [ {part} ] {{\n{w_body}}}\n");
        }
        let components = vec![
            many_required(100),
            component("W", "component W { }", &format!("layout W {{ {w_body}}}")),
        ];
        let started = Instant::now();
        let error = resolve(
            components,
            consumer(&["W".to_string()]),
            ResolveBudget::DEFAULT,
        )
        .expect_err("every call site misses every slot");
        let elapsed = started.elapsed();
        let (kept, omitted) = misses(&error);
        assert_eq!(kept.len(), MAX_REPORTED_ERRORS);
        assert_eq!(kept.len() + omitted, 100 * 4_000);
        // Since #22376 a call site keeps its last segments, each cut to
        // `MAX_ERROR_NAME_BYTES`: the path is walked whole but never
        // copied whole into an error.
        assert!(
            kept[0].0.len() <= MAX_CALL_SITE_SEGMENTS * (MAX_ERROR_NAME_BYTES + " > ".len()) + 32,
            "{} bytes",
            kept[0].0.len()
        );
        elapsed
    };
    let short = run(1);
    let long = run(60_000);
    let bound = short * 4 + Duration::from_millis(500);
    assert!(
        long <= bound,
        "720 KB paths took {long:?}; short ones took {short:?} (bound {bound:?})"
    );
}

/// Past the cap an undeclared package is counted, not built, and so is the
/// load failure that follows it. The consumer's manifest declares `PKG`
/// only; 120 misses fill the report before a call site names `other-pkg`.
#[test]
fn an_undeclared_package_past_the_cap_is_counted() {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), &[many_required(1)]);
    let mut calls = vec!["V".to_string(); 120];
    calls.push("X".to_string());
    let mut source = consumer(&calls);
    source = source.replace(&format!("pkg::{PKG}::X"), "pkg::other-pkg::X");
    let manifest_text = format!(
        "[package]\nname = \"consumer-app\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
         license = \"MIT\"\n\n[components]\nexports = [\"Demo\"]\n\n\
         [dependencies]\n{PKG} = \"0.1.0\"\n\n[kernel]\nversion = \"1\"\n"
    );
    let manifest = mosaic_package_manifest::parse(&manifest_text).unwrap();
    let manifest_path = tmp.path().join("consumer").join("mosaic-package.toml");
    let ast = moslayout_compiler::parse_layout(&source).unwrap();
    let mut layout = moslayout_compiler::analyze(&ast).unwrap();
    let error = LayoutPackageResolver::new(vec![tmp.path().to_path_buf()])
        .with_consumer(&manifest, &manifest_path)
        .resolve(&mut layout)
        .expect_err("misses, an undeclared package and a missing one");
    let (kept, omitted) = misses(&error);
    // 20 misses past the cap, the undeclared reference, and the package
    // that cannot be found.
    assert_eq!((kept.len(), omitted), (MAX_REPORTED_ERRORS, 20 + 1 + 1));
    assert!(kept.iter().all(|(_, slot)| slot == "s0"));

    // Below the cap the same two are reported, after the misses.
    let source = consumer(&["V".to_string(), "X".to_string()])
        .replace(&format!("pkg::{PKG}::X"), "pkg::other-pkg::X");
    let ast = moslayout_compiler::parse_layout(&source).unwrap();
    let mut layout = moslayout_compiler::analyze(&ast).unwrap();
    let error = LayoutPackageResolver::new(vec![tmp.path().to_path_buf()])
        .with_consumer(&manifest, &manifest_path)
        .resolve(&mut layout)
        .expect_err("a miss, an undeclared package and a missing one");
    let LayoutResolveError::Multiple { errors, omitted } = &error else {
        panic!("expected Multiple, got {error:?}");
    };
    let kinds: Vec<String> = errors
        .iter()
        .map(|e| {
            format!("{e:?}")
                .split([' ', '(', '{'])
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        (kinds, *omitted),
        (
            vec![
                "SlotBindingMissing".to_string(),
                "UndeclaredPackageReference".to_string(),
                "PackageNotFound".to_string()
            ],
            0
        )
    );
}
