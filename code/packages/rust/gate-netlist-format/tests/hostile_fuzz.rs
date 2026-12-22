//! Deterministic, seeded fuzzing of every untrusted-input surface:
//! `Netlist::from_json`, `validate()` and `flatten()`.
//!
//! The repository has no Rust property/fuzz engine yet (VER05/VER06 specs exist
//! for other languages), so this is a small self-contained mutational fuzzer
//! with a fixed seed: reruns are reproducible, and a failure prints the seed
//! and iteration so it can be replayed.
//!
//! Three strategies:
//!
//! 1. **Structured mutation** - parse a valid document into a `JsonValue`,
//!    apply 1-4 random edits (replace a number with a nasty one such as 0,
//!    65537 or 4294967295; swap a string for another name; drop, duplicate or
//!    null out a node), serialise and feed it in.
//! 2. **Raw byte mutation** - flip, insert, delete and splice bytes of the JSON
//!    text.
//! 3. **Generated valid netlists** - random hierarchical designs that are valid
//!    by construction; here the *properties* are asserted: `validate` is ok,
//!    `flatten` succeeds, the flat netlist validates, contains only built-in
//!    cells, flattening it again changes nothing, and JSON round-trips.
//!
//! For 1 and 2 the contract is: never panic, and either return a typed error or
//! a result; and whenever the input validates and flattens, the flat result
//! must validate too ("valid in => flat validates").
//!
//! Iterations default to 300 per strategy; set `HNL_FUZZ_ITERS=20000` for a
//! long soak.

use coding_adventures_bounded_json::{parse, serialize, JsonValue as Value};
use gate_netlist_format::{Direction, Instance, Module, Net, NetSlice, Netlist, Port};

fn iters() -> u64 {
    std::env::var("HNL_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300)
}

/// splitmix64: tiny, fast, good enough for fuzzing, fully deterministic.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
}

// ---------------------------------------------------------------- corpus

const ADDER: &str = r#"{
  "format":"HNL","version":"0.1.0","level":"generic","top":"adder2",
  "modules":{
    "full_adder":{
      "ports":[{"name":"a","dir":"input","width":1},{"name":"b","dir":"input","width":1},
               {"name":"cin","dir":"input","width":1},{"name":"sum","dir":"output","width":1},
               {"name":"cout","dir":"output","width":1}],
      "nets":[{"name":"axb","width":1},{"name":"ab","width":1},{"name":"axbc","width":1}],
      "instances":[
        {"name":"x1","type":"XOR2","connections":{"A":{"net":"a","bits":[0]},"B":{"net":"b","bits":[0]},"Y":{"net":"axb","bits":[0]}}},
        {"name":"x2","type":"XOR2","connections":{"A":{"net":"axb","bits":[0]},"B":{"net":"cin","bits":[0]},"Y":{"net":"sum","bits":[0]}}},
        {"name":"a1","type":"AND2","connections":{"A":{"net":"a","bits":[0]},"B":{"net":"b","bits":[0]},"Y":{"net":"ab","bits":[0]}}},
        {"name":"a2","type":"AND2","connections":{"A":{"net":"axb","bits":[0]},"B":{"net":"cin","bits":[0]},"Y":{"net":"axbc","bits":[0]}}},
        {"name":"o1","type":"OR2","connections":{"A":{"net":"ab","bits":[0]},"B":{"net":"axbc","bits":[0]},"Y":{"net":"cout","bits":[0]}}}]},
    "adder2":{
      "ports":[{"name":"a","dir":"input","width":2},{"name":"b","dir":"input","width":2},
               {"name":"sum","dir":"output","width":2},{"name":"cout","dir":"output","width":1}],
      "nets":[{"name":"c0","width":1},{"name":"zero","width":1}],
      "instances":[
        {"name":"k0","type":"CONST_0","connections":{"Y":{"net":"zero","bits":[0]}}},
        {"name":"u_fa0","type":"full_adder","connections":{"a":{"net":"a","bits":[0]},"b":{"net":"b","bits":[0]},"cin":{"net":"zero","bits":[0]},"sum":{"net":"sum","bits":[0]},"cout":{"net":"c0","bits":[0]}}},
        {"name":"u_fa1","type":"full_adder","connections":{"a":{"net":"a","bits":[1]},"b":{"net":"b","bits":[1]},"cin":{"net":"c0","bits":[0]},"sum":{"net":"sum","bits":[1]},"cout":{"net":"cout","bits":[0]}}}]}}}"#;

