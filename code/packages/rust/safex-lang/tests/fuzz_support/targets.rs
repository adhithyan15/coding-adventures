//! The fuzz targets and how one input is run, shared by the campaigns
//! (`tests/fuzz_targets.rs`) and the replay tool
//! (`examples/replay_corpus.rs`). Each includes this file with `#[path]`, so
//! that both judge an input the same way.

#[path = "../support/work.rs"]
pub mod work;

use coding_adventures_test_bootstrap::fuzz::{FuzzOutcome, COVERAGE_MAP_SIZE};
use safex_lang::{
    compile_pattern, compile_with, explain, explain_with, observe, parse_bytes, print, Diagnostics,
    Lock, MemoryLoader, Modules, Options, Parameters,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io::Read;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// ------------------------------------------------------------ memory meter

thread_local! {
    static HELD: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
    static ASKED: Cell<u64> = const { Cell::new(0) };
}

/// Counts what the running thread holds, so that one input's peak is known.
struct Meter;

fn count(by: isize) {
    let _ = HELD.try_with(|held| {
        held.set(held.get() + by);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(held.get())));
    });
}

// SAFETY: every call is passed to the system allocator unchanged; the counters
// are plain thread-local integers and allocate nothing.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        let _ = ASKED.try_with(|asked| asked.set(asked.get() + layout.size() as u64));
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        System.dealloc(ptr, layout);
    }
}

#[global_allocator]
static METER: Meter = Meter;

/// The most one input may hold at once. The engine cannot stop a target, so
/// this is judged after the input has run.
const MEMORY_LIMIT: isize = 256 << 20;
/// The most bytes one input may ask for in all, freed or not, judged the same
/// way. It stands for a time limit, which a loaded build machine would fail
/// for no defect: work that allocates shows here however fast the machine is.
/// An input of the short campaigns takes about 35 MB. The engine counts it as
/// a timeout, and so it counts an input over the step bound
/// (`tests/support/work.rs`), which also sees work that allocates nothing but
/// only where the front end counts it.
pub const WORK_LIMIT: u64 = 4 << 30;

/// A target: run the oracle on `data`, and tell `seen` what was reached.
pub type Target = fn(&[u8], &mut dyn FnMut(&str));

pub fn codes(e: &Diagnostics, seen: &mut dyn FnMut(&str)) {
    for d in &e.0 {
        seen(&format!("diag:{}", d.code.as_str()));
    }
}

pub fn in_bounds(e: &Diagnostics, len: usize, source: &str) {
    assert!(!e.0.is_empty());
    for d in &e.0 {
        assert!(
            d.span.start <= d.span.end && d.span.end <= len.max(1),
            "{d:?}"
        );
        let _ = d.render(source);
    }
}

/// Arbitrary bytes as SafeX source. Parse, print and re-parse, compile,
/// explain and run. Nothing may panic, and a diagnostic's span must lie inside
/// the source.
///
/// The VM budgets are lowered so that one input cannot spend seconds in the
/// ambiguity check and starve the fuzzer.
pub fn parse_source(data: &[u8], seen: &mut dyn FnMut(&str)) {
    let mut options = Options::default();
    options.vm.max_ambiguity_check_steps = 50_000;
    options.vm.max_match_steps = 200_000;
    options.vm.max_ast_nodes = 2_000;
    let source = std::str::from_utf8(data).unwrap_or("");
    observe::features(source, &Modules::none(), &options, seen);
    let file = match parse_bytes(data, &options.source) {
        Ok(file) => file,
        Err(e) => {
            codes(&e, seen);
            return in_bounds(&e, data.len(), source);
        }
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
                seen("stage:compiled");
                for d in &compiled.warnings {
                    seen(&format!("warning:{}", d.code.as_str()));
                }
                for input in ["", "a", "a=1\n", "#@x y\r\n", source] {
                    let input = input.get(..64).unwrap_or(input);
                    let _ = compiled.is_match(input);
                    let _ = compiled.find(input);
                    let _ = compiled.find_all(input);
                }
            }
            Err(e) => {
                codes(&e, seen);
                in_bounds(&e, data.len(), source);
            }
        }
    }
    if file.patterns.len() <= 3 {
        let _ = explain(source, &parameters, &options);
    }
}

/// A file and a set of modules, all from the fuzzer.
///
/// The input is split at NUL bytes: the first part is the file, and each later
/// part is `name`, a newline, and that module's source. The target compiles
/// the file, and explains it, unpinned and then pinned to the very bytes it
/// was given.
pub fn parse_modules(data: &[u8], seen: &mut dyn FnMut(&str)) {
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
    observe::features(source, &unpinned, &options, seen);
    for modules in [unpinned, unpinned.pinned(&lock)] {
        match compile_with(source, None, &Parameters::new(), &options, &modules) {
            Ok(pattern) => {
                seen("stage:compiled");
                for d in &pattern.warnings {
                    seen(&format!("warning:{}", d.code.as_str()));
                }
                let _ = pattern.find_all("a1-b2 x");
            }
            Err(e) => codes(&e, seen),
        }
        if let Err(e) = explain_with(source, &Parameters::new(), &options, &modules) {
            codes(&e, seen);
            let _ = e.render(source);
        }
    }
}

/// The bitmap position of a feature name (FNV-1a).
pub fn edge(feature: &str) -> usize {
    let hash = feature.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    (hash % COVERAGE_MAP_SIZE as u64) as usize
}

