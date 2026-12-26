//! # The nine Nib backend runners
//!
//! One function per backend column.  Each takes **Nib source text** and
//! returns a [`RunOutcome`]: either the program's result, or a precise reason
//! it produced none.  They are adapted from the runners in `lang_matrix.rs`
//! (`run_native`, `run_llvm`, `run_wasm`, `run_jvm`, `run_clr`, `run_beam`,
//! `run_vm`, `run_jit`), and the toolchain steps are the same: the same
//! `lang_aot::compile_*` entry points, the same `clang`, `java`, `ilasm`,
//! `dotnet` and `erl` invocations, the same JVM launcher method.
//!
//! ## Why they are not shared with `lang_matrix.rs`
//!
//! The matrix runners are private functions inside a 32,000 line test file,
//! and they cannot be called from a second test binary.  They also **panic**
//! on any failure (`cell_failed`), return exit codes already masked with
//! `& 0xFF`, and carry a good deal of print/stdin machinery that Nib, which has
//! no output, never uses.  This harness needs the opposite: a failure is *data*
//! to be classified, not a reason to stop, and the unmasked value matters.
//! Extracting a shared module would mean rewriting every runner in the matrix
//! and its 600 callers, so the toolchain steps are copied here and the copy is
//! kept deliberately small.
//!
//! ## What each column can observe
//!
//! | Column | What the harness reads | Width |
//! |--------|------------------------|-------|
//! | native, LLVM | the process exit code | 8 bits (masked by `exit()`) |
//! | WASM | `main`'s `i64` result | full |
//! | JVM | the launcher prints the entry method's result | full |
//! | CLR | `<<EXIT>>n<</EXIT>>` printed by the emitted `Run()` | full (`int32`) |
//! | BEAM | `<<R>>n<</R>>` printed around `main()` | full |
//! | VM, JIT | the `Value` `main` returns | full |
//! | riscv32 | register `a0` when the flat image halts in `riscv-simulator` | 32 bits |
//!
//! `riscv32` is a **simulator** column (#23340): the image
//! `compile_file_to_riscv32_bin` writes is loaded at address 0, unmodified,
//! and run until it halts.  The simulators are what the JIT will be verified
//! on, so a wrong value here is as serious as one on real hardware.
//!
//! By N11 the result `r` is 0 to 255, so an 8-bit channel loses nothing *if
//! the backend is right*; a full-width channel additionally exposes a backend
//! that leaves 300 in a `u8`.  The statics `S` have no channel in any column,
//! which is why `observe.rs` rewrites the program to compare them in-source.
//!
//! ## What is a skip, and what is not
//!
//! The only legitimate reason not to run a cell is that the *machine* lacks the
//! backend's toolchain ([`tool_missing`]).  Everything else (the frontend
//! refusing, the backend emitting nothing, the assembler rejecting the output,
//! the linker failing, the process dying) is a result about the code under test
//! and is returned as a [`RunOutcome`] to be classified.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use lang_aot::Language;

/// The nine columns, in the order the ledger prints them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Backend {
    Native,
    Llvm,
    Wasm,
    Jvm,
    Clr,
    Beam,
    Vm,
    Jit,
    Riscv32,
}

impl Backend {
    pub const ALL: [Backend; 9] = [
        Backend::Native,
        Backend::Llvm,
        Backend::Wasm,
        Backend::Jvm,
        Backend::Clr,
        Backend::Beam,
        Backend::Vm,
        Backend::Jit,
        Backend::Riscv32,
    ];

    /// The name used in the ledger and the feature table.
    pub fn name(self) -> &'static str {
        match self {
            Backend::Native => "native",
            Backend::Llvm => "llvm",
            Backend::Wasm => "wasm",
            Backend::Jvm => "jvm",
            Backend::Clr => "clr",
            Backend::Beam => "beam",
            Backend::Vm => "vm",
            Backend::Jit => "jit",
            Backend::Riscv32 => "riscv32",
        }
    }
}

/// What came back from running one program on one backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunOutcome {
    /// `main` returned this integer.  For a column that reports an exit code
    /// it is already masked to 0..=255.
    Value(i64),
    /// `main` is void and the column reports nothing for it (N11: the harness
    /// reads that as 0).
    Void,
    /// The frontend or the backend refused or failed to build the program:
    /// a rejected program, a failed emit, a failed `clang`/`ilasm`, an invalid
    /// class that the JVM or CLR refuses to load.  The string says at which
    /// stage.
    CompileError { stage: &'static str, message: String },
    /// The program built and then died: a signal, an uncaught exception, a
    /// VM error, a timeout, or a panic inside the compiler.
    Crash { stage: &'static str, message: String },
}

/// How the JIT column ran the program: the honesty record of issue #21482.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct JitInfo {
    /// Functions the run reaches: `main` and everything it can call.
    pub reached: usize,
    /// Of those, the functions the JIT cache holds compiled code for.
    pub cached: usize,
    /// Of those, the functions whose compiled code **actually ran**
    /// (`exec_count > 0`).  Compiling is not running: a function can sit in the
    /// cache while the interpreter executes the program.
    pub ran_compiled: usize,
}

/// A run, plus the JIT record when the column is the JIT.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub outcome: RunOutcome,
    pub jit: Option<JitInfo>,
}

impl Run {
    fn of(outcome: RunOutcome) -> Run {
        Run { outcome, jit: None }
    }
}