const COUNTER: &str = r#"{
  "format":"HNL","version":"0.1.0","level":"generic","top":"cnt",
  "modules":{"cnt":{
    "ports":[{"name":"clk","dir":"input","width":1},{"name":"q","dir":"output","width":1}],
    "nets":[{"name":"d","width":1}],
    "instances":[
      {"name":"ff","type":"DFF","connections":{"D":{"net":"d","bits":[0]},"CLK":{"net":"clk","bits":[0]},"Q":{"net":"q","bits":[0]}}},
      {"name":"inv","type":"NOT","connections":{"A":{"net":"q","bits":[0]},"Y":{"net":"d","bits":[0]}},"parameters":{"note":"x","n":1}}]}}}"#;

const BUS: &str = r#"{
  "format":"HNL","version":"0.1.0","top":"top",
  "modules":{
    "swap":{"ports":[{"name":"d","dir":"input","width":2},{"name":"o","dir":"output","width":2}],"nets":[],
      "instances":[
        {"name":"b0","type":"BUF","connections":{"A":{"net":"d","bits":[1]},"Y":{"net":"o","bits":[0]}}},
        {"name":"b1","type":"BUF","connections":{"A":{"net":"d","bits":[0]},"Y":{"net":"o","bits":[1]}}}]},
    "mid":{"ports":[{"name":"x","dir":"input","width":2},{"name":"y","dir":"output","width":2}],"nets":[{"name":"t","width":2}],
      "instances":[
        {"name":"s1","type":"swap","connections":{"d":{"net":"x","bits":[0,1]},"o":{"net":"t","bits":[0,1]}}},
        {"name":"s2","type":"swap","connections":{"d":{"net":"t","bits":[0,1]},"o":{"net":"y","bits":[0,1]}}}]},
    "top":{"ports":[{"name":"p","dir":"input","width":2},{"name":"e","dir":"input","width":1},{"name":"q","dir":"output","width":2},{"name":"z","dir":"output","width":1}],"nets":[],
      "instances":[
        {"name":"m","type":"mid","connections":{"x":{"net":"p","bits":[0,1]},"y":{"net":"q","bits":[0,1]}}},
        {"name":"t1","type":"TBUF","connections":{"A":{"net":"p","bits":[0]},"OE":{"net":"e","bits":[0]},"Y":{"net":"z","bits":[0]}}},
        {"name":"t2","type":"TBUF","connections":{"A":{"net":"p","bits":[1]},"OE":{"net":"e","bits":[0]},"Y":{"net":"z","bits":[0]}}}]}}}"#;

const CORPUS: [&str; 3] = [ADDER, COUNTER, BUS];

// ---------------------------------------------------------------- driver

/// Everything an untrusted document may reach. Must never panic.
/// Returns how far the input got: 0 = rejected by `from_json`, 1 = parsed,
/// 2 = parsed and flattened.
fn exercise(text: &str) -> u8 {
    let Ok(nl) = Netlist::from_json(text) else {
        return 0;
    };
    let report = nl.validate();
    let flat = nl.flatten();
    if let Ok(flat) = &flat {
        // flatten output is itself a valid input to everything
        let fr = flat.validate();
        if report.ok() {
            assert!(
                fr.ok(),
                "valid input flattened to an invalid netlist: {:?}\ninput: {text}",
                fr.errors
            );
        }
        // idempotent
        assert_eq!(&flat.flatten().expect("re-flatten"), flat);
        // serialisable
        let back = Netlist::from_json(&flat.to_json().unwrap()).expect("round trip");
        assert_eq!(&back.flatten().unwrap(), flat);
    }
    let _ = nl.stats();
    if flat.is_ok() {
        2
    } else {
        1
    }
}

fn run_guarded(label: &str, seed: u64, i: u64, text: &str) -> u8 {
    let t = text.to_string();
    match std::panic::catch_unwind(move || exercise(&t)) {
        Ok(stage) => stage,
        Err(_) => panic!("{label}: panic with seed {seed:#x} at iteration {i}; input:\n{text}"),
    }
}

// ---------------------------------------------------------------- structured

const NASTY_NUMBERS: [u64; 10] = [
    0,
    1,
    2,
    3,
    255,
    65_535,
    65_536,
    65_537,
    4_294_967_295,
    u64::MAX,
];
const NAMES: [&str; 12] = [
    "",
    "a",
    "b",
    "adder2",
    "full_adder",
    "top",
    "mid",
    "swap",
    "BUF",
    "AND2",
    "x",
    "Q",
];

