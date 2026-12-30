//! # The corpus
//!
//! The vectors themselves, embedded at compile time. Embedding means that no
//! code here opens a file, so there is no path for a hostile vector to steer
//! (CWE-22 and CWE-59 cannot arise: there are no paths).

/// The three vectors for the conformance counter app
/// (`mosaic-app-conformance`), as `(name, source)` pairs.
pub const COUNTER: [(&str, &str); 3] = [
    (
        "counter_starts_at_zero",
        include_str!("../vectors/counter_starts_at_zero.json"),
    ),
    (
        "counter_increments",
        include_str!("../vectors/counter_increments.json"),
    ),
    (
        "counter_requests_two_effects",
        include_str!("../vectors/counter_requests_two_effects.json"),
    ),
];

/// The Primary and Disabled toolkit Button vectors, as `(name, source)` pairs.
pub const BUTTON: [(&str, &str); 2] = [
    (
        "button_primary_invokes",
        include_str!("../vectors/button_primary_invokes.json"),
    ),
    (
        "button_disabled_mount",
        include_str!("../vectors/button_disabled_mount.json"),
    ),
];

/// The disabled Button invocation refusal vector, kept separate so `BUTTON`
/// retains its original public array length.
pub const BUTTON_DISABLED_INVOKE: (&str, &str) = (
    "button_disabled_invoke",
    include_str!("../vectors/button_disabled_invoke.json"),
);

/// Committed vectors allowed a `drive` other than `both`, each with why.
///
/// Every UI vector is meant to be driven by input **and** by an agent, from
/// the beginning (UI96 rules F15 and F16). Narrowing that is an exception, and
/// an exception is written down here, as `(vector name, reason)`, where a
/// reviewer sees it. `tests/corpus.rs` refuses any other, and any stale row.
///
/// The table is empty: there is no exception.
pub const DRIVE_EXCEPTIONS: &[(&str, &str)] = &[];
