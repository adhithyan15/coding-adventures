//! # `backend` is one of a known roster (UI29 §4.2.1)
//!
//! A `backend` value picks which generated project an entry applies to. A
//! value no backend answers to used to match nothing, silently: the file was
//! never copied and the handler never installed. So it is refused, with the
//! closest name when one is close.

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;
use mosaic_package_manifest::{parse, ManifestError, BACKENDS};

/// A valid manifest with `tail` appended.
fn manifest(tail: &str) -> String {
    format!(
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\ndescription = \"d\"\nlicense = \"MIT\"\n\
         [components]\nexports = [\"A\"]\n[kernel]\nversion = \"1\"\n{tail}"
    )
}

/// One manifest per place a `backend` can be written, with the table it is
/// written in and whether `*` and `compose-android` mean something there.
fn sites(backend: &str) -> [(&'static str, String); 4] {
    let handler = "[[host_effects.handlers]]\nbackend = \"qt\"\ninstall = \"f\"\n";
    [
        (
            "host_assets.files",
            manifest(&format!(
                "[[host_assets.files]]\nbackend = \"{backend}\"\nsource = \"a\"\ntarget = \"a\"\n"
            )),
        ),
        (
            "host_assets.dependencies",
            manifest(&format!(
                "[[host_assets.dependencies]]\nbackend = \"{backend}\"\ncoordinate = \"g:a:1\"\n"
            )),
        ),
        (
            "host_effects.handlers",
            manifest(&format!(
                "[[host_effects.handlers]]\nbackend = \"{backend}\"\ninstall = \"f\"\n"
            )),
        ),
        (
            "host_effects.files",
            manifest(&format!(
                "{handler}[[host_effects.files]]\nbackend = \"{backend}\"\nsource = \"a\"\ntarget = \"a\"\n"
            )),
        ),
    ]
}

/// The reported typo, in every place it can be written.
#[test]
fn a_misspelled_backend_is_refused_with_the_closest_name() {
    for (table, source) in sites("reakt") {
        let message = parse(&source).expect_err(table).to_string();
        assert!(
            message.starts_with(&format!(
                "`[[{table}]]` has no backend `reakt`; did you mean `react`?"
            )),
            "{table}: {message}"
        );
    }
}

/// With nothing close, the message lists what may be written there.
#[test]
fn a_backend_resembling_nothing_lists_the_roster() {
    for (table, source) in sites("nintendo") {
        let message = parse(&source).expect_err(table).to_string();
        assert!(message.contains("its backends are `react`"), "{message}");
    }
}

/// Exhaustive over the finite domain: every roster name (and the two special
/// values) in every site, checked against what that site accepts.
#[test]
fn every_backend_in_every_site() {
    let specials = ["*", "compose-android"];
    for backend in BACKENDS.iter().copied().chain(specials) {
        for (table, source) in sites(backend) {
            let accepted = match backend {
                "*" => table == "host_assets.files",
                "compose-android" => table.starts_with("host_effects."),
                _ => true,
            };
            // `host_effects.files` needs a handler for the same backend; the
            // one in the fixture is `qt`'s.
            let paired = table == "host_effects.files" && backend != "qt";
            let result = parse(&source);
            if accepted && !paired {
                assert!(result.is_ok(), "{table} {backend}: {result:?}");
            } else {
                assert!(result.is_err(), "{table} {backend}");
            }
        }
    }
}

#[test]
fn a_backend_name_is_exact() {
    for wrong in [
        "React",
        "react ",
        " react",
        "swift",
        "compose_android",
        "**",
    ] {
        for (table, source) in sites(wrong) {
            assert!(parse(&source).is_err(), "{table} {wrong:?}");
        }
    }
}

/// Any string that is not on the roster is refused in every site, and a
/// suggestion, when there is one, is a name the site accepts.
#[test]
fn property_only_roster_names_pass() {
    let verdict = check_property(
        0x0062_6163_6b65_6e64,
        &PbtOptions {
            num_tests: 2_000,
            ..PbtOptions::default()
        },
        |rng| {
            // A roster name with up to two letters changed or added.
            let base = BACKENDS[rng.bounded(BACKENDS.len() as u64) as usize];
            let mut name: Vec<char> = base.chars().collect();
            for _ in 0..=rng.bounded(2) {
                let letter = char::from(b'a' + rng.bounded(26) as u8);
                let at = rng.bounded(name.len() as u64 + 1) as usize;
                if at == name.len() || rng.bounded(2) == 0 {
                    name.insert(at, letter);
                } else {
                    name[at] = letter;
                }
            }
            Ok(name.into_iter().collect::<String>())
        },
        |name| {
            BACKENDS.contains(&name.as_str())
                || sites(name).iter().all(|(_, source)| {
                    matches!(
                        parse(source),
                        Err(ManifestError::UnknownBackend { suggestion, .. })
                            if suggestion.as_deref().is_none_or(|s| {
                                BACKENDS.contains(&s) || s == "compose-android"
                            })
                    )
                })
        },
        |name, _| (name, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

/// Every accepted name is ASCII, so anything else in an echoed value is
/// escaped: a Cyrillic `а` must not look like the `a` in `react`.
#[test]
fn a_look_alike_backend_is_shown_as_what_it_is() {
    for (table, source) in sites("re\u{430}ct") {
        let message = parse(&source).expect_err(table).to_string();
        assert!(message.contains("`re\\u{430}ct`"), "{message}");
        assert!(message.contains("did you mean `react`?"), "{message}");
    }
}
