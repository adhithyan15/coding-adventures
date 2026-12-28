//! The eight engine runners (BF08 §2).
//!
//! Each takes the module the front end produced and a stdin byte string, and
//! returns what was observed.  The toolchain steps are those of
//! `lang_matrix.rs` (`run_native`, `run_llvm`, `run_wasm`, `run_jvm`,
//! `run_clr`, `run_beam`, `run_vm`, `run_jit`), copied for the reason
//! `nib_conformance/runners.rs` gives: the matrix runners are private, panic on
//! failure and compare trimmed lossy text, and here a failure is data and the
//! bytes must stay bytes.  The host services (Wasm imports, VM and JIT
//! byte capabilities, `env.BFRuntime`) keep the matrix's contracts.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use interpreter_ir::{exception_kind, IIRModule};
use lang_aot::LangAotError;

use super::observe::{Ending, Exit, Observed};

#[path = "../clr_support/mod.rs"]
mod clr_support;
#[path = "../common/mod.rs"]
#[allow(dead_code)]
mod common;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Engine {
    Vm,
    Jit,
    Wasm,
    Jvm,
    Clr,
    Beam,
    Llvm,
    Native,
}

impl Engine {
    pub const ALL: [Engine; 8] =
        [Engine::Vm, Engine::Jit, Engine::Wasm, Engine::Jvm, Engine::Clr, Engine::Beam, Engine::Llvm, Engine::Native];

    pub fn name(self) -> &'static str {
        match self {
            Engine::Vm => "vm",
            Engine::Jit => "jit",
            Engine::Wasm => "wasm",
            Engine::Jvm => "jvm",
            Engine::Clr => "clr",
            Engine::Beam => "beam",
            Engine::Llvm => "llvm",
            Engine::Native => "native",
        }
    }

    /// Is this engine a compiled artifact run as its own process?
    pub fn has_process(self) -> bool {
        !matches!(self, Engine::Vm | Engine::Jit | Engine::Wasm)
    }
}

// ---------------------------------------------------------------------------
// Toolchains
// ---------------------------------------------------------------------------

fn on_path(name: &str) -> bool {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(&file).is_file()))
}

/// Does the .NET 9 runtime the emitted `runtimeconfig.json` asks for exist?
fn dotnet_has_runtime_9() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        let mut dotnet = Command::new("dotnet");
        dotnet.arg("--list-runtimes").env("DOTNET_CLI_TELEMETRY_OPTOUT", "1").env("DOTNET_NOLOGO", "1");
        probe(dotnet).is_ok_and(|p| {
            String::from_utf8_lossy(&p.stdout).lines().any(|l| l.starts_with("Microsoft.NETCore.App 9."))
        })
    })
}

/// The ledger's subprocess columns were recorded on this kind of host.  Their
/// failure shapes (signals, exception text, libc input translation, heap
/// layout) differ elsewhere, so elsewhere they are not compared (BF08 §4).
pub const LEDGER_HOST: bool = cfg!(all(target_os = "linux", target_arch = "x86_64"));

/// The missing tool that keeps this host from running `engine`, if any.  This
/// is the only place allowed to decide a cell is "not run".
pub fn tool_missing(engine: Engine) -> Option<&'static str> {
    if engine.has_process() && !LEDGER_HOST {
        return Some("x86-64 linux, the ledger's host");
    }
    match engine {
        Engine::Vm | Engine::Jit | Engine::Wasm => None,
        Engine::Jvm => (!on_path("java") || !on_path("javac")).then_some("java/javac"),
        Engine::Clr => {
            if !on_path("dotnet") {
                Some("dotnet")
            } else if !dotnet_has_runtime_9() {
                Some("dotnet runtime 9.x")
            } else {
                clr_support::find_ilasm().is_none().then_some("ilasm")
            }
        }
        Engine::Beam => (!on_path("erl")).then_some("erl"),
        Engine::Llvm => (!on_path("clang")).then_some("clang"),
        Engine::Native => (!on_path("cc")).then_some("cc"),
    }
}

