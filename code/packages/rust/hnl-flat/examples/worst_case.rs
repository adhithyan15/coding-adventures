//! Worst case at the limits: time, heap and peak resident memory.
//!
//! Run in release mode, one scenario per process (peak RSS is monotonic, so
//! a shared process would blame the biggest scenario for all of them):
//!
//! ```text
//! cargo run --release -p hnl-flat --example worst_case            # all scenarios
//! cargo run --release -p hnl-flat --example worst_case -- ceiling_max
//! ```
//!
//! "heap" is the peak number of live bytes requested from the allocator
//! *above the input buffer* while the operation ran (a counting global
//! allocator, so it is exact and does not depend on the OS). "RSS" is
//! `VmHWM` from `/proc/self/status` for the whole process, which also
//! includes the generated input, so it is an upper bound on the reader.
//!
//! The bar (ING00 section 9 / spec 3): at most about 2 s and 256 MB.
//!
//! With `--features hnl` the conversions of spec section 5 are measured too
//! (`convert_*` scenarios): the HNL value is built before the measurement, so
//! "input" is 0 and the heap column is what the conversion itself requests.

use hnl_flat::{identity, read, write, Limits};
use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: forwards every call to the system allocator unchanged; the
// counters are plain atomics.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let now = CURRENT.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(now, Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        CURRENT.fetch_sub(l.size(), Relaxed);
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if n >= l.size() {
            let now = CURRENT.fetch_add(n - l.size(), Relaxed) + (n - l.size());
            PEAK.fetch_max(now, Relaxed);
        } else {
            CURRENT.fetch_sub(l.size() - n, Relaxed);
        }
        System.realloc(p, l, n)
    }
}

#[global_allocator]
static A: Counting = Counting;

fn vm_hwm_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

/// Run `f`, print one table row.
fn measure<T>(scenario: &str, op: &str, input_len: usize, f: impl FnOnce() -> T) -> T {
    let base = CURRENT.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t = Instant::now();
    let r = f();
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let heap = PEAK.load(Relaxed).saturating_sub(base);
    println!(
        "| {scenario} | {op} | {:.1} MB | {ms:.0} ms | {:.1} MB | {:.0} MB |",
        input_len as f64 / 1e6,
        heap as f64 / 1e6,
        vm_hwm_kb() as f64 / 1e3
    );
    r
}

/// `f` flops, `c` chained BUF cells, symbols on the first `n` ids, `ib`
/// input bits and `ob` output bits in ports of width `pw` (the last port may
/// be narrower).
fn design(ib: usize, ob: usize, f: usize, c: usize, n: usize, pw: usize) -> Vec<u8> {
    let ports = |bits: usize| bits.div_ceil(pw).max(1);
    let (pi, po) = (ports(ib), ports(ob));
    let q0 = 2 + ib;
    let c0 = q0 + f;
    let t = c0 + c;
    let mut s = String::with_capacity(8 + f * 17 + c * 14 + n * 22 + ob * 8 + 4096);
    writeln!(s, "hnlf 1 worst {pi} {ib} {po} {ob} {f} {c} {n}").unwrap();
    let mut left = ib;
    for p in 0..pi {
        let w = left.min(pw);
        left -= w;
        writeln!(s, "i in{p} {w}").unwrap();
    }
    let mut left = ob;
    let mut next = 0usize;
    for p in 0..po {
        let w = left.min(pw);
        left -= w;
        write!(s, "o out{p} {w}").unwrap();
        for _ in 0..w {
            // outputs read ids spread over the whole space
            write!(s, " {}", next % t).unwrap();
            next += 7;
        }
        s.push('\n');
    }
    for k in 0..f {
        let d = if c > 0 { c0 + (k % c) } else { 0 };
        writeln!(s, "f DFF_R {d} 2 0").unwrap();
    }
    for j in 0..c {
        let src = if j == 0 { 2 + ib.min(1) } else { c0 + j - 1 };
        writeln!(s, "c BUF {src}").unwrap();
    }
    for i in 0..n {
        // reverse-ordered names: a bad case for naive sorts
        writeln!(s, "n {} s{:08} 0", q0 + i, n - i).unwrap();
    }
    s.push_str("end\n");
    s.into_bytes()
}

fn long_names(k: usize) -> Vec<u8> {
    let prefix = "p".repeat(250);
    let mut s = String::new();
    writeln!(s, "hnlf 1 names {k} {k} {k} {k} 0 0 0").unwrap();
    for i in 0..k {
        writeln!(s, "i {prefix}{i:06} 1").unwrap();
    }
    for i in 0..k {
        writeln!(s, "o {prefix}{:06} 1 0", 500_000 + i).unwrap();
    }
    s.push_str("end\n");
    s.into_bytes()
}