// ---------------------------------------------------------------------------
// Toolchains
// ---------------------------------------------------------------------------

#[path = "../clr_support/mod.rs"]
mod clr_support;

/// Is `name` an executable on `PATH`?  A lookup, not a spawn: whether a tool is
/// *present* must not depend on whether a probe process happened to start in
/// time (`lang_matrix`'s rule: a tool that is present must run).
fn on_path(name: &str) -> bool {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(&file).is_file()))
}

/// Does `dotnet --list-runtimes` show the .NET 9 runtime that the emitted
/// `runtimeconfig.json` asks for?  (The SDK alone is not enough: a host with a
/// newer-only runtime cannot run the emitted assembly.)  One spawn, with a
/// timeout, cached for the process.
fn dotnet_has_runtime_9() -> bool {
    static ANSWER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ANSWER.get_or_init(|| {
        let dir = match tempfile::tempdir() {
            Ok(d) => d,
            Err(_) => return false,
        };
        let mut c = Command::new("dotnet");
        c.arg("--list-runtimes").env("DOTNET_CLI_TELEMETRY_OPTOUT", "1").env("DOTNET_NOLOGO", "1");
        match run_proc(c, dir.path(), Duration::from_secs(30)) {
            Ok(p) => !p.timed_out && p.stdout.lines().any(|l| l.starts_with("Microsoft.NETCore.App 9.")),
            Err(_) => false,
        }
    })
}

/// The name of the missing tool if this machine cannot run `backend`, else
/// `None`.  This is the only function allowed to decide a cell is "not run".
/// Each answer is computed once per process.
pub fn tool_missing(backend: Backend) -> Option<&'static str> {
    use std::sync::OnceLock;
    static CACHE: [OnceLock<Option<&'static str>>; 9] = [
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
    ];
    let slot = Backend::ALL.iter().position(|b| *b == backend).expect("backend in ALL");
    *CACHE[slot].get_or_init(|| tool_missing_uncached(backend))
}

fn tool_missing_uncached(backend: Backend) -> Option<&'static str> {
    match backend {
        Backend::Native => {
            if !cfg!(any(target_os = "linux", target_os = "macos")) {
                Some("native linker (linux or macos host)")
            } else if !cfg!(target_arch = "x86_64") {
                // The committed ledger's `native` cells describe x86-64 code (it is
                // generated on a Linux x86-64 host).  An arm64 host emits different
                // code and refuses programs x86-64 compiles (#21688), so comparing
                // it against this ledger would fail on the architecture, not on a
                // regression.  It is reported as not run until the ledger carries
                // an arm64 column of its own.
                Some("native x86-64 host (arm64 native is tracked in #21688)")
            } else if !on_path("cc") {
                Some("cc")
            } else {
                None
            }
        }
        Backend::Llvm => (!on_path("clang")).then_some("clang"),
        Backend::Wasm | Backend::Vm | Backend::Jit | Backend::Riscv32 => None,
        Backend::Jvm => (!on_path("java")).then_some("java"),
        Backend::Clr => {
            if !on_path("dotnet") {
                Some("dotnet")
            } else if !dotnet_has_runtime_9() {
                Some("dotnet runtime 9.x")
            } else if clr_support::find_ilasm().is_none() {
                Some("ilasm")
            } else {
                None
            }
        }
        Backend::Beam => (!on_path("erl")).then_some("erl"),
    }
}

/// `java`/`javac` without the launcher's banner.  `JAVA_TOOL_OPTIONS`,
/// `_JAVA_OPTIONS` and (JDK 9+) `JDK_JAVA_OPTIONS` make the JVM print
/// `Picked up ...` on stderr, and the JVM launcher below reads the program's
/// result from stderr, so all three are removed for the child: the harness
/// must not depend on the caller's environment, and options such as
/// `-javaagent` must not reach the program under test.  This is the only
/// place the harness launches a JVM, which is why the BUILD line needs no
/// `JAVA_TOOL_OPTIONS=` prefix (a form Windows `cmd /C` cannot run anyway).
fn java_cmd(program: &str) -> Command {
    let mut c = Command::new(program);
    c.env_remove("JAVA_TOOL_OPTIONS")
        .env_remove("_JAVA_OPTIONS")
        .env_remove("JDK_JAVA_OPTIONS");
    c
}

/// How long a child may run before it is killed and reported as a crash.
const TIMEOUT: Duration = Duration::from_secs(60);

/// The finished child process.
struct Proc {
    /// `Some(code)` for a normal exit, `None` if a signal ended it.
    code: Option<i32>,
    timed_out: bool,
    stdout: String,
    stderr: String,
}

/// Kill a child **and everything it started**.  `java`, `dotnet` and `erl`
/// are launchers that fork the real work; killing only the launcher would leak
/// the rest.  On Unix the child leads its own process group (see `run_proc`)
/// and the whole group is signalled; on Windows `taskkill /T` takes the tree
/// (best effort).
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-s", "KILL", "--", &format!("-{}", child.id())])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Run `cmd` to completion with a timeout.  Output goes to files in `dir`
/// rather than pipes, so a chatty child cannot fill a pipe and deadlock the
/// poll loop.
fn run_proc(mut cmd: Command, dir: &Path, limit: Duration) -> Result<Proc, String> {
    let out_path = dir.join("proc.stdout");
    let err_path = dir.join("proc.stderr");
    let out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
    let err = std::fs::File::create(&err_path).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A group of its own, so a timeout can kill the whole tree.
        cmd.process_group(0);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|e| format!("spawn failed: {e}"))?;
    let start = Instant::now();
    let (status, timed_out) = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break (Some(s), false),
            None if start.elapsed() > limit => {
                kill_tree(&mut child);
                break (None, true);
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    };
    Ok(Proc {
        code: status.and_then(|s| s.code()),
        timed_out,
        stdout: String::from_utf8_lossy(&std::fs::read(&out_path).unwrap_or_default()).into_owned(),
        stderr: String::from_utf8_lossy(&std::fs::read(&err_path).unwrap_or_default()).into_owned(),
    })
}