// ---------------------------------------------------------------------------
// Processes
// ---------------------------------------------------------------------------

const TIMEOUT: Duration = Duration::from_secs(120);

struct Proc {
    exit: Exit,
    timed_out: bool,
    stdout: Vec<u8>,
    stderr: String,
}

/// Run `cmd` with `stdin`, a timeout, and output in files (no pipe deadlock).
/// On a timeout the whole process group is killed, because `java`, `dotnet`
/// and `erl` are launchers.
fn run_proc(mut cmd: Command, dir: &Path, stdin: &[u8]) -> Result<Proc, String> {
    let out_path = dir.join("proc.stdout");
    let err_path = dir.join("proc.stderr");
    let out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
    let err = std::fs::File::create(&err_path).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.stdin(Stdio::piped()).stdout(out).stderr(err).spawn().map_err(|e| format!("spawn: {e}"))?;
    let mut pipe = child.stdin.take().expect("piped stdin");
    let bytes = stdin.to_vec();
    // A program may exit without reading everything; a broken pipe is fine.
    let writer = std::thread::spawn(move || drop(pipe.write_all(&bytes)));
    let start = Instant::now();
    let (status, timed_out) = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break (Some(s), false),
            None if start.elapsed() > TIMEOUT => {
                #[cfg(unix)]
                let _ = Command::new("kill").args(["-s", "KILL", "--", &format!("-{}", child.id())]).status();
                let _ = child.kill();
                let _ = child.wait();
                break (None, true);
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    };
    let _ = writer.join();
    let exit = match status {
        Some(s) => match s.code() {
            Some(c) => Exit::Code(c),
            None => {
                #[cfg(unix)]
                {
                    use std::os::unix::process::ExitStatusExt;
                    Exit::Signal(s.signal().unwrap_or(0))
                }
                #[cfg(not(unix))]
                Exit::None
            }
        },
        None => Exit::None,
    };
    Ok(Proc {
        exit,
        timed_out,
        stdout: std::fs::read(&out_path).unwrap_or_default(),
        stderr: String::from_utf8_lossy(&std::fs::read(&err_path).unwrap_or_default()).into_owned(),
    })
}

/// Run a toolchain query or helper build, under the same timeout and group
/// kill as every other process here.
fn probe(cmd: Command) -> Result<Proc, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let p = run_proc(cmd, dir.path(), b"")?;
    if p.timed_out {
        return Err("timeout".into());
    }
    Ok(p)
}

/// The first `…Exception`/`…Error` name in a tool's report: stable across runs,
/// unlike the paths and addresses around it.
fn error_name(text: &str) -> String {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
        .map(|w| w.trim_matches('.'))
        .find(|w| (w.ends_with("Exception") || w.ends_with("Error")) && !["Exception", "Error"].contains(w))
        .unwrap_or("unrecognised failure")
        .to_string()
}

/// The closed LANG83 kind that follows `prefix` in `text`, if any.
fn trap_after(text: &str, prefix: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once(prefix))
        .map(|(_, rest)| rest.split_whitespace().next().unwrap_or("").to_string())
        .find(|k| exception_kind::is_trap_kind(k))
}

fn compile_failed(stage: &'static str, e: LangAotError) -> Observed {
    match e {
        LangAotError::UnsupportedOps(u) => {
            let mut ops: Vec<&str> = u.refusals.iter().map(|r| r.op).collect();
            ops.sort_unstable();
            ops.dedup();
            Observed::failed(Ending::Unsupported(format!("ops {}", ops.join(","))))
        }
        other => {
            // The variant or limit the back end's error names, e.g. `ClassFileLimit`.
            let text = format!("{other:?}");
            let what = ["ClassFileLimit", "too many distinct variables", "UnsupportedOp", "InvalidOperand"]
                .iter()
                .find(|n| text.contains(**n))
                .map_or_else(|| text.chars().take(80).collect(), |n| n.to_string());
            Observed::failed(Ending::CompileError { stage, what })
        }
    }
}

