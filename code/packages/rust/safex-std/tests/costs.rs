//! The figures of SAFEX22 §6: metered steps a byte for each built-in, on the
//! worst shape found for it.
//!
//! A shape is `prefix`, then `unit` repeated to the size, then `suffix`. The
//! shapes were picked by trying short units over each format's characters and
//! hill-climbing from there. They are the worst **found**, not bounds: nothing
//! here shows that no text costs more. Steps are deterministic, so a figure
//! that moves means the language or the engine changed, and the table must.

mod support;

use support::{search, whole};

const SIZE: usize = 1 << 16;

/// A shape and its figure.
type Shape = (&'static str, &'static str, &'static str, u64);

struct Row {
    name: &'static str,
    /// `None`: the format has a longest text, so validating does not grow
    /// with the input.
    validate: Option<Shape>,
    search: Shape,
}

const fn row(name: &'static str, validate: Option<Shape>, search: Shape) -> Row {
    Row {
        name,
        validate,
        search,
    }
}

/// A MIME type inside a quoted value: a long token, `/`, a token, `;`.
const LONG_TOKENS: &str = concat!(
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/a;"
);

#[rustfmt::skip]
const ROWS: &[Row] = &[
    row("ipv4_address", None, ("", "2.", "!", 25)),
    row("uuid", None, ("", "a", "!", 36)),
    row("versioned_uuid", None, ("", "a", "!", 36)),
    row("hex_colour", None, ("", "#", "", 23)),
    row("email_address", Some(("a@a", "aaaaaaaaaa.", "", 26)), ("a@a", "-", "", 42)),
    row("email_address_text", Some(("a@a", "aaaaaaaaaa.", "", 16)), ("a@a", "-", "", 24)),
    row("dot_atom_email_address", Some(("a@a", "aaaaaaaaaa.", "", 26)), ("1.0e", "a", "!", 59)),
    row("dot_atom_email_address_text", Some(("", "a", "!", 16)), ("1.0e", "a", "!", 41)),
    row("full_date", None, ("", "0", "", 36)),
    row("full_date_text", None, ("", "0", "", 12)),
    row("full_time", Some(("00:00:00.", "0", "", 22)), ("00:00:00.", "0", "", 63)),
    row("full_time_text", Some(("00:00:00.", "0", "", 11)), ("00:00:00.", "0", "", 22)),
    row("date_time", Some(("2000-01-01T00:00:00.", "0", "", 32)), ("2000-01-01T00:00:00.", "0", "", 125)),
    row("date_time_text", Some(("2000-01-01T00:00:00.", "0", "", 11)), ("2000-01-01T00:00:00.", "0", "", 23)),
    row("semantic_version", Some(("1.0.0-a.", "1", "", 45)), ("9.", "90", "", 67)),
    row("semantic_version_text", Some(("1.0.0-a.", "1", "", 22)), ("1.0.0-a.", "1", "", 22)),
    row("unsigned_integer", Some(("", "1", "", 8)), ("", "0", "", 12)),
    row("integer", Some(("", "1", "", 8)), ("", "0", "", 14)),
    row("decimal_number", Some(("1.0", "0", "", 8)), ("1", "0", "", 15)),
    row("json_number", Some(("", "1", "", 14)), ("", "0", "", 20)),
    row("host_name", None, ("", "0", "", 1274)),
    row("http_url", Some(("http://a:", "0", "", 84)), ("http://a:", "0", "", 84)),
    row("http_url_text", Some(("http://a/", "a", "!", 45)), ("http://a/", "a", "!", 45)),
    row("mime_type", Some(("a/a", "a", "!", 58)), ("a/a;a=\"", LONG_TOKENS, "", 75)),
    row("mime_type_text", Some(("a/a;", ";", "", 33)), ("a/a;a=\"", "a/a;", "!", 42)),
];

fn text((prefix, unit, suffix, _): Shape, size: usize) -> String {
    let units = (size - prefix.len() - suffix.len()) / unit.len();
    format!("{prefix}{}{suffix}", unit.repeat(units))
}

#[test]
fn there_is_a_row_for_each_built_in() {
    let names: Vec<&str> = safex_std::BUILT_INS.iter().map(|b| b.name()).collect();
    let rows: Vec<&str> = ROWS.iter().map(|r| r.name).collect();
    assert_eq!(names, rows);
}

#[test]
fn the_documented_figures() {
    let mut wrong = Vec::new();
    for r in ROWS {
        match r.validate {
            Some(shape) => {
                let input = text(shape, SIZE);
                let usage = whole(r.name).checked.is_match_with_usage(&input);
                let steps = usage.unwrap_or_else(|e| panic!("{}: {e}", r.name)).1.steps;
                check(&mut wrong, r.name, "validate", shape.3, steps, input.len());
            }
            None => {
                // Bounded length: a longer input costs no more.
                let pattern = whole(r.name);
                for unit in ["a", "0", "a.", "#", "-", "2000-01-01", "255."] {
                    let input = unit.repeat(SIZE / unit.len());
                    let usage = pattern.checked.is_match_with_usage(&input);
                    let steps = usage.unwrap_or_else(|e| panic!("{}: {e}", r.name)).1.steps;
                    assert!(steps < 10_000, "{}: {steps} steps on {unit:?}", r.name);
                }
            }
        }
        let input = text(r.search, SIZE);
        let usage = search(r.name).checked.find_all_with_usage(&input);
        let steps = usage.unwrap_or_else(|e| panic!("{}: {e}", r.name)).1.steps;
        check(&mut wrong, r.name, "search", r.search.3, steps, input.len());
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn check(wrong: &mut Vec<String>, name: &str, kind: &str, stated: u64, steps: u64, bytes: usize) {
    let measured = steps as f64 / bytes as f64;
    println!("{name} {kind}: {measured:.1} steps a byte (stated {stated})");
    if (measured - stated as f64).abs() > 1.0 {
        wrong.push(format!(
            "{name} {kind}: stated {stated}, measured {measured:.1}"
        ));
    }
}

/// `host_name` in a search: the sizes at which the default budget runs out
/// depend on the text, so SAFEX22 says "about 157,000".
#[test]
fn where_a_host_name_search_runs_out_of_budget() {
    let pattern = search("host_name");
    let completes = |unit: &str, bytes: usize| pattern.find_all(&unit.repeat(bytes)).is_ok();
    assert!(completes("a", 157_108));
    assert!(!completes(".", 157_103));
    assert!(completes("a", 156_000) && completes(".", 156_000));
    assert!(!completes("a", 158_000) && !completes(".", 158_000));
}

/// What `explain` states. The number depends on the scope, and by a few steps
/// on the capture: these are for a pattern that captures the built-in, as
/// `BuiltIn::whole_text_source` does.
#[test]
fn what_explain_bounds() {
    use safex_lang::{explain_with, Modules, Options, Parameters};
    let library = safex_std::StdLoader::new();
    let source = support::built_in("host_name").whole_text_source();
    for (scope, bound) in [
        ("whole text", 326_138_u64),
        ("anywhere in the text", 326_136),
        ("at the start of the text", 326_137),
        ("each line", 326_138),
    ] {
        let report = explain_with(
            &source.replace("whole text", scope),
            &Parameters::new(),
            &Options::default(),
            &Modules::from_loader(&library),
        )
        .unwrap_or_else(|e| panic!("{scope}: {e}"));
        let stated = format!("at most {bound} x (N + 1) steps");
        assert!(report.contains(&stated), "{scope}: {report}");
    }
}