/// The most informative line of a tool's diagnostic: the first one that says
/// `error` (or an exception name), else the first non-blank line.
fn first_line(s: &str) -> String {
    let lines = || s.lines().map(str::trim).filter(|l| !l.is_empty());
    let pick = lines()
        .find(|l| {
            let low = l.to_ascii_lowercase();
            low.contains("error") && !low.contains("warning") || low.contains("exception")
        })
        .or_else(|| lines().next())
        .unwrap_or("");
    pick.chars().take(200).collect()
}

// ---------------------------------------------------------------------------
// The frontend, once per program
// ---------------------------------------------------------------------------

/// Run the Nib frontend on `src`, turning a panic into a value.  A panic is a
/// real defect (the lexer panics on bad bytes, #21040), so it is *reported*,
/// not hidden: the caller classifies it as a crash.
pub fn frontend(src: &str) -> Result<interpreter_ir::IIRModule, FrontendFailure> {
    let r = std::panic::catch_unwind(|| lang_aot::compile_source_to_iir_at(Language::Nib, None, src, "main"));
    match r {
        Ok(Ok(m)) => Ok(m),
        Ok(Err(e)) => Err(FrontendFailure::Refused(format!("{e:?}"))),
        Err(p) => Err(FrontendFailure::Panicked(panic_text(&p))),
    }
}

#[derive(Clone, Debug)]
pub enum FrontendFailure {
    Refused(String),
    Panicked(String),
}

pub fn panic_text(p: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = p.downcast_ref::<String>() {
        first_line(s)
    } else if let Some(s) = p.downcast_ref::<&str>() {
        first_line(s)
    } else {
        "panic".to_string()
    }
}

fn frontend_outcome(f: FrontendFailure) -> RunOutcome {
    match f {
        FrontendFailure::Refused(message) => RunOutcome::CompileError { stage: "frontend", message },
        FrontendFailure::Panicked(message) => RunOutcome::Crash { stage: "frontend", message },
    }
}

/// Wall-clock limit for one in-process stage (frontend, emitter, runtime).
/// It has to exceed [`TIMEOUT`], because a stage may wait on a child process.
const STAGE_LIMIT: Duration = Duration::from_secs(150);

/// Stack for the thread that runs a stage.  The frontend and the emitters
/// recurse on the program's nesting; the million-parenthesis row must be
/// *classified* (refused, or crashed), not abort the whole test binary.
const STAGE_STACK: usize = 512 * 1024 * 1024;

/// Run `body` on its own thread with a big stack and a wall-clock limit.
/// `Err("timeout")` if it does not finish (the thread is abandoned: it cannot
/// be killed, but it can no longer block the harness); `Err(panic text)` if it
/// panicked.
fn limited<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().stack_size(STAGE_STACK).spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
        let _ = tx.send(r.map_err(|p| panic_text(&p)));
    });
    if let Err(e) = spawned {
        return Err(format!("cannot start a worker thread: {e}"));
    }
    match rx.recv_timeout(STAGE_LIMIT) {
        Ok(r) => r,
        Err(_) => Err("timeout".to_string()),
    }
}

/// [`frontend`], on a limited thread: a hang is reported, a panic is reported.
pub fn frontend_limited(src: &str) -> Result<interpreter_ir::IIRModule, FrontendFailure> {
    let src = src.to_string();
    match limited(move || frontend(&src)) {
        Ok(r) => r,
        Err(m) if m == "timeout" => Err(FrontendFailure::Panicked("timeout".into())),
        Err(m) => Err(FrontendFailure::Panicked(m)),
    }
}

/// Run `src` on `backend`.  The caller has already checked [`tool_missing`].
/// Every in-process stage (frontend, WASM, VM, JIT, the emitters) runs on a
/// worker thread with a limit, so a hang is `crash: timeout` and a panic is a
/// `crash`, never a stalled or aborted harness.
pub fn run(backend: Backend, src: &str) -> Run {
    let src = src.to_string();
    let stage = backend.name();
    let r = limited(move || match backend {
        Backend::Native => run_native(&src),
        Backend::Llvm => run_llvm(&src),
        Backend::Wasm => run_wasm(&src),
        Backend::Jvm => run_jvm(&src),
        Backend::Clr => run_clr(&src),
        Backend::Beam => run_beam(&src),
        Backend::Vm => run_vm(&src),
        Backend::Jit => run_jit(&src),
        Backend::Riscv32 => run_riscv32(&src),
    });
    match r {
        Ok(run) => run,
        Err(message) => Run::of(RunOutcome::Crash { stage, message }),
    }
}

// ---------------------------------------------------------------------------
// native
// ---------------------------------------------------------------------------

