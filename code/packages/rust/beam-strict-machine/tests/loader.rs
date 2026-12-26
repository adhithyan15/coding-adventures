//! One artifact rejected per load check (LANG110 SM23), and no panic on any
//! damaged input (SM06).

mod common;

use beam_strict_machine::{load, load_with_limits, LoadCode, LoadError, LoadLimit, LoadLimits};
use common::*;

fn ret(m: &mut Beam) {
    m.op(MOVE, &[i(1), x(0)]);
    m.op(RETURN, &[]);
}

#[track_caller]
fn refuses(code: LoadCode, body: impl FnOnce(&mut Beam)) {
    assert_eq!(rejected(&main0(body)), code);
}

#[test]
fn a_good_module_loads() {
    assert!(load(&main0(ret)).is_ok());
}

#[test]
fn container_damage() {
    let good = main0(ret);
    for (at, what) in [(0, "magic"), (7, "size"), (8, "form type")] {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert_eq!(rejected(&bad), LoadCode::Format, "{what}");
    }
    assert_eq!(rejected(&iff(&[])), LoadCode::ChunkSet);
    let twice = iff(&[("StrT", vec![]), ("StrT", vec![])]);
    assert_eq!(rejected(&twice), LoadCode::ChunkSet);
    assert_eq!(unmodelled(&iff(&[("FunT", vec![0; 4])])), "chunk FunT");
    let mut m = Beam::new();
    m.chunks.push(("ImpT", 0xffff_ffffu32.to_be_bytes().to_vec()));
    assert_eq!(rejected(&m.bytes()), LoadCode::Format, "a count the chunk cannot hold");
}

#[test]
fn chunks_we_do_not_act_on_must_be_as_we_write_them() {
    for (tag, data) in [("StrT", vec![1]), ("Attr", vec![131, 0]), ("CInf", vec![]), ("Meta", vec![131, 106])] {
        let mut m = Beam::new();
        m.function("main", 0);
        ret(&mut m);
        m.chunks.push((tag, data));
        assert!(unmodelled(&m.bytes()).contains(tag), "{tag}");
    }
}

#[test]
fn literal_tables() {
    let with = |payload: Vec<u8>| {
        let mut m = Beam::new();
        m.function("main", 0);
        ret(&mut m);
        m.chunks.push(("LitT", payload));
        m.bytes()
    };
    assert_eq!(unmodelled(&with(vec![0; 8])), "an uncompressed LitT");
    // One literal of one byte too few for its version and tag.
    assert_eq!(rejected(&with(litt(&[0, 0, 0, 1, 0, 0, 0, 9, 131, 106]))), LoadCode::Format);
    assert_eq!(unmodelled(&with(litt(&[0, 0, 0, 1, 0, 0, 0, 2, 131, 104]))), "literal term tag 104");
    let infinity = [0, 0, 0, 1, 0, 0, 0, 10, 131, 70, 0x7f, 0xf0, 0, 0, 0, 0, 0, 0];
    assert_eq!(rejected(&with(litt(&infinity))), LoadCode::Format);
}

#[test]
fn indices_must_be_in_their_tables() {
    refuses(LoadCode::Index, |m| m.op(MOVE, &[lit(0), x(0)]));
    refuses(LoadCode::Index, |m| m.op(CALL_EXT, &[u(1), u(3)]));
    refuses(LoadCode::Index, |m| {
        m.code.extend_from_slice(&[MOVE, 0xf2, 0x03]); // atom 15
    });
}

#[test]
fn a_literal_index_must_be_a_u_term() {
    // `x(0)`, and another literal header, where the index should be.
    for inner in [0x03, 0x47] {
        refuses(LoadCode::Instruction, |m| m.op(MOVE, &[Op(vec![0x47, inner, 0x00]), x(0)]));
    }
}

