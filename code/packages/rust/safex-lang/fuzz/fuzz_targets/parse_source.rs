//! Arbitrary bytes as SafeX source (CWE-20). Parse, print and re-parse,
//! compile, explain and run. Nothing may panic, and a diagnostic's span must
//! lie inside the source.
//!
//! The VM budgets are lowered so that one input cannot spend seconds in the
//! ambiguity check and starve the fuzzer.

#![no_main]

use libfuzzer_sys::fuzz_target;
use safex_lang::{compile_pattern, explain, parse_bytes, print, Diagnostics, Options, Parameters};

fn in_bounds(e: &Diagnostics, len: usize, source: &str) {
    assert!(!e.0.is_empty());
    for d in &e.0 {
        assert!(
            d.span.start <= d.span.end && d.span.end <= len.max(1),
            "{d:?}"
        );
        let _ = d.render(source);
    }
}

fuzz_target!(|data: &[u8]| {
    let mut options = Options::default();
    options.vm.max_ambiguity_check_steps = 50_000;
    options.vm.max_match_steps = 200_000;
    options.vm.max_ast_nodes = 2_000;
    let source = std::str::from_utf8(data).unwrap_or("");
    let file = match parse_bytes(data, &options.source) {
        Ok(file) => file,
        Err(e) => return in_bounds(&e, data.len(), source),
    };
    // What parses can be printed, and the print parses. (Equality of the two
    // trees is checked on generated trees, where the one shape the printer
    // cannot write is avoided.)
    let printed = print::file(&file);
    if printed.len() <= options.source.max_source_bytes {
        if let Err(e) = safex_lang::parse(&printed, &options.source) {
            // Only the size limits may differ: printing adds indentation.
            assert!(
                e.0.iter().all(|d| d.code.as_str().starts_with("SFX-LIM")),
                "{e}\n{printed}"
            );
        }
    }
    let mut parameters = Parameters::new();
    for p in &file.parameters {
        parameters.insert(p.text.clone(), "x".into());
    }
    for pattern in file.patterns.iter().take(3) {
        match compile_pattern(pattern, &file.parameters, &parameters, &options) {
            Ok(compiled) => {
                for input in ["", "a", "a=1\n", "#@x y\r\n", source] {
                    let input = input.get(..64).unwrap_or(input);
                    let _ = compiled.is_match(input);
                    let _ = compiled.find(input);
                    let _ = compiled.find_all(input);
                }
            }
            Err(e) => in_bounds(&e, data.len(), source),
        }
    }
    if file.patterns.len() <= 3 {
        let _ = explain(source, &parameters, &options);
    }
});