fn run_native(src: &str) -> Run {
    // The frontend is run first so a refusal is reported as the frontend's,
    // not as a failure of the native compiler.
    if let Err(f) = frontend(src) {
        return Run::of(frontend_outcome(f));
    }
    let dir = tempfile::tempdir().expect("native: temp dir");
    let src_path = dir.path().join("prog.nib");
    std::fs::write(&src_path, src).expect("native: write source");
    let exe = dir.path().join(format!("prog{}", std::env::consts::EXE_SUFFIX));
    let request = lang_aot::LanguageRequest { language: Language::Nib, release: None };
    #[cfg(target_os = "linux")]
    let built = lang_aot::compile_file_to_linux_executable(&src_path, &exe, request);
    #[cfg(target_os = "macos")]
    let built = lang_aot::compile_file_to_macos_executable(&src_path, &exe, request);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let built: Result<(), lang_aot::LangAotError> = {
        let _ = (&exe, request);
        Ok(())
    };
    if let Err(e) = built {
        return Run::of(RunOutcome::CompileError { stage: "native-emit", message: first_line(&format!("{e:?}")) });
    }
    exit_code_outcome(Command::new(&exe), dir.path(), "native-run")
}

/// Windows reports a process's exit code as a 32-bit value, so a program that
/// exits with a byte above 127 can come back negative or widened; fold a
/// negative code to the byte the program meant (`lang_matrix` does the same).
/// Elsewhere the code is already the byte.
pub fn posix_exit_status(code: i32) -> i32 {
    if cfg!(windows) && (-255..=-1).contains(&code) {
        code & 0xFF
    } else {
        code
    }
}

/// Run an executable and turn its exit status into an outcome.  A signal (no
/// exit code) or a timeout is a crash; a code is the program's result.
fn exit_code_outcome(cmd: Command, dir: &Path, stage: &'static str) -> Run {
    match run_proc(cmd, dir, TIMEOUT) {
        Err(m) => Run::of(RunOutcome::Crash { stage, message: m }),
        Ok(p) if p.timed_out => Run::of(RunOutcome::Crash { stage, message: "timeout".into() }),
        Ok(p) => match p.code {
            Some(c) => Run::of(RunOutcome::Value(i64::from(posix_exit_status(c)))),
            None => Run::of(RunOutcome::Crash { stage, message: "killed by a signal".into() }),
        },
    }
}

// ---------------------------------------------------------------------------
// LLVM
// ---------------------------------------------------------------------------

fn run_llvm(src: &str) -> Run {
    let module = match frontend(src) {
        Ok(m) => m,
        Err(f) => return Run::of(frontend_outcome(f)),
    };
    let triple = Command::new("clang")
        .arg("-dumpmachine")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let ll = match lang_aot::compile_iir_to_llvm(module, "lm", &triple) {
        Ok(ll) => ll,
        Err(e) => {
            return Run::of(RunOutcome::CompileError { stage: "llvm-emit", message: first_line(&format!("{e:?}")) })
        }
    };
    let dir = tempfile::tempdir().expect("llvm: temp dir");
    let ll_path = dir.path().join("prog.ll");
    std::fs::write(&ll_path, &ll).expect("llvm: write .ll");
    let exe = dir.path().join(format!("prog{}", std::env::consts::EXE_SUFFIX));
    let mut clang = Command::new("clang");
    clang.arg("-x").arg("ir").arg(&ll_path).arg("-x").arg("none");
    if cfg!(target_os = "linux") {
        clang.arg("-lm");
    }
    clang.arg("-o").arg(&exe);
    match run_proc(clang, dir.path(), TIMEOUT) {
        Err(m) => return Run::of(RunOutcome::Crash { stage: "llvm-clang", message: m }),
        Ok(p) if p.timed_out => return Run::of(RunOutcome::Crash { stage: "llvm-clang", message: "timeout".into() }),
        Ok(p) if p.code != Some(0) => {
            return Run::of(RunOutcome::CompileError { stage: "llvm-clang", message: first_line(&p.stderr) })
        }
        Ok(_) => {}
    }
    exit_code_outcome(Command::new(&exe), dir.path(), "llvm-run")
}

// ---------------------------------------------------------------------------
// WASM
// ---------------------------------------------------------------------------

fn run_wasm(src: &str) -> Run {
    let module = match frontend(src) {
        Ok(m) => m,
        Err(f) => return Run::of(frontend_outcome(f)),
    };
    let wasm = match lang_aot::compile_iir_to_wasm(module) {
        Ok(w) => w,
        Err(e) => {
            return Run::of(RunOutcome::CompileError { stage: "wasm-emit", message: first_line(&format!("{e:?}")) })
        }
    };
    // Nib has no output, so the module imports nothing and no host is needed.
    let rt = wasm_runtime::WasmRuntime::new();
    let module = match rt.load(&wasm) {
        Ok(m) => m,
        Err(e) => return Run::of(RunOutcome::CompileError { stage: "wasm-load", message: first_line(&e) }),
    };
    let validated = match rt.validate(&module) {
        Ok(v) => v,
        Err(e) => {
            return Run::of(RunOutcome::CompileError { stage: "wasm-validate", message: first_line(&format!("{e}")) })
        }
    };
    let mut instance = match rt.instantiate(&validated) {
        Ok(i) => i,
        Err(e) => {
            return Run::of(RunOutcome::CompileError { stage: "wasm-instantiate", message: first_line(&format!("{e}")) })
        }
    };
    match rt.call(&mut instance, "main", &[]) {
        Ok(r) => match r.first() {
            Some(v) => Run::of(RunOutcome::Value(*v)),
            None => Run::of(RunOutcome::Void),
        },
        Err(e) => Run::of(RunOutcome::Crash { stage: "wasm-run", message: first_line(&format!("{e}")) }),
    }
}

