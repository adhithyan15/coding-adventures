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