fn crash(stage: &'static str, what: impl Into<String>) -> Observed {
    Observed::failed(Ending::Crash { stage, what: what.into() })
}

/// Turn a finished process into an observation.  `trap` is the kind read from
/// the column's channel; a non-zero exit with no kind is a crash, not a trap.
fn from_proc(stage: &'static str, p: Proc, trap: Option<String>) -> Observed {
    let ending = if p.timed_out {
        Ending::Crash { stage, what: "timeout".into() }
    } else if let Some(kind) = trap {
        Ending::Trapped(kind)
    } else {
        match p.exit {
            Exit::Code(0) => Ending::Returned,
            // A runtime that aborts on an uncaught exception names it first.
            Exit::Signal(n) if !p.stderr.contains("Exception") => Ending::Crash { stage, what: format!("signal {n}") },
            _ => Ending::Crash { stage, what: error_name(&p.stderr) },
        }
    };
    Observed { ending, stdout: p.stdout, exit: p.exit, jit_compiled: None }
}

// ---------------------------------------------------------------------------
// native and LLVM
// ---------------------------------------------------------------------------

fn run_exe(stage: &'static str, exe: &Path, dir: &Path, stdin: &[u8]) -> Observed {
    match run_proc(Command::new(exe), dir, stdin) {
        Err(m) => crash(stage, m),
        Ok(p) => {
            let trap = trap_after(&p.stderr, "trap: ");
            from_proc(stage, p, trap)
        }
    }
}

