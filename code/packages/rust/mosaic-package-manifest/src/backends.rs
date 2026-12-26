//! # The backends an entry may name
//!
//! `[[host_assets.*]]` and `[[host_effects.*]]` entries each say which
//! generated project they are for. The builder picks entries by comparing
//! that string with a backend's directory name, so a name no backend has
//! matches nothing: `backend = "reakt"` used to copy no file and say
//! nothing. The names are therefore a closed list (UI29 §4.2.1).
//!
//! ## Why the list is written here
//!
//! The backends are the variants of `Backend` in
//! `mosaic-package-artifact-builder`. That crate depends on this one, so
//! this one cannot ask it. The list is repeated here, and a test in the
//! builder checks that every variant's directory name is on it. A second test
//! here checks the list against the spec.
//!
//! | Where | What may be written |
//! |---|---|
//! | `host_assets.files` | a backend, or `*` (copy to every backend) |
//! | `host_assets.dependencies` | a backend |
//! | `host_effects.files`, `host_effects.handlers` | a backend, or `compose-android` |
//!
//! `*` in `host_effects` has its own error: one handler cannot serve every
//! backend.

use crate::{schema, ManifestError};

/// Every backend the package builder can target, by its `--backend` and
/// output-directory name.
pub const BACKENDS: &[&str] = &[
    "react",
    "electron",
    "swiftui",
    "qt",
    "webcomponent",
    "html",
    "xaml",
    "flutter",
    "compose",
];

/// The Android target of `[host_effects]` (UI89 §3.12). It is not a
/// `--backend`: its files go into the Compose build's Android project.
pub const ANDROID_BACKEND: &str = "compose-android";

/// Which names a table accepts, beyond [`BACKENDS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Also {
    Nothing,
    /// `*`, every backend.
    Wildcard,
    /// [`ANDROID_BACKEND`].
    Android,
}

/// Everything `table` accepts, in roster order.
pub(crate) fn accepted(also: Also) -> Vec<&'static str> {
    let extra = match also {
        Also::Nothing => None,
        Also::Wildcard => Some("*"),
        Also::Android => Some(ANDROID_BACKEND),
    };
    BACKENDS.iter().copied().chain(extra).collect()
}

/// Refuse a `backend` value that `table` cannot act on.
pub(crate) fn check(backend: &str, table: &'static str, also: Also) -> Result<(), ManifestError> {
    let names = accepted(also);
    if names.contains(&backend) {
        return Ok(());
    }
    Err(ManifestError::UnknownBackend {
        table: table.to_string(),
        backend: backend.to_string(),
        suggestion: schema::closest(backend, &names).map(str::to_string),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = include_str!("../../../../specs/UI29-primitive-kernel.md");

    #[test]
    fn the_roster_is_the_list_in_ui29_4_2_1() {
        let written: Vec<&str> = SPEC
            .split("<!-- manifest-backends:begin -->")
            .nth(1)
            .and_then(|rest| rest.split("<!-- manifest-backends:end -->").next())
            .expect("UI29 has the marked backend list")
            .split('`')
            .skip(1)
            .step_by(2)
            .collect();
        let code: Vec<&str> = BACKENDS.iter().copied().chain([ANDROID_BACKEND]).collect();
        assert_eq!(written, code, "UI29 4.2.1 and BACKENDS differ");
    }
}