fn mutate_value(v: &mut Value, rng: &mut Rng, depth: u32) {
    // Descend with high probability so edits land anywhere in the tree.
    if depth < 12 && (depth == 0 || rng.chance(4, 5)) {
        match v {
            Value::Object(m) if !m.is_empty() => {
                let i = rng.below(m.len());
                mutate_value(&mut m[i].1, rng, depth + 1);
                return;
            }
            Value::Array(a) if !a.is_empty() => {
                let i = rng.below(a.len());
                mutate_value(&mut a[i], rng, depth + 1);
                return;
            }
            _ => {}
        }
    }
    // Mostly type-preserving edits, so mutants usually still deserialise and
    // reach validate/flatten; the rest are deliberately type-breaking.
    if rng.chance(7, 10) {
        match v {
            Value::Number(_) => {
                *v = Value::from(if rng.chance(3, 4) {
                    NASTY_NUMBERS[rng.below(5)]
                } else {
                    NASTY_NUMBERS[rng.below(NASTY_NUMBERS.len())]
                });
                return;
            }
            Value::String(_) => {
                *v = Value::from(NAMES[rng.below(NAMES.len())]);
                return;
            }
            _ => {}
        }
    }
    match rng.below(9) {
        0 => *v = Value::from(NASTY_NUMBERS[rng.below(NASTY_NUMBERS.len())]),
        1 => *v = Value::from(NAMES[rng.below(NAMES.len())]),
        2 => *v = Value::Null,
        3 => *v = Value::from("n".repeat(rng.below(600))),
        4 => *v = Value::from(-(rng.below(5) as i64) - 1),
        5 => {
            if let Value::Object(m) = v {
                if !m.is_empty() {
                    m.remove(rng.below(m.len()));
                }
            } else if let Value::Array(a) = v {
                if !a.is_empty() {
                    a.remove(rng.below(a.len()));
                }
            }
        }
        6 => {
            if let Value::Array(a) = v {
                if !a.is_empty() {
                    let x = a[rng.below(a.len())].clone();
                    a.push(x);
                }
            } else if let Value::Object(m) = v {
                let k = format!("extra{}", rng.below(4));
                let n = Value::from(NASTY_NUMBERS[rng.below(NASTY_NUMBERS.len())]);
                // replace on a repeated key, as a map would
                match m.iter_mut().find(|(name, _)| *name == k) {
                    Some(slot) => slot.1 = n,
                    None => m.push((k, n)),
                }
            }
        }
        7 => {
            if let Value::Array(a) = v {
                if a.len() > 1 {
                    let (i, j) = (rng.below(a.len()), rng.below(a.len()));
                    a.swap(i, j);
                }
            }
        }
        _ => *v = Value::Bool(rng.chance(1, 2)),
    }
}

#[test]
fn fuzz_structured_mutation() {
    let seed = 0x1234_5678_9ABC_DEF0u64;
    let mut rng = Rng(seed);
    let mut stages = [0u64; 3];
    for i in 0..iters() {
        let base = CORPUS[rng.below(CORPUS.len())];
        let mut v: Value = parse(base).unwrap();
        for _ in 0..1 + rng.below(2) {
            mutate_value(&mut v, &mut rng, 0);
        }
        stages[run_guarded("structured", seed, i, &serialize(&v).unwrap()) as usize] += 1;
    }
    // Guard against a vacuous fuzzer: most mutants must get past the parser,
    // and some must flatten, or the deeper code is never exercised.
    assert!(
        stages[1] + stages[2] > iters() / 5,
        "too few mutants parsed: {stages:?}"
    );
    assert!(stages[2] > 0, "no mutant flattened: {stages:?}");
}

// ---------------------------------------------------------------- raw bytes

#[test]
fn fuzz_raw_byte_mutation() {
    let seed = 0x00DD_BA11u64;
    let mut rng = Rng(seed);
    for i in 0..iters() {
        let mut bytes = CORPUS[rng.below(CORPUS.len())].as_bytes().to_vec();
        for _ in 0..1 + rng.below(6) {
            if bytes.is_empty() {
                break;
            }
            let p = rng.below(bytes.len());
            match rng.below(5) {
                0 => bytes[p] ^= 1 << rng.below(8),
                1 => bytes[p] = b"{}[]\":,0123456789-"[rng.below(18)],
                2 => {
                    bytes.remove(p);
                }
                3 => bytes.insert(p, rng.next() as u8),
                _ => {
                    // splice a chunk from elsewhere
                    let q = rng.below(bytes.len());
                    let chunk: Vec<u8> = bytes[q..bytes.len().min(q + 12)].to_vec();
                    bytes.splice(p..p, chunk);
                }
            }
        }
        // from_json takes &str: invalid UTF-8 is replaced, as a real caller
        // would have to do (or reject) before calling.
        run_guarded("raw", seed, i, &String::from_utf8_lossy(&bytes));
    }
}

// ---------------------------------------------------------------- generator