fn run_native(module: IIRModule, stdin: &[u8]) -> Observed {
    let dir = tempfile::tempdir().expect("native: temp dir");
    let exe = dir.path().join("prog");
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Err(e) = lang_aot::compile_iir_to_host_executable(&module, &exe) {
        return compile_failed("native-build", e);
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    drop(module);
    run_exe("native-run", &exe, dir.path(), stdin)
}

fn run_llvm(module: IIRModule, stdin: &[u8]) -> Observed {
    let mut query = Command::new("clang");
    query.arg("-dumpmachine");
    let triple = match probe(query) {
        Ok(p) => String::from_utf8_lossy(&p.stdout).trim().to_string(),
        Err(m) => return crash("llvm-clang", m),
    };
    let ll = match lang_aot::compile_iir_to_llvm(module, "lm", &triple) {
        Ok(ll) => ll,
        Err(e) => return compile_failed("llvm-emit", e),
    };
    let dir = tempfile::tempdir().expect("llvm: temp dir");
    let ll_path = dir.path().join("prog.ll");
    std::fs::write(&ll_path, &ll).expect("llvm: write .ll");
    let exe = dir.path().join("prog");
    let mut clang = Command::new("clang");
    clang.arg("-x").arg("ir").arg(&ll_path).arg("-x").arg("none");
    // The tape comes from the C runtime's allocator, as in `lang_matrix`.
    if ll.contains("@__twig_") || ll.contains("@__dyn_") {
        let rt = |n: &str| Path::new(env!("CARGO_MANIFEST_DIR")).join("../twig-aot/runtime").join(n);
        clang.arg(rt("dynval_runtime.c")).args(common::gc_link_args()).arg(rt("twig_runtime.c"));
    }
    if cfg!(target_os = "linux") {
        clang.arg("-lm");
    }
    clang.arg("-o").arg(&exe);
    match run_proc(clang, dir.path(), b"") {
        Err(m) => return crash("llvm-clang", m),
        Ok(p) if p.exit != Exit::Code(0) => {
            return Observed::failed(Ending::CompileError { stage: "llvm-clang", what: "clang rejected the module".into() })
        }
        Ok(_) => {}
    }
    run_exe("llvm-run", &exe, dir.path(), stdin)
}

// ---------------------------------------------------------------------------
// Wasm
// ---------------------------------------------------------------------------

type Shared<T> = Arc<Mutex<T>>;

/// The three host imports a Brainfuck module can name.  Its `.` and `,` are the
/// two host byte ops (LANG83 A3), so those are the whole of its I/O.
enum Import {
    WriteByte(Shared<Vec<u8>>),
    ReadByte(Shared<VecDeque<u8>>),
    Trap(Shared<Option<u32>>),
}

impl wasm_execution::HostFunction for Import {
    fn func_type(&self) -> &wasm_types::FuncType {
        use wasm_types::{FuncType, ValueType};
        static SINK: std::sync::LazyLock<FuncType> =
            std::sync::LazyLock::new(|| FuncType { params: vec![ValueType::I32], results: vec![] });
        static SOURCE: std::sync::LazyLock<FuncType> =
            std::sync::LazyLock::new(|| FuncType { params: vec![], results: vec![ValueType::I32] });
        match self {
            Import::ReadByte(_) => &SOURCE,
            _ => &SINK,
        }
    }

    fn call(
        &self,
        args: &[wasm_execution::WasmValue],
        _memory: Option<&mut wasm_execution::LinearMemory>,
    ) -> Result<Vec<wasm_execution::WasmValue>, wasm_execution::TrapError> {
        use wasm_execution::WasmValue;
        let arg = || match args.first() {
            Some(WasmValue::I32(v)) => Ok(*v),
            _ => Err(wasm_execution::TrapError::new("expected one i32")),
        };
        match self {
            // A value that is not a byte is a broken lowering, never truncated.
            Import::WriteByte(out) => {
                let byte = u8::try_from(arg()?)
                    .map_err(|_| wasm_execution::TrapError::new("__host_write_byte: not a byte"))?;
                out.lock().expect("out").push(byte);
            }
            Import::Trap(kind) => *kind.lock().expect("trap") = u32::try_from(arg()?).ok(),
            // -1 is end of input; the module maps it to the op's own operand.
            Import::ReadByte(input) => {
                let byte = input.lock().expect("in").pop_front();
                return Ok(vec![WasmValue::I32(byte.map_or(-1, i32::from))]);
            }
        }
        Ok(vec![])
    }
}

struct Host {
    out: Shared<Vec<u8>>,
    input: Shared<VecDeque<u8>>,
    trap: Shared<Option<u32>>,
}

impl wasm_execution::HostInterface for Host {
    fn resolve_function(&self, module: &str, name: &str) -> Option<Box<dyn wasm_execution::HostFunction>> {
        match (module, name) {
            ("env", "__host_write_byte") => Some(Box::new(Import::WriteByte(Arc::clone(&self.out)))),
            ("env", "__host_read_byte") => Some(Box::new(Import::ReadByte(Arc::clone(&self.input)))),
            ("env", "__trap") => Some(Box::new(Import::Trap(Arc::clone(&self.trap)))),
            _ => None,
        }
    }

    fn resolve_global(
        &self,
        _: &str,
        _: &str,
    ) -> Option<(wasm_types::GlobalType, std::rc::Rc<std::cell::RefCell<wasm_execution::GlobalStorage>>)> {
        None
    }

    fn resolve_memory(&self, _: &str, _: &str) -> Option<wasm_execution::LinearMemory> {
        None
    }

    fn resolve_table(&self, _: &str, _: &str) -> Option<wasm_execution::Table> {
        None
    }
}

fn run_wasm(module: IIRModule, stdin: &[u8]) -> Observed {
    let wasm = match lang_aot::compile_iir_to_wasm(module) {
        Ok(w) => w,
        Err(e) => return compile_failed("wasm-emit", e),
    };
    let out: Shared<Vec<u8>> = Arc::default();
    let trap: Shared<Option<u32>> = Arc::default();
    let host = Host {
        out: Arc::clone(&out),
        input: Arc::new(Mutex::new(stdin.iter().copied().collect())),
        trap: Arc::clone(&trap),
    };
    let result = wasm_runtime::WasmRuntime::with_host(Box::new(host)).load_and_run(&wasm, "main", &[]);
    let kind = trap.lock().expect("trap").and_then(exception_kind::trap_kind_name);
    let (ending, exit) = match (kind, result) {
        (Some(k), _) => (Ending::Trapped(k.to_string()), Exit::None),
        (None, Ok(r)) => (Ending::Returned, r.first().map_or(Exit::None, |v| Exit::Code(*v as i32))),
        (None, Err(e)) => {
            // Drop the faulting address: the class of the failure is the fact.
            let text = e.to_string();
            let what = text.split(": offset").next().unwrap_or("").chars().take(80).collect();
            (Ending::Crash { stage: "wasm-run", what }, Exit::None)
        }
    };
    let stdout = out.lock().expect("out").clone();
    Observed { ending, stdout, exit, jit_compiled: None }
}

// ---------------------------------------------------------------------------
// JVM
// ---------------------------------------------------------------------------

/// The host class the emitted tape and I/O calls name (`lang_matrix`'s).
const BF_RUNTIME_JAVA: &str = "package env; public final class BFRuntime { \
public static byte[] __tape = new byte[30000]; \
public static void putchar(int c){ System.out.write(c & 0xFF); System.out.flush(); } \
public static int getchar(){ try { int b = System.in.read(); return b < 0 ? 0 : b; } catch (java.io.IOException e) { return 0; } } }";

/// A `java`/`javac` command without the variables that add banners or agents.
fn java_cmd(program: &str) -> Command {
    let mut c = Command::new(program);
    c.env_remove("JAVA_TOOL_OPTIONS").env_remove("_JAVA_OPTIONS").env_remove("JDK_JAVA_OPTIONS");
    c
}

/// `env/BFRuntime.class`, compiled once per process.
fn bf_runtime() -> Result<PathBuf, String> {
    static DIR: OnceLock<Result<tempfile::TempDir, String>> = OnceLock::new();
    let built = DIR.get_or_init(|| {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        std::fs::create_dir(dir.path().join("env")).map_err(|e| e.to_string())?;
        let src = dir.path().join("env/BFRuntime.java");
        std::fs::write(&src, BF_RUNTIME_JAVA).map_err(|e| e.to_string())?;
        let mut javac = java_cmd("javac");
        javac.arg("-d").arg(dir.path()).arg(&src);
        let p = probe(javac).map_err(|e| format!("javac: {e}"))?;
        (p.exit == Exit::Code(0)).then_some(dir).ok_or_else(|| "javac failed".to_string())
    });
    built.as_ref().map(|d| d.path().to_path_buf()).map_err(Clone::clone)
}

/// The launcher appended to the class: `System.exit((int) main())`, so the
/// process exit status is the program's own.
fn add_launcher(class: &mut jvm_class_file::JvmClassFile) -> Option<()> {
    use jvm_class_file::{
        JvmCodeAttribute, JvmConstantPoolEntry as E, JvmMethodAttribute, JvmMethodInfo, ACC_PUBLIC, ACC_STATIC,
    };
    let descriptor = class.methods.iter().find(|m| m.name == "main")?.descriptor.clone();
    let cp = &mut class.constant_pool;
    let mut add = |e: E| {
        cp.push(Some(e));
        (cp.len() - 1) as u16
    };
    let mut method = |owner: &str, name: &str, desc: &str| {
        let o = add(E::Utf8(owner.into()));
        let c = add(E::Class { name_index: o });
        let n = add(E::Utf8(name.into()));
        let d = add(E::Utf8(desc.into()));
        let nt = add(E::NameAndType { name_index: n, descriptor_index: d });
        add(E::Methodref { class_index: c, name_and_type_index: nt }).to_be_bytes()
    };
    let entry = method("Main", "main", &descriptor);
    let exit = method("java/lang/System", "exit", "(I)V");
    add(E::Utf8("([Ljava/lang/String;)V".into()));
    let mut code = vec![0xB8, entry[0], entry[1]];
    match descriptor.rsplit(')').next() {
        Some("J") => code.extend([0x88, 0xB8, exit[0], exit[1]]), // l2i; exit
        Some("I") => code.extend([0xB8, exit[0], exit[1]]),
        _ => {}
    }
    code.push(0xB1);
    class.methods.push(JvmMethodInfo {
        access_flags: ACC_PUBLIC | ACC_STATIC,
        name: "main".into(),
        descriptor: "([Ljava/lang/String;)V".into(),
        attributes: vec![JvmMethodAttribute::Code(JvmCodeAttribute {
            name: "Code".into(),
            max_stack: 2,
            max_locals: 1,
            code,
            nested_attributes: vec![],
        })],
    });
    Some(())
}

fn run_jvm(module: IIRModule, stdin: &[u8]) -> Observed {
    let mut class = match lang_aot::compile_iir_to_jvm_class(module, "Main") {
        Ok(c) => c,
        Err(e) => return compile_failed("jvm-emit", e),
    };
    if add_launcher(&mut class).is_none() {
        return Observed::failed(Ending::CompileError { stage: "jvm-emit", what: "no main method".into() });
    }
    let runtime = match bf_runtime() {
        Ok(d) => d,
        Err(m) => return crash("jvm-javac", m),
    };
    let dir = tempfile::tempdir().expect("jvm: temp dir");
    let bytes = iir_to_jvm_class_file::serialize_jvm_class_file(&class);
    std::fs::write(dir.path().join("Main.class"), bytes).expect("jvm: write class");
    let classpath = std::env::join_paths([dir.path(), runtime.as_path()]).expect("classpath");
    let mut java = java_cmd("java");
    java.arg("-XX:-UsePerfData").arg("-cp").arg(classpath).arg("Main");
    match run_proc(java, dir.path(), stdin) {
        Err(m) => crash("jvm-run", m),
        Ok(p) => {
            let trap = trap_after(&p.stderr, "java.lang.RuntimeException: ");
            from_proc("jvm-run", p, trap)
        }
    }
}

// ---------------------------------------------------------------------------
// CLR
// ---------------------------------------------------------------------------

fn run_clr(module: IIRModule, stdin: &[u8]) -> Observed {
    let il = match lang_aot::compile_iir_to_cil_text(module, "Main") {
        Ok(il) => il,
        Err(e) => return compile_failed("clr-emit", e),
    };
    let Some(ilasm) = clr_support::find_ilasm() else {
        return crash("clr-ilasm", "ilasm vanished");
    };
    let dir = tempfile::tempdir().expect("clr: temp dir");
    let il_path = dir.path().join("Main.il");
    std::fs::write(&il_path, il).expect("clr: write il");
    let dll = dir.path().join("Main.dll");
    let mut asm = Command::new(ilasm);
    asm.arg("-dll=false").arg("-exe").arg(format!("-output={}", dll.display())).arg(&il_path);
    match run_proc(asm, dir.path(), b"") {
        Err(m) => return crash("clr-ilasm", m),
        Ok(p) if p.exit != Exit::Code(0) || !dll.exists() => {
            return Observed::failed(Ending::CompileError { stage: "clr-ilasm", what: "ilasm rejected the module".into() })
        }
        Ok(_) => {}
    }
    std::fs::write(
        dir.path().join("Main.runtimeconfig.json"),
        r#"{ "runtimeOptions": { "tfm": "net9.0", "framework": { "name": "Microsoft.NETCore.App", "version": "9.0.0" } } }"#,
    )
    .expect("clr: runtimeconfig");
    let mut dotnet = Command::new("dotnet");
    dotnet.arg(&dll).env("DOTNET_CLI_TELEMETRY_OPTOUT", "1").env("DOTNET_NOLOGO", "1");
    let p = match run_proc(dotnet, dir.path(), stdin) {
        Ok(p) => p,
        Err(m) => return crash("clr-run", m),
    };
    let trap = trap_after(&p.stderr, "System.Exception: ");
    // The emitted launcher exits 0 and reports `main`'s value on stderr.
    let marker = p
        .stderr
        .split_once("<<EXIT>>")
        .and_then(|(_, r)| r.split_once("<</EXIT>>"))
        .and_then(|(v, _)| v.trim().parse::<i32>().ok());
    let mut o = from_proc("clr-run", p, trap);
    if o.ending == Ending::Returned {
        o.exit = marker.map_or(Exit::None, Exit::Code);
    }
    o
}

// ---------------------------------------------------------------------------
// BEAM
// ---------------------------------------------------------------------------

fn run_beam(module: IIRModule, stdin: &[u8]) -> Observed {
    let name = "bfconf";
    let bytes = match lang_aot::compile_iir_to_beam(module, name) {
        Ok(b) => b,
        Err(e) => return compile_failed("beam-emit", e),
    };
    let dir = tempfile::tempdir().expect("beam: temp dir");
    std::fs::write(dir.path().join(format!("{name}.beam")), bytes).expect("beam: write");
    let mut erl = Command::new("erl");
    erl.current_dir(dir.path())
        .env("ERL_CRASH_DUMP_SECONDS", "0")
        .args(["-noshell", "-pa"])
        .arg(dir.path())
        // Brainfuck's I/O is bytes, including 128..255.
        .args(["-kernel", "standard_io_encoding", "latin1"])
        .arg("-eval")
        .arg(format!(
            "try {name}:main() of R -> halt(R) \
             catch error:K -> io:format(standard_error, \"<<T>>~w<</T>>~n\", [K]), halt(1) end."
        ));
    let p = match run_proc(erl, dir.path(), stdin) {
        Ok(p) => p,
        Err(m) => return crash("beam-run", m),
    };
    let reason = p
        .stderr
        .split_once("<<T>>")
        .and_then(|(_, r)| r.split_once("<</T>>"))
        .map(|(v, _)| v.trim().trim_matches('\'').to_string());
    let trap = reason.clone().filter(|r| exception_kind::is_trap_kind(r));
    let mut o = from_proc("beam-run", p, trap);
    if let (Ending::Crash { what, .. }, Some(r)) = (&mut o.ending, reason) {
        *what = r.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    }
    o
}

// ---------------------------------------------------------------------------
// VM and JIT
// ---------------------------------------------------------------------------

/// One input stream and one output stream: the two byte capabilities a VM is
/// granted (LANG83 A3).  Compiled handlers borrow the same grant, so the JIT
/// column needs no builtin of its own.
#[derive(Clone)]
struct Io {
    input: Shared<VecDeque<u8>>,
    out: Shared<Vec<u8>>,
}

impl Io {
    fn new(stdin: &[u8]) -> Io {
        Io { input: Arc::new(Mutex::new(stdin.iter().copied().collect())), out: Arc::default() }
    }
}

impl vm_core::ByteInput for Io {
    fn read_byte(&mut self) -> Result<Option<u8>, vm_core::HostError> {
        Ok(self.input.lock().expect("in").pop_front())
    }
}

impl vm_core::ByteOutput for Io {
    fn write_byte(&mut self, byte: u8) -> Result<(), vm_core::HostError> {
        self.out.lock().expect("out").push(byte);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), vm_core::HostError> {
        Ok(())
    }
}

fn vm_with(io: &Io) -> vm_core::core::VMCore {
    let mut vm = vm_core::core::VMCore::new();
    vm.set_byte_input(io.clone());
    vm.set_byte_output(io.clone());
    vm
}

fn from_vm(
    stage: &'static str,
    result: Result<Option<vm_core::value::Value>, String>,
    trap: Option<String>,
    io: &Io,
) -> Observed {
    let (ending, exit) = match (trap, result) {
        (Some(k), _) => (Ending::Trapped(k), Exit::None),
        (None, Ok(v)) => (Ending::Returned, v.and_then(|v| v.as_i64()).map_or(Exit::None, |n| Exit::Code(n as i32))),
        (None, Err(e)) => (Ending::Crash { stage, what: e.chars().take(80).collect() }, Exit::None),
    };
    Observed { ending, stdout: io.out.lock().expect("out").clone(), exit, jit_compiled: None }
}

/// Split a VM error into a trap kind (if it is one) and a description.
fn vm_error(e: vm_core::errors::VMError) -> (Option<String>, String) {
    match e {
        vm_core::errors::VMError::Trap { kind } => (Some(kind.to_string()), String::new()),
        other => (None, format!("{other:?}")),
    }
}

fn run_vm(mut module: IIRModule, stdin: &[u8]) -> Observed {
    let entry = module.entry_point.clone().unwrap_or_else(|| "main".to_string());
    let io = Io::new(stdin);
    match vm_with(&io).execute(&mut module, &entry, &[]) {
        Ok(v) => from_vm("vm-run", Ok(v), None, &io),
        Err(e) => {
            let (trap, text) = vm_error(e);
            from_vm("vm-run", Err(text), trap, &io)
        }
    }
}

/// The JIT column: compile everything, run through `JITCore::execute`, and
/// record from `exec_count` whether `main`'s compiled code actually ran
/// (`nib_conformance`'s honesty rule, #21482 and #22950).
fn run_jit(mut module: IIRModule, stdin: &[u8]) -> Observed {
    use jit_core::core::JITCore;
    use jit_core::GenericCirJit;
    let entry = module.entry_point.clone().unwrap_or_else(|| "main".to_string());
    let io = Io::new(stdin);
    let mut vm = vm_with(&io);
    let backend = GenericCirJit::new();
    let mut jit = JITCore::new(&mut vm, Box::new(backend));
    let names: Vec<String> = module.functions.iter().map(|f| f.name.clone()).collect();
    for name in &names {
        // `Ok(false)` means "stays interpreted"; `exec_count` shows it below.
        let _ = jit.compile(&mut vm, &module, name);
    }
    let result = jit.execute(&mut vm, &mut module, &entry, &[]);
    let compiled = jit
        .cache_stats()
        .get(&entry)
        .and_then(|m| m.get("exec_count"))
        .and_then(|c| c.parse::<u64>().ok())
        .unwrap_or(0)
        > 0;
    let mut o = match result {
        Ok(v) => from_vm("jit-run", Ok(v), None, &io),
        Err(e) => {
            let (trap, text) = vm_error(e);
            from_vm("jit-run", Err(text), trap, &io)
        }
    };
    o.jit_compiled = Some(compiled);
    o
}

// ---------------------------------------------------------------------------
// Dispatch
// ---------------------------------------------------------------------------

/// Run `module` on `engine`.  Every stage runs on its own thread, so a panic is
/// a `crash` and a hang is a timeout, never a stalled or aborted harness.
pub fn run(engine: Engine, module: IIRModule, stdin: &[u8]) -> Observed {
    let stdin = stdin.to_vec();
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().stack_size(64 << 20).spawn(move || {
        let body = move || match engine {
            Engine::Vm => run_vm(module, &stdin),
            Engine::Jit => run_jit(module, &stdin),
            Engine::Wasm => run_wasm(module, &stdin),
            Engine::Jvm => run_jvm(module, &stdin),
            Engine::Clr => run_clr(module, &stdin),
            Engine::Beam => run_beam(module, &stdin),
            Engine::Llvm => run_llvm(module, &stdin),
            Engine::Native => run_native(module, &stdin),
        };
        let _ = tx.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)));
    });
    if let Err(e) = spawned {
        return crash("harness", format!("cannot start a thread: {e}"));
    }
    match rx.recv_timeout(TIMEOUT * 2) {
        Ok(Ok(o)) => o,
        Ok(Err(_)) => crash("harness", "panic"),
        Err(_) => crash("harness", "timeout"),
    }
}