// ---------------------------------------------------------------------------
// JVM
// ---------------------------------------------------------------------------

/// The launcher method this runner appends to the emitted class:
/// `main(String[])` calls the entry method and prints its result on stderr
/// (`System.err.println(<R>)`), or discards it if the entry is void.  This is
/// the launcher of `run_jvm` in `lang_matrix.rs`, minus the print-language
/// branch, plus the void case: N11 says a void `main` returns 0 *to the
/// harness*, so the harness must be able to call one.
fn run_jvm(src: &str) -> Run {
    use iir_to_jvm_class_file::serialize_jvm_class_file;
    use jvm_class_file::{
        JvmCodeAttribute, JvmConstantPoolEntry, JvmMethodAttribute, JvmMethodInfo, ACC_PUBLIC, ACC_STATIC,
    };
    let module = match frontend(src) {
        Ok(m) => m,
        Err(f) => return Run::of(frontend_outcome(f)),
    };
    let mut class = match lang_aot::compile_iir_to_jvm_class(module, "Main") {
        Ok(c) => c,
        Err(e) => {
            return Run::of(RunOutcome::CompileError { stage: "jvm-emit", message: first_line(&format!("{e:?}")) })
        }
    };
    let Some(entry) = class.methods.iter().find(|m| m.name == "main") else {
        return Run::of(RunOutcome::CompileError { stage: "jvm-emit", message: "no main method".into() });
    };
    let entry_desc = entry.descriptor.clone();
    let ret = entry_desc.rsplit(')').next().unwrap_or("V").to_string();

    fn cp_append(cp: &mut Vec<Option<JvmConstantPoolEntry>>, e: JvmConstantPoolEntry) -> u16 {
        cp.push(Some(e));
        (cp.len() - 1) as u16
    }
    let cp = &mut class.constant_pool;
    let sys_utf8 = cp_append(cp, JvmConstantPoolEntry::Utf8("java/lang/System".into()));
    let sys_class = cp_append(cp, JvmConstantPoolEntry::Class { name_index: sys_utf8 });
    let err_utf8 = cp_append(cp, JvmConstantPoolEntry::Utf8("err".into()));
    let ps_desc = cp_append(cp, JvmConstantPoolEntry::Utf8("Ljava/io/PrintStream;".into()));
    let err_nat = cp_append(cp, JvmConstantPoolEntry::NameAndType { name_index: err_utf8, descriptor_index: ps_desc });
    let err_field = cp_append(cp, JvmConstantPoolEntry::Fieldref { class_index: sys_class, name_and_type_index: err_nat });
    let ps_utf8 = cp_append(cp, JvmConstantPoolEntry::Utf8("java/io/PrintStream".into()));
    let ps_class = cp_append(cp, JvmConstantPoolEntry::Class { name_index: ps_utf8 });
    let pln_utf8 = cp_append(cp, JvmConstantPoolEntry::Utf8("println".into()));
    let pln_desc = cp_append(cp, JvmConstantPoolEntry::Utf8(format!("({ret})V")));
    let pln_nat = cp_append(cp, JvmConstantPoolEntry::NameAndType { name_index: pln_utf8, descriptor_index: pln_desc });
    let println_ref = cp_append(cp, JvmConstantPoolEntry::Methodref { class_index: ps_class, name_and_type_index: pln_nat });
    let main_utf8 = cp_append(cp, JvmConstantPoolEntry::Utf8("Main".into()));
    let main_class = cp_append(cp, JvmConstantPoolEntry::Class { name_index: main_utf8 });
    let ent_name = cp_append(cp, JvmConstantPoolEntry::Utf8("main".into()));
    let ent_desc = cp_append(cp, JvmConstantPoolEntry::Utf8(entry_desc.clone()));
    let ent_nat = cp_append(cp, JvmConstantPoolEntry::NameAndType { name_index: ent_name, descriptor_index: ent_desc });
    let entry_ref = cp_append(cp, JvmConstantPoolEntry::Methodref { class_index: main_class, name_and_type_index: ent_nat });
    let _ = cp_append(cp, JvmConstantPoolEntry::Utf8("([Ljava/lang/String;)V".into()));
    let [eh, el] = entry_ref.to_be_bytes();
    let [rh, rl] = err_field.to_be_bytes();
    let [ph, pl] = println_ref.to_be_bytes();
    let slots = match ret.as_str() {
        "J" | "D" => 2,
        "V" => 0,
        _ => 1,
    };
    let (code, max_stack) = if ret == "V" {
        (vec![0xB8, eh, el, 0xB1], 1)
    } else {
        (vec![0xB2, rh, rl, 0xB8, eh, el, 0xB6, ph, pl, 0xB1], 1 + slots)
    };
    class.methods.push(JvmMethodInfo {
        access_flags: ACC_PUBLIC | ACC_STATIC,
        name: "main".into(),
        descriptor: "([Ljava/lang/String;)V".into(),
        attributes: vec![JvmMethodAttribute::Code(JvmCodeAttribute {
            name: "Code".into(),
            max_stack,
            max_locals: 1,
            code,
            nested_attributes: vec![],
        })],
    });
    let bytes = serialize_jvm_class_file(&class);
    let dir = tempfile::tempdir().expect("jvm: temp dir");
    std::fs::write(dir.path().join("Main.class"), &bytes).expect("jvm: write class");
    let mut java = java_cmd("java");
    java.arg("-XX:-UsePerfData").arg("-Xshare:auto").arg("-cp").arg(dir.path()).arg("Main");
    let p = match run_proc(java, dir.path(), TIMEOUT) {
        Ok(p) => p,
        Err(m) => return Run::of(RunOutcome::Crash { stage: "jvm-run", message: m }),
    };
    if p.timed_out {
        return Run::of(RunOutcome::Crash { stage: "jvm-run", message: "timeout".into() });
    }
    if p.code != Some(0) {
        // A class the JVM refuses to load is the compiler's fault; an
        // exception thrown by the program's own code is a crash.
        let bad_class = ["VerifyError", "ClassFormatError", "LinkageError", "NoSuchMethodError", "IncompatibleClassChangeError", "Unable to initialize main class"]
            .iter()
            .any(|m| p.stderr.contains(m));
        let message = first_line(&p.stderr);
        return Run::of(if bad_class {
            RunOutcome::CompileError { stage: "jvm-load", message }
        } else {
            RunOutcome::Crash { stage: "jvm-run", message }
        });
    }
    if ret == "V" {
        return Run::of(RunOutcome::Void);
    }
    let text = p.stderr.trim();
    match text {
        "true" => Run::of(RunOutcome::Value(1)),
        "false" => Run::of(RunOutcome::Value(0)),
        _ => match text.parse::<i64>() {
            Ok(v) => Run::of(RunOutcome::Value(v)),
            Err(_) => Run::of(RunOutcome::Crash { stage: "jvm-run", message: format!("unparseable result {:?}", first_line(text)) }),
        },
    }
}