/// The reviewer's worst case for memory: `c` `BUF` cells, then `n` symbols
/// with short base-52 names (1 to 4 characters, no padding). Every cell is a
/// 1-element `Vec` and every name a few-byte `String`; the allocator rounds
/// each up to a 32-byte chunk, so the real footprint is far above the bytes
/// this harness counts.
fn many_cells_short_names(c: usize, n: usize) -> Vec<u8> {
    const DIGITS: &[u8; 52] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut s = String::with_capacity(c * 8 + n * 18 + 64);
    writeln!(s, "hnlf 1 t 0 0 0 0 0 {c} {n}").unwrap();
    for _ in 0..c {
        s.push_str("c BUF 0\n");
    }
    for k in 0..n {
        let mut x = k;
        let mut name = Vec::new();
        loop {
            name.push(DIGITS[x % 52]);
            x /= 52;
            if x == 0 {
                break;
            }
        }
        name.reverse();
        let name = std::str::from_utf8(&name).unwrap();
        writeln!(s, "n {} {name} 0", 2 + k).unwrap();
    }
    s.push_str("end\n");
    s.into_bytes()
}

/// `f` one-pin-data flops (`DFF`, D = constant 0, clock = the one input) and
/// `c` `BUF` cells, no symbols: the most flop and cell records per byte.
fn flops_and_cells(f: usize, c: usize) -> Vec<u8> {
    let mut s = String::with_capacity(f * 10 + c * 8 + 64);
    writeln!(s, "hnlf 1 t 1 1 0 0 {f} {c} 0").unwrap();
    s.push_str("i clk 1\n");
    for _ in 0..f {
        s.push_str("f DFF 0 2\n");
    }
    for _ in 0..c {
        s.push_str("c BUF 0\n");
    }
    s.push_str("end\n");
    s.into_bytes()
}

fn run_read_write(name: &str, bytes: Vec<u8>, limits: &Limits, do_write: bool) {
    let len = bytes.len();
    let net = measure(name, "read", len, || read(&bytes, limits).expect("valid"));
    if do_write {
        let out = measure(name, "write", len, || write(&net).expect("valid"));
        assert_eq!(out, bytes);
        measure(name, "identity", len, || identity(&out));
    }
}

fn run_error(name: &str, bytes: &[u8], limits: &Limits) {
    let r = measure(name, "read (rejects)", bytes.len(), || read(bytes, limits));
    assert!(r.is_err(), "{name} should be rejected");
}

/// The HNL side of the table: a netlist at the flatten limits, converted to
/// HNLF, written, and converted back. Built outside the measurement.
#[cfg(feature = "hnl")]
mod convert {
    use super::{measure, write};
    use gate_netlist_format::{Direction, Instance, Module, Net, NetSlice, Netlist, Port};
    use hnl_flat::{from_netlist, to_netlist};

    fn port(name: &str, dir: Direction, width: u32) -> Port {
        Port {
            name: name.to_string(),
            direction: dir,
            width,
        }
    }

    fn top(m: Module) -> Netlist {
        let mut nl = Netlist::new(&m.name);
        nl.modules.insert(m.name.clone(), m);
        nl
    }

    /// `flops` DFFs (D from the chain, clocked by `clk`) and `bufs` chained
    /// BUFs, every net and instance named with `name_len` bytes of padding.
    pub fn chain(flops: usize, bufs: usize, name_len: usize) -> Netlist {
        let pad = "x".repeat(name_len);
        let mut m = Module::new("top");
        m.ports = vec![
            port("clk", Direction::Input, 1),
            port("a", Direction::Input, 1),
            port("y", Direction::Output, 1),
        ];
        for i in 0..bufs {
            m.nets.push(Net {
                name: format!("{pad}n{i}"),
                width: 1,
            });
        }
        for i in 0..bufs {
            let src = if i == 0 {
                NetSlice::single("a", 0)
            } else {
                NetSlice::single(format!("{pad}n{}", i - 1), 0)
            };
            let mut g = Instance::new(format!("{pad}b{i}"), "BUF");
            g = g
                .connect("A", src)
                .connect("Y", NetSlice::single(format!("{pad}n{i}"), 0));
            m.instances.push(g);
        }
        for k in 0..flops {
            m.nets.push(Net {
                name: format!("{pad}q{k}"),
                width: 1,
            });
            let d = NetSlice::single(format!("{pad}n{}", k % bufs.max(1)), 0);
            let mut f = Instance::new(format!("{pad}f{k}"), "DFF");
            f = f
                .connect("D", d)
                .connect("CLK", NetSlice::single("clk", 0))
                .connect("Q", NetSlice::single(format!("{pad}q{k}"), 0));
            m.instances.push(f);
        }
        let last = NetSlice::single(format!("{pad}n{}", bufs - 1), 0);
        let mut o = Instance::new("out", "BUF");
        o = o.connect("A", last).connect("Y", NetSlice::single("y", 0));
        m.instances.push(o);
        top(m)
    }

