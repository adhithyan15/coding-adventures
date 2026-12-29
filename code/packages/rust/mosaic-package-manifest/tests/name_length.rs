//! # A package name is at most `MAX_PACKAGE_NAME_BYTES` (#22373, UI34 §5.1.1)
//!
//! The kebab-case pattern bounds a name's *shape*, not its length. The
//! resolver writes a package's name into every qualified tag it inlines and
//! into every part it renames, so a 60,000-character name multiplied by
//! tens of thousands of nodes used 1.9 GB while 60 KB was charged. The name
//! is the input that multiplies, so it is bounded where it is read.
//!
//! | CWE     | attack                                         | test |
//! |---------|------------------------------------------------|------|
//! | CWE-770 | a `[package].name` one byte past the cap       | `a_package_name_*` |
//! | CWE-770 | a `[dependencies]` key one byte past the cap   | `a_dependency_key_*` |
//! | CWE-400 | printing the refused 60,000-character name     | `the_error_prints_*` |
//!
//! The cap is 214 bytes, npm's limit; the longest real Mosaic package name
//! is 54.

use mosaic_package_manifest::{parse, ManifestError, MAX_PACKAGE_NAME_BYTES};

/// A kebab-case name of exactly `len` bytes: `a` then `-b`, `-c`, … pairs,
/// padded with `a`s, so it is valid kebab-case at every length.
fn kebab_name(len: usize) -> String {
    let mut name = String::from("a");
    while name.len() + 2 <= len {
        name.push('-');
        name.push('b');
    }
    while name.len() < len {
        name.push('a');
    }
    assert_eq!(name.len(), len);
    name
}

fn manifest(name: &str, dependency: Option<&str>) -> String {
    let dependencies = dependency
        .map(|dep| format!("{dep} = \"1.0.0\"\n"))
        .unwrap_or_default();
    format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"x\"\n\
         license = \"MIT\"\n[components]\nexports = []\n[dependencies]\n{dependencies}\
         [kernel]\nversion = \"1\"\n"
    )
}

#[test]
fn the_cap_is_npm_s() {
    assert_eq!(MAX_PACKAGE_NAME_BYTES, 214);
}

#[test]
fn a_package_name_is_accepted_at_the_cap_and_refused_one_past_it() {
    let at = kebab_name(MAX_PACKAGE_NAME_BYTES);
    let parsed = parse(&manifest(&at, None)).expect("a name at the cap is valid");
    assert_eq!(parsed.package.name, at);

    let past = kebab_name(MAX_PACKAGE_NAME_BYTES + 1);
    let error = parse(&manifest(&past, None)).unwrap_err();
    assert_eq!(error, ManifestError::InvalidPackageName(past));
}

#[test]
fn a_dependency_key_is_accepted_at_the_cap_and_refused_one_past_it() {
    let at = kebab_name(MAX_PACKAGE_NAME_BYTES);
    let parsed = parse(&manifest("app", Some(&at))).expect("a key at the cap is valid");
    assert!(parsed.dependencies.contains_key(&at));

    let past = kebab_name(MAX_PACKAGE_NAME_BYTES + 1);
    let error = parse(&manifest("app", Some(&past))).unwrap_err();
    assert_eq!(error, ManifestError::InvalidPackageName(past));
}

/// The review's name: 60,000 characters of valid kebab-case.
#[test]
fn the_review_s_sixty_thousand_character_name_is_refused() {
    let name = kebab_name(60_000);
    let error = parse(&manifest(&name, None)).unwrap_err();
    assert!(
        matches!(error, ManifestError::InvalidPackageName(_)),
        "{error:?}"
    );
}

/// The message names the limit and the length, and prints a bounded prefix
/// of the name rather than all of it.
#[test]
fn the_error_prints_the_length_and_a_bounded_prefix() {
    let name = kebab_name(60_000);
    let message = ManifestError::InvalidPackageName(name.clone()).to_string();
    assert!(message.contains("60000 bytes"), "{message}");
    assert!(message.contains("at most 214 bytes"), "{message}");
    assert!(message.contains(&name[..64]), "{message}");
    assert!(!message.contains(&name[..65]), "{message}");
    assert!(message.len() < 200, "{} bytes", message.len());

    // Past the cap a name that is not kebab-case is cut too, on a character
    // boundary.
    let wide = "é".repeat(200);
    let message = ManifestError::InvalidPackageName(wide.clone()).to_string();
    assert!(message.contains(&"é".repeat(64)), "{message}");
    assert!(!message.contains(&"é".repeat(65)), "{message}");

    // At the cap a name is printed whole, as it always was.
    let at = kebab_name(MAX_PACKAGE_NAME_BYTES);
    assert_eq!(
        ManifestError::InvalidPackageName(at.clone()).to_string(),
        format!("invalid package name `{at}` (must be kebab-case starting with a letter)")
    );

    // Within the cap the message is the one it always was.
    assert_eq!(
        ManifestError::InvalidPackageName("Mosaic_Grid".into()).to_string(),
        "invalid package name `Mosaic_Grid` (must be kebab-case starting with a letter)"
    );
}