#[test]
fn unknown_things_are_unmodelled_not_skipped() {
    assert_eq!(unmodelled(&main0(|m| m.op(5, &[]))), "opcode 5");
    assert_eq!(unmodelled(&main0(|m| {
        m.import("lists", "reverse", 1);
        ret(m);
    })), "import lists:reverse/1");
    // Declaring an unmodelled function is fine; calling it is not.
    assert!(load(&main0(|m| {
        m.import("math", "sin", 1);
        ret(m);
    })).is_ok());
    assert_eq!(unmodelled(&main0(|m| {
        m.op(MOVE, &[i(1), x(0)]);
        m.ext("math", "sin", 1);
        m.op(RETURN, &[]);
    })), "call of math:sin/1");
    // A BIF called the wrong way.
    assert_eq!(unmodelled(&main0(|m| {
        m.op(MOVE, &[i(1), x(0)]);
        m.ext("erlang", "length", 1);
        m.op(RETURN, &[]);
    })), "call of erlang:length/1");
}

#[test]
fn labels() {
    refuses(LoadCode::Label, |m| m.op(JUMP, &[f(9)]));
    refuses(LoadCode::Label, |m| {
        m.op(LABEL, &[u(9)]);
        m.op(LABEL, &[u(9)]);
        ret(m);
    });
    refuses(LoadCode::Label, |m| {
        m.op(LABEL, &[u(5000)]);
        ret(m);
    });
    // Into another function.
    refuses(LoadCode::Label, |m| {
        m.op(JUMP, &[f(1003)]);
        m.function("g", 0);
        ret(m);
    });
    // Onto the func_info label.
    refuses(LoadCode::Label, |m| m.op(JUMP, &[f(1000)]));
    // Falling into the next function.
    refuses(LoadCode::Label, |m| {
        m.op(MOVE, &[i(1), x(0)]);
        m.function("g", 0);
        ret(m);
    });
    // Two trailing labels load, as they do on real `erl` (OTP 27).
    let two = main0(|m| {
        ret(m);
        m.op(LABEL, &[u(5)]);
        m.op(LABEL, &[u(6)]);
        m.function("g", 0);
        ret(m);
    });
    assert!(load(&two).is_ok());
    // An odd number, targeted or not, is what real `erl` refuses.
    refuses(LoadCode::Label, |m| {
        ret(m);
        m.op(LABEL, &[u(5)]);
        m.function("g", 0);
        ret(m);
    });
    refuses(LoadCode::Label, |m| {
        ret(m);
        m.op(JUMP, &[f(5)]);
        m.op(LABEL, &[u(5)]);
    });
    // Falling into int_code_end.
    refuses(LoadCode::Label, |m| m.op(MOVE, &[i(1), x(0)]));
}

#[test]
fn functions_and_arities() {
    refuses(LoadCode::Arity, |m| {
        m.op(MOVE, &[i(1), x(0)]);
        m.op(CALL, &[u(1), f(1001)]);
        m.op(RETURN, &[]);
    });
    refuses(LoadCode::Arity, |m| {
        let import = m.import("erlang", "++", 2);
        m.op(CALL_EXT, &[u(1), u(import)]);
    });
    refuses(LoadCode::Label, |m| m.op(CALL, &[u(0), f(1000)]));
    refuses(LoadCode::Function, |m| {
        ret(m);
        m.function("main", 0);
        ret(m);
    });
    let mut m = Beam::new();
    m.function("main", 0);
    ret(&mut m);
    m.exports[0][1] = 1;
    assert_eq!(rejected(&m.bytes()), LoadCode::Function, "an export with the wrong arity");
    let mut m = Beam::new();
    m.function("main", 0);
    ret(&mut m);
    m.functions = 2;
    assert_eq!(rejected(&m.bytes()), LoadCode::Function, "the function count");
    assert_eq!(rejected(&Beam::new().bytes()), LoadCode::Function, "no function");
}