/// A panic's message without what varies from input to input, so that one
/// defect has one signature.
fn signature_of(payload: &(dyn std::any::Any + Send)) -> String {
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("");
    let end = message.find(['{', '"', '`', '\n']).unwrap_or(message.len());
    message[..end]
        .chars()
        .filter(|c| !c.is_ascii_digit())
        .take(80)
        .collect()
}

/// One input: what happened, and which features it reached.
pub fn execute(target: Target, data: &[u8]) -> (FuzzOutcome, Vec<usize>, Duration) {
    let mut reached = Vec::new();
    let before = HELD.with(Cell::get);
    let asked_before = ASKED.with(Cell::get);
    PEAK.with(|peak| peak.set(before));
    let started = Instant::now();
    let (result, steps) = observe::steps(|| {
        catch_unwind(AssertUnwindSafe(|| {
            target(data, &mut |feature| reached.push(edge(feature)));
        }))
    });
    let took = started.elapsed();
    let outcome = match result {
        Err(payload) => FuzzOutcome::Crash {
            kind: "panic".to_owned(),
            frames: vec![signature_of(payload.as_ref())],
        },
        Ok(()) if PEAK.with(Cell::get) - before > MEMORY_LIMIT => FuzzOutcome::Oom,
        Ok(()) if ASKED.with(Cell::get) - asked_before > WORK_LIMIT => FuzzOutcome::Timeout,
        Ok(()) if steps > work::bound(data.len()) => FuzzOutcome::Timeout,
        Ok(()) => FuzzOutcome::Pass,
    };
    (outcome, reached, took)
}

/// The most bytes of one input file.
pub const MAX_INPUT: usize = 2 << 20;

/// The inputs in `directory`, in name order.
///
/// Only regular files are read, and each only up to [`MAX_INPUT`]: a link
/// could name a device that never ends or a file outside the directory, and a
/// corpus may come from somewhere else (CWE-59, CWE-400). Anything else in the
/// directory is an error, not skipped, so that a replay never silently runs
/// less than it was given. Only the last part of each name is checked: the
/// directory itself, and every directory on the way to it, is followed
/// through links, also if one is swapped for a link while this runs. See
/// [`open_regular`] for what holds if an entry is swapped.
pub fn files(directory: &Path) -> Result<Vec<Vec<u8>>, String> {
    let failed = |e: std::io::Error| format!("the directory cannot be read: {e}");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(directory)
        .map_err(failed)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    paths.sort();
    paths.iter().map(|p| input(p)).collect()
}

fn input(path: &Path) -> Result<Vec<u8>, String> {
    let shown = path.display();
    let failed = |e: std::io::Error| format!("{shown}: {e}");
    // The name itself is asked first: a link is not followed.
    if !std::fs::symlink_metadata(path).map_err(failed)?.is_file() {
        return Err(format!("{shown} is not a regular file"));
    }
    let mut data = Vec::new();
    open_regular(path)?
        .take(MAX_INPUT as u64 + 1)
        .read_to_end(&mut data)
        .map_err(failed)?;
    if data.len() > MAX_INPUT {
        return Err(format!("{shown} holds more than {MAX_INPUT} bytes"));
    }
    Ok(data)
}

/// Open `path` for reading, and refuse what was opened if it is not a regular
/// file. It is what was **opened** that is asked, so a name swapped after
/// [`input`] looked at it changes nothing (CWE-367).
pub fn open_regular(path: &Path) -> Result<std::fs::File, String> {
    let shown = path.display();
    let failed = |e: std::io::Error| format!("{shown}: {e}");
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    guard(&mut options);
    let file = options.open(path).map_err(failed)?;
    if !file.metadata().map_err(failed)?.is_file() {
        return Err(format!("{shown} is not a regular file"));
    }
    Ok(file)
}

/// `O_NOFOLLOW | O_NONBLOCK`: the open fails if the last part of the name is
/// a link, and returns at once on a pipe with no writer. Directory parts of
/// the name are still followed. This is done on macOS, iOS, FreeBSD, and on
/// Linux and Android for x86, x86-64, RISC-V 64, ARM and AArch64. The numbers
/// are each system's own; `std` has no name for them, and `libc` is not a
/// dependency of this crate.
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    all(
        any(target_os = "linux", target_os = "android"),
        any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "riscv64",
            target_arch = "arm",
            target_arch = "aarch64"
        )
    )
))]
fn guard(options: &mut std::fs::OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    const FLAGS: i32 = 0x0100 | 0x0004;
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        any(target_arch = "x86", target_arch = "x86_64", target_arch = "riscv64")
    ))]
    const FLAGS: i32 = 0o400_000 | 0o4_000;
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        any(target_arch = "arm", target_arch = "aarch64")
    ))]
    const FLAGS: i32 = 0o100_000 | 0o4_000;
    options.custom_flags(FLAGS);
}

/// Elsewhere, Windows included, the open is a plain one. [`input`] has still
/// refused a link by name, so only a swap made between that look and this
/// open gets through. A name swapped for a link is then followed, and the
/// read cap is what holds; a name swapped for a pipe with no writer **blocks
/// the open**, and nothing here ends it.
#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    all(
        any(target_os = "linux", target_os = "android"),
        any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "riscv64",
            target_arch = "arm",
            target_arch = "aarch64"
        )
    )
)))]
fn guard(_: &mut std::fs::OpenOptions) {}