// ---------------------------------------------------------------------------
// CLR
// ---------------------------------------------------------------------------

fn run_clr(src: &str) -> Run {
    let module = match frontend(src) {
        Ok(m) => m,
        Err(f) => return Run::of(frontend_outcome(f)),
    };
    let il = match lang_aot::compile_iir_to_cil_text(module, "Main") {
        Ok(il) => il,
        Err(e) => {
            return Run::of(RunOutcome::CompileError { stage: "clr-emit", message: first_line(&format!("{e:?}")) })
        }
    };
    let Some(ilasm) = clr_support::find_ilasm() else {
        return Run::of(RunOutcome::Crash { stage: "clr-ilasm", message: "ilasm vanished".into() });
    };
    let dir = tempfile::tempdir().expect("clr: temp dir");
    let il_path = dir.path().join("Main.il");
    std::fs::write(&il_path, &il).expect("clr: write il");
    let dll = dir.path().join("Main.dll");
    let mut asm = Command::new(&ilasm);
    asm.arg("-dll=false").arg("-exe").arg(format!("-output={}", dll.display())).arg(&il_path);
    match run_proc(asm, dir.path(), TIMEOUT) {
        Err(m) => return Run::of(RunOutcome::Crash { stage: "clr-ilasm", message: m }),
        Ok(p) if p.timed_out => return Run::of(RunOutcome::Crash { stage: "clr-ilasm", message: "timeout".into() }),
        Ok(p) if p.code != Some(0) || !dll.exists() => {
            return Run::of(RunOutcome::CompileError {
                stage: "clr-ilasm",
                message: first_line(&format!("{}\n{}", p.stdout, p.stderr)),
            })
        }
        Ok(_) => {}
    }
    std::fs::write(
        dir.path().join("Main.runtimeconfig.json"),
        r#"{ "runtimeOptions": { "tfm": "net9.0", "framework": { "name": "Microsoft.NETCore.App", "version": "9.0.0" } } }"#,
    )
    .expect("clr: runtimeconfig");
    let mut dn = Command::new("dotnet");
    dn.arg(&dll).env("DOTNET_CLI_TELEMETRY_OPTOUT", "1").env("DOTNET_NOLOGO", "1");
    let p = match run_proc(dn, dir.path(), TIMEOUT) {
        Ok(p) => p,
        Err(m) => return Run::of(RunOutcome::Crash { stage: "clr-run", message: m }),
    };
    if p.timed_out {
        return Run::of(RunOutcome::Crash { stage: "clr-run", message: "timeout".into() });
    }
    if p.code != Some(0) {
        let bad_il = ["InvalidProgramException", "BadImageFormatException", "MissingMethodException", "TypeLoadException", "FileLoadException"]
            .iter()
            .any(|m| p.stderr.contains(m));
        let message = first_line(&p.stderr);
        return Run::of(if bad_il {
            RunOutcome::CompileError { stage: "clr-load", message }
        } else {
            RunOutcome::Crash { stage: "clr-run", message }
        });
    }
    let code = p
        .stderr
        .split_once("<<EXIT>>")
        .and_then(|(_, rest)| rest.split_once("<</EXIT>>"))
        .and_then(|(v, _)| v.trim().parse::<i64>().ok());
    match code {
        Some(v) => Run::of(RunOutcome::Value(v)),
        None => Run::of(RunOutcome::Crash { stage: "clr-run", message: "no <<EXIT>> marker".into() }),
    }
}

// ---------------------------------------------------------------------------
// BEAM
// ---------------------------------------------------------------------------