#[test]
fn registers_must_be_written_before_they_are_read() {
    refuses(LoadCode::Register, |m| m.op(RETURN, &[]));
    refuses(LoadCode::Register, |m| {
        m.op(MOVE, &[x(1), x(0)]);
        m.op(RETURN, &[]);
    });
    // Written on one path only.
    refuses(LoadCode::Register, |m| {
        m.op(IS_NIL, &[f(5), nil()]);
        m.op(MOVE, &[i(1), x(0)]);
        m.op(LABEL, &[u(5)]);
        m.op(RETURN, &[]);
    });
    // A call keeps only x0.
    refuses(LoadCode::Register, |m| {
        m.op(MOVE, &[i(1), x(1)]);
        m.op(CALL, &[u(0), f(1001)]);
        m.op(MOVE, &[x(1), x(0)]);
        m.op(RETURN, &[]);
    });
    // Above the live count of a gc_bif.
    refuses(LoadCode::Register, |m| {
        m.op(MOVE, &[i(1), x(2)]);
        m.bif("+", 0, &[i(1), i(1)], x(0));
        m.op(MOVE, &[x(2), x(0)]);
        m.op(RETURN, &[]);
    });
    // A live count that names a dead register.
    refuses(LoadCode::Register, |m| {
        m.bif("+", 2, &[i(1), i(1)], x(0));
        m.op(RETURN, &[]);
    });
    refuses(LoadCode::Register, |m| m.op(MOVE, &[i(1), x(300)]));
}

#[test]
fn stack_frames() {
    refuses(LoadCode::Frame, |m| {
        m.op(ALLOCATE, &[u(1), u(0)]);
        m.op(MOVE, &[y(0), x(0)]);
    });
    refuses(LoadCode::Frame, |m| m.op(MOVE, &[i(1), y(0)]));
    refuses(LoadCode::Frame, |m| {
        m.op(ALLOCATE, &[u(1), u(0)]);
        m.op(MOVE, &[i(1), x(0)]);
        m.op(RETURN, &[]);
    });
    refuses(LoadCode::Frame, |m| {
        m.op(ALLOCATE, &[u(1), u(0)]);
        m.op(DEALLOCATE, &[u(2)]);
        ret(m);
    });
    refuses(LoadCode::Frame, |m| {
        m.op(ALLOCATE, &[u(1), u(0)]);
        m.op(ALLOCATE, &[u(1), u(0)]);
    });
    // An unwritten Y slot where the collector can run.
    refuses(LoadCode::Frame, |m| {
        m.op(ALLOCATE, &[u(1), u(0)]);
        m.op(TEST_HEAP, &[u(2), u(0)]);
    });
    // Two paths, two frames.
    refuses(LoadCode::Frame, |m| {
        m.op(IS_NIL, &[f(5), nil()]);
        m.op(ALLOCATE, &[u(0), u(0)]);
        m.op(LABEL, &[u(5)]);
        ret(m);
    });
    assert_eq!(unmodelled(&main0(|m| m.op(ALLOCATE, &[u(300), u(0)]))), "a frame of 256 or more slots");
}

#[test]
fn heap_must_be_reserved() {
    refuses(LoadCode::Heap, |m| {
        m.op(PUT_LIST, &[i(1), nil(), x(0)]);
        m.op(RETURN, &[]);
    });
    refuses(LoadCode::Heap, |m| {
        m.op(TEST_HEAP, &[u(2), u(0)]);
        m.op(PUT_LIST, &[i(1), nil(), x(0)]);
        m.op(PUT_LIST, &[i(1), x(0), x(0)]);
        m.op(RETURN, &[]);
    });
    // A collection point gives up the reservation.
    refuses(LoadCode::Heap, |m| {
        m.op(TEST_HEAP, &[u(2), u(0)]);
        m.bif("+", 0, &[i(1), i(1)], x(0));
        m.op(PUT_LIST, &[i(1), nil(), x(0)]);
        m.op(RETURN, &[]);
    });
}

#[test]
fn nothing_flows_past_error() {
    // The dead `move` of a dead register after `erlang:error/1` is fine.
    assert!(load(&main0(|m| {
        m.op(MOVE, &[nil(), x(0)]);
        m.ext("erlang", "error", 1);
        m.op(MOVE, &[x(9), x(0)]);
    })).is_ok());
}