    /// 244 input ports of 4096 bits plus one of 500 (999,924 input bits, just
    /// under the 1,000,000 flat-bit limit) and one buffer: the widest legal
    /// netlist.
    pub fn wide() -> Netlist {
        let mut m = Module::new("top");
        for p in 0..244 {
            m.ports
                .push(port(&format!("in{p}"), Direction::Input, 4096));
        }
        m.ports.push(port("a", Direction::Input, 500));
        m.ports.push(port("y", Direction::Output, 1));
        let mut g = Instance::new("g", "BUF");
        g = g
            .connect("A", NetSlice::single("a", 0))
            .connect("Y", NetSlice::single("y", 0));
        m.instances.push(g);
        top(m)
    }

    pub fn run(name: &str, nl: Netlist) {
        let flat = measure(name, "from_netlist", 0, || {
            from_netlist(&nl).expect("valid")
        });
        let bytes = measure(name, "write", 0, || write(&flat).expect("valid"));
        let back = measure(name, "to_netlist", bytes.len(), || {
            to_netlist(&flat).expect("valid")
        });
        drop(back);
    }
}

fn scenario(name: &str) {
    let d = Limits::default();
    let c = Limits::CEILING;
    match name {
        "default_max" => run_read_write(
            name,
            design(2, 1, 100_000, 100_000, 40_000, 65_536),
            &d,
            true,
        ),
        "default_bits" => run_read_write(name, design(65_536, 65_536, 0, 0, 0, 4_096), &d, true),
        "default_names" => run_read_write(name, long_names(1024), &d, true),
        "default_symbols" => {
            run_read_write(name, design(2, 1, 100_000, 0, 100_000, 65_536), &d, true)
        }
        "ceiling_max" => run_read_write(
            name,
            design(1 << 20, 1, 1 << 20, 2_000_000, 700_000, 65_536),
            &c,
            true,
        ),
        "ceiling_bits" => run_read_write(name, design(1 << 20, 1 << 20, 0, 0, 0, 65_536), &c, true),
        "ceiling_symbols" => run_read_write(
            name,
            design(2, 1, 600_000, 600_000, 1_200_000, 65_536),
            &c,
            true,
        ),
        "ceiling_cells_names" => {
            run_read_write(name, many_cells_short_names(1 << 22, 2_047_579), &c, true)
        }
        "ceiling_flops_cells" => run_read_write(name, flops_and_cells(1 << 20, 1 << 22), &c, true),
        "ceiling_names" => run_read_write(name, long_names(65_536), &c, true),
        "header_lies" => {
            for (label, hdr) in [
                ("huge counts, tiny file (ceiling)", "hnlf 1 t 65536 1048576 65536 1048576 1048576 4194304 5242880\nend\n"),
                ("4M cells, tiny file (ceiling)", "hnlf 1 t 0 0 0 0 0 4194304 0\nend\n"),
                ("10-digit counts", "hnlf 1 t 9999999999 9999999999 9999999999 9999999999 9999999999 9999999999 9999999999\nend\n"),
                ("PI > IB", "hnlf 1 t 5 1 0 0 0 0 0\nend\n"),
            ] {
                run_error(&format!("header lie: {label}"), hdr.as_bytes(), &c);
            }
            let big = vec![b'a'; 64 << 20];
            run_error("header lie: 64 MiB with no newline", &big, &c);
        }
        "over_max_bytes" => {
            let big = vec![b'a'; (64 << 20) + 1];
            run_error("header lie: 64 MiB + 1 (over max_bytes)", &big, &c);
        }
        #[cfg(feature = "hnl")]
        "convert_max" => convert::run(name, convert::chain(50_000, 49_990, 0)),
        #[cfg(feature = "hnl")]
        "convert_long_names" => convert::run(name, convert::chain(12_000, 12_000, 200)),
        #[cfg(feature = "hnl")]
        "convert_wide" => convert::run(name, convert::wide()),
        other => {
            eprintln!("unknown scenario {other}");
            std::process::exit(2);
        }
    }
}

#[cfg(feature = "hnl")]
const CONVERT: [&str; 3] = ["convert_max", "convert_long_names", "convert_wide"];
#[cfg(not(feature = "hnl"))]
const CONVERT: [&str; 0] = [];

const ALL: [&str; 12] = [
    "default_max",
    "default_bits",
    "default_names",
    "default_symbols",
    "ceiling_max",
    "ceiling_bits",
    "ceiling_symbols",
    "ceiling_names",
    "ceiling_cells_names",
    "ceiling_flops_cells",
    "header_lies",
    "over_max_bytes",
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(name) = args.first() {
        scenario(name);
        return;
    }
    println!("| scenario | op | input | time | heap (peak, above input) | RSS (process peak) |");
    println!("|---|---|---|---|---|---|");
    let exe = std::env::current_exe().expect("current_exe");
    for name in ALL.iter().chain(CONVERT.iter()) {
        let out = std::process::Command::new(&exe)
            .arg(name)
            .output()
            .expect("spawn");
        print!("{}", String::from_utf8_lossy(&out.stdout));
        if !out.status.success() {
            eprintln!("{name} failed: {}", String::from_utf8_lossy(&out.stderr));
        }
    }
}