fn run_beam(src: &str) -> Run {
    let module = match frontend(src) {
        Ok(m) => m,
        Err(f) => return Run::of(frontend_outcome(f)),
    };
    let name = "nibconf";
    let bytes = match lang_aot::compile_iir_to_beam(module, name) {
        Ok(b) => b,
        Err(e) => {
            return Run::of(RunOutcome::CompileError { stage: "beam-emit", message: first_line(&format!("{e:?}")) })
        }
    };
    let dir = tempfile::tempdir().expect("beam: temp dir");
    std::fs::write(dir.path().join(format!("{name}.beam")), &bytes).expect("beam: write");
    let mut erl = Command::new("erl");
    erl.current_dir(dir.path())
        .arg("-noshell")
        .arg("-pa")
        .arg(dir.path())
        .arg("-eval")
        .arg(format!("io:format(\"<<R>>~w<</R>>~n\",[{name}:main()]),halt(0)."));
    let p = match run_proc(erl, dir.path(), TIMEOUT) {
        Ok(p) => p,
        Err(m) => return Run::of(RunOutcome::Crash { stage: "beam-run", message: m }),
    };
    if p.timed_out {
        return Run::of(RunOutcome::Crash { stage: "beam-run", message: "timeout".into() });
    }
    if p.code != Some(0) {
        // OTP writes its error report to stdout.  A module the loader refuses
        // is the compiler's fault.
        let text = format!("{}\n{}", p.stdout, p.stderr);
        // `{undef,[{nibconf,...` is what a module that failed to load looks
        // like to the caller; OTP only sometimes also prints the loader's own
        // report (a race), so the classification must not depend on it.
        let bad_module = ["bad_beam", "badfile", "load_failed", "not_purged", "{bad_", "beam_load", "{undef,[{nibconf,"]
            .iter()
            .any(|m| text.contains(m));
        let message = first_line(&text);
        return Run::of(if bad_module {
            RunOutcome::CompileError { stage: "beam-load", message }
        } else {
            RunOutcome::Crash { stage: "beam-run", message }
        });
    }
    let term = p
        .stdout
        .split_once("<<R>>")
        .and_then(|(_, rest)| rest.split_once("<</R>>"))
        .map(|(v, _)| v.trim().to_string());
    match term.as_deref() {
        Some("true") => Run::of(RunOutcome::Value(1)),
        Some("false") => Run::of(RunOutcome::Value(0)),
        Some(t) => match t.parse::<i64>() {
            Ok(v) => Run::of(RunOutcome::Value(v)),
            // A void `main` yields some atom; the caller decides whether that
            // is acceptable for a program it knows to be void.
            Err(_) => Run::of(RunOutcome::Void),
        },
        None => Run::of(RunOutcome::Crash { stage: "beam-run", message: "no <<R>> marker".into() }),
    }
}

// ---------------------------------------------------------------------------
// VM and JIT
// ---------------------------------------------------------------------------

/// The shared IIR passes the code-generating backends run, so the VM and JIT
/// execute the same module (a copy of `lower_dynamic_for_generic_engine` in
/// `lang_matrix.rs`, minus the Twig-only step).
fn lower_for_generic_engine(module: &mut interpreter_ir::IIRModule) {
    iir_builtin_lowering::lower_global_io(module);
    iir_builtin_lowering::lower_closures_to_heap(module).expect("closure lowering");
    iir_builtin_lowering::lower_heap_builtins(module).expect("heap lowering");
    iir_builtin_lowering::intern_symbols_structural(module);
}

fn value_outcome(result: Option<vm_core::value::Value>) -> RunOutcome {
    match result {
        Some(vm_core::value::Value::Null) | None => RunOutcome::Void,
        Some(v) => match v.as_i64() {
            Some(n) => RunOutcome::Value(n),
            None => RunOutcome::Crash { stage: "vm-run", message: format!("non-integer result {v:?}") },
        },
    }
}

fn run_vm(src: &str) -> Run {
    let mut module = match frontend(src) {
        Ok(m) => m,
        Err(f) => return Run::of(frontend_outcome(f)),
    };
    lower_for_generic_engine(&mut module);
    let entry = module.entry_point.clone().unwrap_or_else(|| "main".to_string());
    let mut vm = vm_core::core::VMCore::new();
    match vm.execute(&mut module, &entry, &[]) {
        Ok(r) => Run::of(value_outcome(r)),
        Err(e) => Run::of(RunOutcome::Crash { stage: "vm-run", message: first_line(&format!("{e:?}")) }),
    }
}