/// A random hierarchical netlist that is valid *by construction*: acyclic
/// (every gate input comes from an already-driven bit), every pin connected,
/// every width matching, every output bit driven exactly once.
fn generate(rng: &mut Rng) -> Netlist {
    let n_mods = 2 + rng.below(4);
    let mut nl = Netlist::new(format!("m{}", n_mods - 1));
    // (input width, output width) of each module built so far
    let mut shapes: Vec<(u32, u32)> = Vec::new();
    for k in 0..n_mods {
        let (wi, wo) = (1 + rng.below(4) as u32, 1 + rng.below(4) as u32);
        let mut m = Module::new(format!("m{k}"));
        m.ports.push(Port::new("a", Direction::Input, wi));
        m.ports.push(Port::new("y", Direction::Output, wo));
        let mut pool: Vec<(String, u32)> = (0..wi).map(|b| ("a".to_string(), b)).collect();
        let mut fresh = 0usize;
        for step in 0..2 + rng.below(8) {
            let pick =
                |rng: &mut Rng, pool: &Vec<(String, u32)>| pool[rng.below(pool.len())].clone();
            if k > 0 && rng.chance(1, 3) {
                // instantiate an earlier module
                let j = rng.below(k);
                let (cwi, cwo) = shapes[j];
                let ins: Vec<(String, u32)> = (0..cwi).map(|_| pick(rng, &pool)).collect();
                // a slice must name one net: route each bit through a BUF onto a bus
                let bus = format!("in{fresh}");
                let outn = format!("out{fresh}");
                fresh += 1;
                m.nets.push(Net::new(bus.clone(), cwi));
                m.nets.push(Net::new(outn.clone(), cwo));
                for (b, (n, nb)) in ins.iter().enumerate() {
                    m.instances.push(
                        Instance::new(format!("fe{step}_{b}"), "BUF")
                            .connect("A", NetSlice::single(n.clone(), *nb))
                            .connect("Y", NetSlice::single(bus.clone(), b as u32)),
                    );
                }
                m.instances.push(
                    Instance::new(format!("u{step}"), format!("m{j}"))
                        .connect(
                            "a",
                            NetSlice {
                                net: bus,
                                bits: (0..cwi).collect(),
                            },
                        )
                        .connect(
                            "y",
                            NetSlice {
                                net: outn.clone(),
                                bits: (0..cwo).collect(),
                            },
                        ),
                );
                pool.extend((0..cwo).map(|b| (outn.clone(), b)));
            } else {
                let ty = ["AND2", "OR2", "XOR2", "NOR2", "NOT", "BUF", "MUX2"][rng.below(7)];
                let net = format!("g{fresh}");
                fresh += 1;
                m.nets.push(Net::new(net.clone(), 1));
                let mut inst = Instance::new(format!("c{step}"), ty);
                let pins: &[&str] = match ty {
                    "NOT" | "BUF" => &["A"],
                    "MUX2" => &["A", "B", "S"],
                    _ => &["A", "B"],
                };
                for p in pins {
                    let (n, b) = pick(rng, &pool);
                    inst.connections.insert((*p).into(), NetSlice::single(n, b));
                }
                inst.connections
                    .insert("Y".into(), NetSlice::single(net.clone(), 0));
                m.instances.push(inst);
                pool.push((net, 0));
            }
        }
        for b in 0..wo {
            let (n, nb) = pool[rng.below(pool.len())].clone();
            m.instances.push(
                Instance::new(format!("drv{b}"), "BUF")
                    .connect("A", NetSlice::single(n, nb))
                    .connect("Y", NetSlice::single("y", b)),
            );
        }
        shapes.push((wi, wo));
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

#[test]
fn fuzz_generated_valid_netlists_keep_their_invariants() {
    let seed = 0xC0FF_EE00u64;
    let mut rng = Rng(seed);
    for i in 0..iters() / 3 + 1 {
        let nl = generate(&mut rng);
        let r = nl.validate();
        assert!(
            r.ok(),
            "seed {seed:#x} iter {i}: generator bug {:?}",
            r.errors
        );
        let flat = nl
            .flatten()
            .unwrap_or_else(|e| panic!("seed {seed:#x} iter {i}: {e}"));
        assert_eq!(flat.modules.len(), 1);
        let fr = flat.validate();
        assert!(fr.ok(), "seed {seed:#x} iter {i}: {:?}", fr.errors);
        let top = &flat.modules[&flat.top];
        assert!(
            top.instances
                .iter()
                .all(|i| !flat.modules.contains_key(&i.cell_type)),
            "user-module instance survived flatten"
        );
        assert_eq!(flat.flatten().unwrap(), flat, "flatten not idempotent");
        let back = Netlist::from_json(&nl.to_json().unwrap()).unwrap();
        assert_eq!(
            back.flatten().unwrap(),
            flat,
            "round trip changed the flatten result"
        );
    }
}

#[test]
fn corpus_documents_are_valid_and_flatten() {
    for (i, doc) in CORPUS.iter().enumerate() {
        let nl = Netlist::from_json(doc).unwrap_or_else(|e| panic!("corpus {i}: {e}"));
        let r = nl.validate();
        assert!(r.ok(), "corpus {i}: {:?}", r.errors);
        assert!(nl.flatten().unwrap().validate().ok(), "corpus {i}");
    }
}
