//! H4, fewer bugs. The same vectors are put to SafeX's built-in and to each
//! hand-written corpus regex for the same format.
//!
//! - A **core** vector is one no reasonable definition of the format disputes.
//! - A **strict** vector follows the named standard where hand-written
//!   definitions often choose otherwise (a leading zero in an IPv4 octet, an
//!   8-digit colour). Both rates are reported, so a reader can take either.
//!
//! The built-in is the control: if it does not pass every vector, the vectors
//! or the built-in are wrong, and no comparison is made for that format. A
//! corpus pattern is matched against the whole text and without regard to
//! case (the corpus does not record flags), both of which only help it.

use crate::stats::wilson;
use safex_lang::Options;
use safex_std::BuiltIn;
use serde_json::{json, Value};

pub struct Format {
    /// The name of the candidate set.
    pub set: &'static str,
    pub built_in: &'static str,
    pub standard: &'static str,
    pub accept: &'static [&'static str],
    pub reject: &'static [&'static str],
    pub strict_accept: &'static [&'static str],
    pub strict_reject: &'static [&'static str],
}

pub const FORMATS: &[Format] = &[
    Format {
        set: "uuid",
        built_in: "uuid",
        standard: "RFC 9562 section 4",
        // A version 4 UUID: a validator for version 4 alone accepts it too.
        accept: &["919108f7-52d1-4320-9bac-f847db4148a8"],
        reject: &[
            "",
            "f81d4fae-7dec-11d0-a765-00a0c91e6bf",
            "f81d4fae-7dec-11d0-a765-00a0c91e6bf66",
            "f81d4fae-7dec-11d0-a765-00a0c91e6bfg",
            "g81d4fae-7dec-11d0-a765-00a0c91e6bf6",
            "f81d4fae-zdec-11d0-a765-00a0c91e6bf6",
            "f81d4fa-e7dec-11d0-a765-00a0c91e6bf6",
            "f81d4fae_7dec_11d0_a765_00a0c91e6bf6",
        ],
        strict_accept: &[
            "00000000-0000-0000-0000-000000000000",
            "f81d4fae-7dec-11d0-a765-00a0c91e6bf6",
            "C232AB00-9414-11EC-B3C8-9F6BDECED846",
        ],
        strict_reject: &["f81d4fae7dec11d0a76500a0c91e6bf6"],
    },
    Format {
        set: "ipv4",
        built_in: "ipv4_address",
        standard: "RFC 3986 section 3.2.2",
        accept: &[
            "0.0.0.0",
            "10.0.0.1",
            "192.168.0.1",
            "255.255.255.255",
            "8.8.4.4",
        ],
        reject: &[
            "",
            "256.1.1.1",
            "1.1.1.256",
            "999.999.999.999",
            "1.2.3",
            "1.2.3.4.5",
            "1..2.3",
            "a.b.c.d",
            "1,2,3,4",
            "1x2x3x4",
        ],
        strict_accept: &[],
        strict_reject: &["01.2.3.4", "1.2.3.04"],
    },
    Format {
        set: "hex_colour",
        built_in: "hex_colour",
        standard: "CSS Color 4 section 5.2",
        accept: &["#000000", "#ffffff", "#1a2b3c"],
        reject: &[
            "", "#", "#ff", "#fffff", "#fffffff", "#ggg", "#12345g", "ffffff",
        ],
        strict_accept: &["#fff", "#ffff", "#ffffffff"],
        strict_reject: &[],
    },
    Format {
        set: "full_date",
        built_in: "full_date",
        standard: "RFC 3339 section 5.6 and 5.7",
        accept: &["2023-01-01", "1999-12-31", "2000-02-29", "2024-02-29"],
        reject: &[
            "",
            "2023-13-01",
            "2023-00-10",
            "2023-01-00",
            "2023-01-32",
            "23-01-01",
            "2023/01/01x",
        ],
        strict_accept: &[],
        strict_reject: &["2023-02-29", "2023-04-31", "1900-02-29", "2023-1-1"],
    },
    Format {
        set: "semver",
        built_in: "semantic_version",
        standard: "Semantic Versioning 2.0.0",
        accept: &["0.0.0", "1.2.3", "10.20.30"],
        reject: &["", "1", "1.2", "1.2.3.4", "a.b.c", "1.2.x"],
        strict_accept: &["1.0.0-alpha.1", "1.0.0+build.5", "1.0.0-rc.1+sha-5114f85"],
        strict_reject: &["01.2.3", "1.02.3", "1.2.3-", "1.2.3-01"],
    },
    Format {
        set: "email",
        built_in: "email_address",
        standard: "WHATWG HTML valid e-mail address",
        accept: &[
            "a@example.com",
            "first.last@example.co.uk",
            "user123@example.org",
        ],
        reject: &[
            "",
            "a",
            "a@",
            "@example.com",
            "a@@example.com",
            "a b@example.com",
            "a@exa mple.com",
        ],
        strict_accept: &["user+tag@example.org", "x@example.museum"],
        strict_reject: &["a@-example.com", "a@example..com"],
    },
];