/// The functions `main` reaches: `entry` and every function named by a `call`
/// instruction in a function already reached.
fn reachable_functions(module: &interpreter_ir::IIRModule, entry: &str) -> Vec<String> {
    use interpreter_ir::Operand;
    let known: std::collections::BTreeSet<&str> = module.functions.iter().map(|f| f.name.as_str()).collect();
    let mut seen: Vec<String> = vec![entry.to_string()];
    let mut i = 0;
    while i < seen.len() {
        if let Some(f) = module.get_function(&seen[i]) {
            for instr in &f.instructions {
                if instr.op == "call" {
                    for src in &instr.srcs {
                        if let Operand::Var(n) = src {
                            if known.contains(n.as_str()) && !seen.contains(n) {
                                seen.push(n.clone());
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    seen
}

/// The JIT column.
///
/// **What counts as "ran compiled" (#21482).**  `JITCore::execute_with_jit`
/// compiles eagerly but then runs `main` through `VMCore::execute`, and the
/// JIT's handlers intercept only a `call`: the entry function itself is always
/// interpreted, so a green `execute_with_jit` proves nothing about compiled
/// code.  This runner instead compiles every function it can and runs the entry
/// with `JITCore::execute`, which hands a compiled `main` to the backend
/// directly.  The function-by-function `exec_count` in `cache_stats` is then the
/// evidence: a function counts only if its compiled code **executed**.
fn run_jit(src: &str) -> Run {
    use jit_core::core::JITCore;
    use jit_core::GenericCirJit;
    let mut module = match frontend(src) {
        Ok(m) => m,
        Err(f) => return Run::of(frontend_outcome(f)),
    };
    lower_for_generic_engine(&mut module);
    let entry = module.entry_point.clone().unwrap_or_else(|| "main".to_string());
    let mut vm = vm_core::core::VMCore::new();
    let backend = GenericCirJit::new();
    let mut jit = JITCore::new(&mut vm, Box::new(backend));
    let names: Vec<String> = module.functions.iter().map(|f| f.name.clone()).collect();
    for name in &names {
        // `Ok(false)` means the backend cannot lower this function: it stays
        // interpreted, and the honesty record below says so.
        let _ = jit.compile(&mut vm, &module, name);
    }
    let result = jit.execute(&mut vm, &mut module, &entry, &[]);
    let reached = reachable_functions(&module, &entry);
    let stats = jit.cache_stats();
    let ran = |n: &String| {
        stats.get(n).and_then(|m| m.get("exec_count")).and_then(|c| c.parse::<u64>().ok()).unwrap_or(0) > 0
    };
    let info = JitInfo {
        reached: reached.len(),
        cached: reached.iter().filter(|n| jit.is_compiled(n)).count(),
        ran_compiled: reached.iter().filter(|n| ran(n)).count(),
    };
    match result {
        Ok(r) => Run { outcome: value_outcome(r), jit: Some(info) },
        Err(e) => Run {
            outcome: RunOutcome::Crash { stage: "jit-run", message: first_line(&format!("{e:?}")) },
            jit: Some(info),
        },
    }
}

// ---------------------------------------------------------------------------
// riscv32 (flat image on the in-repo simulator)
// ---------------------------------------------------------------------------

/// RAM of the machine `riscv-backend`'s entry stub assumes: it sets `sp` to
/// this address.
const RISCV32_MEMORY: usize = 64 * 1024;

/// Stack room a program is given below that address.  An image too large to
/// leave it (the generated operator bundles) runs on a bigger machine, whose
/// loader sets `sp` itself, as the stub allows.
const RISCV32_STACK_ROOM: usize = 16 * 1024;

/// RAM of that bigger machine.
const RISCV32_BIG_MEMORY: usize = 4 * 1024 * 1024;

/// Instructions a corpus program may execute before the cell is called a
/// non-halt.  The longest legitimate row,
/// `spec-n16-a-finishing-program-needs-far-fewer-than-ten-million-steps-01`,
/// is 65,025 turns of a nested loop: the oracle finishes it within its
/// 10,000,000 fuel, and as RV32I it takes 3,659,051 instructions.
pub const RISCV32_STEP_BUDGET: usize = 20_000_000;

fn run_riscv32(src: &str) -> Run {
    // The frontend first, so a refusal or a panic is named like every other
    // column's.
    if let Err(f) = frontend(src) {
        return Run::of(frontend_outcome(f));
    }
    let fail = |stage, message: String| Run::of(RunOutcome::CompileError { stage, message });
    let dir = match tempfile::tempdir() {
        Ok(d) => d,
        Err(e) => return fail("riscv32-emit", e.to_string()),
    };
    let (source, image) = (dir.path().join("main.nib"), dir.path().join("main.bin"));
    if let Err(e) = std::fs::write(&source, src) {
        return fail("riscv32-emit", e.to_string());
    }
    // The production entry point, exactly as `lang-aot --emit=riscv32` calls it.
    if let Err(e) = lang_aot::compile_file_to_riscv32_bin(&source, &image, Language::Nib) {
        return fail("riscv32-emit", first_line(&e.to_string()));
    }
    let bytes = match std::fs::read(&image) {
        Ok(b) => b,
        Err(e) => return fail("riscv32-emit", e.to_string()),
    };
    let fits = bytes.len() + RISCV32_STACK_ROOM <= RISCV32_MEMORY;
    let memory = if fits { RISCV32_MEMORY } else { RISCV32_BIG_MEMORY };
    if bytes.len() + RISCV32_STACK_ROOM > memory {
        return fail("riscv32-load", "image is larger than the simulated RAM".to_string());
    }
    let mut sim = riscv_simulator::RiscVSimulator::new(memory);
    sim.load_program(&bytes);
    if !fits {
        sim.regs.write(2, (memory - 16) as u32);
    }
    let result = sim.run_loaded_with_limit(RISCV32_STEP_BUDGET);
    Run::of(if let Some(status) = sim.exit_code {
        // The exit service is how the image reports a fault (status 2 is the
        // memory-bounds and stack guard); `a0` is then not a result.
        RunOutcome::Crash { stage: "riscv32-run", message: format!("exit service, status {status}") }
    } else if result.halted {
        // `a0` is read unmasked: a `u8` that was left holding 300 must show.
        RunOutcome::Value(i64::from(sim.regs.read(riscv_encoder::A0 as usize) as i32))
    } else {
        RunOutcome::Crash { stage: "riscv32-run", message: format!("did not halt within {} steps", result.steps) }
    })
}
