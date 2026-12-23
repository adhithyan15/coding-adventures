//! A file and a set of modules, all from the fuzzer.
//!
//! The input is split at NUL bytes: the first part is the file, and each later
//! part is `name`, a newline, and that module's source. The target compiles
//! the file, and explains it, unpinned and then pinned to the very bytes it
//! was given.

#![no_main]

use libfuzzer_sys::fuzz_target;
use safex_lang::{compile_with, explain_with, Lock, MemoryLoader, Modules, Options, Parameters};

fuzz_target!(|data: &[u8]| {
    let mut parts = data.split(|&b| b == 0);
    let Some(Ok(source)) = parts.next().map(std::str::from_utf8) else {
        return;
    };
    let mut loader = MemoryLoader::new();
    let mut lock = Lock::current();
    for part in parts.take(80) {
        let mut halves = part.splitn(2, |&b| b == b'\n');
        let (Some(Ok(name)), Some(body)) = (halves.next().map(std::str::from_utf8), halves.next())
        else {
            continue;
        };
        if loader.insert(name, body.to_vec()).is_ok() {
            let _ = lock.pin(name, body);
        }
    }
    // Smaller check budgets, to keep each case quick.
    let mut options = Options::default();
    options.vm.max_ambiguity_check_steps = 20_000;
    options.vm.max_ambiguity_check_bytes = 1 << 20;
    options.vm.max_vm_workspace_bytes = 1 << 20;
    options.vm.max_program_bytes = 1 << 19;
    options.explain.max_ambiguity_check_steps = 100_000;
    let unpinned = Modules::from_loader(&loader);
    for modules in [unpinned, unpinned.pinned(&lock)] {
        if let Ok(pattern) = compile_with(source, None, &Parameters::new(), &options, &modules) {
            let _ = pattern.find_all("a1-b2 x");
        }
        if let Err(e) = explain_with(source, &Parameters::new(), &options, &modules) {
            let _ = e.render(source);
        }
    }
});