/// Which way a matcher was wrong on a format's vectors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    pub false_accept: bool,
    pub false_reject: bool,
}

impl Faults {
    pub fn any(self) -> bool {
        self.false_accept || self.false_reject
    }
}

/// Put one matcher to a list of vectors.
pub fn judge(accept: &[&str], reject: &[&str], matches: &dyn Fn(&str) -> bool) -> Faults {
    Faults {
        false_reject: accept.iter().any(|t| !matches(t)),
        false_accept: reject.iter().any(|t| matches(t)),
    }
}

fn joined(a: &'static [&str], b: &'static [&str]) -> Vec<&'static str> {
    a.iter().chain(b).copied().collect()
}

fn rate(hits: usize, n: usize) -> Value {
    let ci = wilson(hits, n);
    json!({
        "failing": hits,
        "of": n,
        "rate": (n > 0).then(|| hits as f64 / n as f64),
        "ci_low": ci.map(|c| c.0),
        "ci_high": ci.map(|c| c.1),
    })
}

/// The built-in as a matcher, or why there is none.
fn built_in(name: &str) -> Result<safex_std::CompiledPattern, String> {
    let entry = BuiltIn::named(name).ok_or("no such built-in")?;
    entry.compile(&Options::default()).map_err(|e| {
        // The first line only: the code and the reason.
        e.to_string().lines().next().unwrap_or_default().to_owned()
    })
}

/// Run H4. `candidates` yields `(set, pattern)` pairs of corpus regexes.
pub fn run(candidates: &[(String, String)]) -> Value {
    let formats: Vec<Value> = FORMATS.iter().map(|f| one(f, candidates)).collect();
    json!({ "formats": formats })
}

fn one(format: &Format, candidates: &[(String, String)]) -> Value {
    let all_accept = joined(format.accept, format.strict_accept);
    let all_reject = joined(format.reject, format.strict_reject);
    let control = built_in(format.built_in).and_then(|pattern| {
        let errors = std::cell::Cell::new(0);
        let faults = judge(&all_accept, &all_reject, &|text| {
            pattern.is_match(text).unwrap_or_else(|_| {
                errors.set(errors.get() + 1);
                false
            })
        });
        if faults.any() || errors.get() > 0 {
            Err(format!("the built-in fails its own vectors: {faults:?}"))
        } else {
            Ok(())
        }
    });

    let (mut found, mut not_runnable, mut not_this_format) = (0, 0, 0);
    let (mut core, mut core_accepts, mut core_rejects, mut with_strict) = (0, 0, 0, 0);
    let mut measured = 0;
    for (_, pattern) in candidates.iter().filter(|c| c.0 == format.set) {
        found += 1;
        // Corpus text goes to a linear-time engine only.
        let Ok(regex) = regex::Regex::new(&format!(r"(?i)\A(?:{pattern})\z")) else {
            not_runnable += 1;
            continue;
        };
        let matches = |text: &str| regex.is_match(text);
        // A regex that accepts no valid text of the format is for something
        // else that the shape detector caught.
        if !format.accept.iter().any(|t| matches(t)) {
            not_this_format += 1;
            continue;
        }
        measured += 1;
        let faults = judge(format.accept, format.reject, &matches);
        core += usize::from(faults.any());
        core_accepts += usize::from(faults.false_accept);
        core_rejects += usize::from(faults.false_reject);
        with_strict += usize::from(judge(&all_accept, &all_reject, &matches).any());
    }

    // No built-in that passes, no comparison.
    let comparison = control.as_ref().ok().map(|()| {
        json!({
            "core_any_failure": rate(core, measured),
            "core_false_accept": rate(core_accepts, measured),
            "core_false_reject": rate(core_rejects, measured),
            "with_strict_any_failure": rate(with_strict, measured),
        })
    });
    json!({
        "format": format.set,
        "built_in": format.built_in,
        "standard": format.standard,
        "vectors": { "core_accept": format.accept.len(), "core_reject": format.reject.len(),
                     "strict_accept": format.strict_accept.len(),
                     "strict_reject": format.strict_reject.len() },
        "built_in_passes": control.is_ok(),
        "built_in_problem": control.err(),
        "candidates": found,
        "not_runnable_in_rust_regex": not_runnable,
        "screened_out_accepts_no_valid_vector": not_this_format,
        "hand_written": comparison,
    })
}