#[test]
fn limits_are_typed() {
    let bytes = main0(ret);
    let small = LoadLimits { memory: 16, ..LoadLimits::DEFAULT };
    assert!(matches!(load_with_limits(&bytes, small), Err(LoadError::Limit { limit: LoadLimit::Memory, .. })));
    let slow = LoadLimits { work: 1, ..LoadLimits::DEFAULT };
    assert!(matches!(load_with_limits(&bytes, slow), Err(LoadError::Limit { limit: LoadLimit::Work, .. })));
}

/// SM06: every cut and every single-byte change gives a value, never a panic,
/// and whatever still loads runs to an outcome.
#[test]
fn damaged_input_never_panics() {
    let mut m = Beam::new();
    m.function("main", 0);
    let one = m.literal(&[107, 0, 2, 1, 2]);
    m.op(ALLOCATE, &[u(1), u(0)]);
    m.op(MOVE, &[one, y(0)]);
    m.op(CALL, &[u(0), f(1003)]);
    m.op(DEALLOCATE, &[u(1)]);
    m.op(RETURN, &[]);
    m.function("g", 0);
    m.op(MOVE, &[nil(), x(0)]);
    m.op(MOVE, &[i(1 << 40), x(1)]);
    m.op(TEST_HEAP, &[u(2), u(2)]);
    m.op(PUT_LIST, &[x(1), x(0), x(0)]);
    m.ext("erlang", "list_to_tuple", 1);
    m.op(GET_TUPLE_ELEMENT, &[x(0), u(0), x(0)]);
    m.op(RETURN, &[]);
    let good = m.bytes();
    assert!(load(&good).is_ok());
    deep_inputs_are_refused_not_overflowed();
    for cut in 0..good.len() {
        assert!(load(&good[..cut]).is_err(), "cut at {cut}");
    }
    for at in 0..good.len() {
        for value in [0, 1, 3, 7, 0x0b, 0x7f, 0x80, 0xf9, 0xff, good[at] ^ 1, good[at].wrapping_add(16)] {
            let mut bad = good.clone();
            bad[at] = value;
            if let Ok(module) = load(&bad) {
                let (mut input, mut out): (&[u8], Vec<u8>) = (b"", Vec::new());
                let host = beam_strict_machine::Host { stdin: &mut input, stdout: &mut out };
                module.run("main", &[], host, LIMITS);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Depth: no input may set how deep the loader recurses (SM06)
// ---------------------------------------------------------------------------

/// `0x47` is "extended operand 4", a literal, whose index follows. A chain of
/// them once recursed once per byte.
fn literal_header_chain(length: usize) -> Vec<u8> {
    main0(|m| m.op(MOVE, &[Op(vec![0x47; length]), x(0)]))
}

/// `[[[[ ... ]]]]`, `levels` deep, as the module's one literal.
fn nested_list_literal(levels: usize) -> Vec<u8> {
    let mut term = [108, 0, 0, 0, 1].repeat(levels);
    term.extend(std::iter::repeat_n(106, levels + 1));
    main0(|m| {
        let deep = m.literal(&term);
        m.op(MOVE, &[deep, x(0)]);
        m.op(RETURN, &[]);
    })
}

/// Load both on a stack far smaller than either depth. Run as a child process:
/// a stack overflow aborts the whole process, so only a parent can report it.
#[test]
#[ignore = "a child process of damaged_input_never_panics"]
fn loads_deep_inputs_on_a_small_stack() {
    let worker = std::thread::Builder::new().stack_size(256 << 10).spawn(|| {
        assert_eq!(rejected(&literal_header_chain(4 << 20)), LoadCode::Instruction);
        assert_eq!(unmodelled(&nested_list_literal(200_000)), "a deeply nested literal");
    });
    worker.expect("spawn").join().expect("the loader panicked");
}

fn deep_inputs_are_refused_not_overflowed() {
    let out = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args(["--exact", "loads_deep_inputs_on_a_small_stack", "--ignored"])
        .output()
        .expect("child");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}: {stdout}{}", out.status, String::from_utf8_lossy(&out.stderr));
    // The child must have run its test, or success would prove nothing.
    assert!(stdout.contains("1 passed"), "{stdout}");
}
