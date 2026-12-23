//! The mapping against the `regex` crate: a pattern the front end accepts
//! must be accepted by `regex`, with the same first match and groups on the
//! text. The input is `pattern NUL text`.

#![no_main]

use libfuzzer_sys::fuzz_target;
use safex_regex::{compile, Options};

fuzz_target!(|data: &[u8]| {
    let Ok(data) = std::str::from_utf8(data) else {
        return;
    };
    let Some((pattern, text)) = data.split_once('\0') else {
        return;
    };
    // Long patterns cost `regex` more to build than they teach.
    if pattern.len() > 64 || text.len() > 64 {
        return;
    }
    let mut options = Options::rust();
    options.limits.max_match_steps = 1_000_000;
    let Ok(ours) = compile(pattern, &options) else {
        return;
    };
    let theirs = match regex::Regex::new(pattern) {
        Ok(theirs) => theirs,
        // `regex` has a size limit of its own.
        Err(regex::Error::CompiledTooBig(_)) => return,
        Err(e) => panic!("accepted {pattern:?}, which regex refuses: {e}"),
    };
    let Ok(found) = ours.find(text) else {
        return;
    };
    let want = theirs.captures(text);
    assert_eq!(
        found.as_ref().map(|m| m.span.clone()),
        want.as_ref().map(|c| c.get(0).unwrap().range()),
        "{pattern:?} on {text:?}"
    );
    if let (Some(found), Some(want)) = (found, want) {
        for (i, group) in found.groups.iter().enumerate() {
            assert_eq!(
                *group,
                want.get(i + 1).map(|m| m.range()),
                "{pattern:?} group {} on {text:?}",
                i + 1
            );
        }
    }
});
