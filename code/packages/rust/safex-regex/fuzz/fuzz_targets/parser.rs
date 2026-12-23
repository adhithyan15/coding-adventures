//! Any bytes, as either dialect, with any flags: `compile_bytes` and
//! `explain` must return, never panic. The first byte chooses the dialect and
//! API mode, the next line is the flags, the rest is the pattern.

#![no_main]

use libfuzzer_sys::fuzz_target;
use safex_regex::{compile_bytes, explain, ApiMode, CaptureMode, Options};

fuzz_target!(|data: &[u8]| {
    let Some((&choice, rest)) = data.split_first() else {
        return;
    };
    let cut = rest.iter().position(|&b| b == b'\n').unwrap_or(0);
    let flags = std::str::from_utf8(&rest[..cut]).unwrap_or("u");
    let pattern = &rest[(cut + 1).min(rest.len())..];
    let mut options = if choice & 1 == 0 {
        Options::rust()
    } else {
        Options::ecmascript("u")
    };
    if choice & 2 != 0 {
        options.flags = flags;
    }
    options.api = match choice >> 2 & 3 {
        0 => ApiMode::FullMatch,
        1 => ApiMode::AtStart,
        _ => ApiMode::Search,
    };
    if choice & 16 != 0 {
        options.captures = CaptureMode::Discard;
    }
    options.limits.max_match_steps = 100_000;
    options.limits.max_vm_workspace_bytes = 1 << 22;
    if let Ok(re) = compile_bytes(pattern, &options) {
        let text = String::from_utf8_lossy(pattern);
        let _ = re.find(&text);
        let _ = re.find_all(&text);
    }
    if let Ok(pattern) = std::str::from_utf8(pattern) {
        let _ = explain(pattern, &options).to_string();
    }
});
