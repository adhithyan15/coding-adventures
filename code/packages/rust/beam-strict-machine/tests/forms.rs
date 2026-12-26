//! One case per instruction form and per modelled library call (LANG110 SM21).
//! The last test fails if a row of either table has no case (SM22).
//!
//! Expectations are written from the Erlang reference manual, not from running
//! the back end.

mod common;

use beam_strict_machine::{Fault, LimitKind, Outcome, Value, Use, FORMS, SHIMS};
use common::*;
use std::collections::BTreeSet;

struct Case {
    bytes: Vec<u8>,
    args: Vec<Value>,
    stdin: &'static [u8],
    want: Outcome,
    out: &'static [u8],
}

fn returns(v: i128) -> Outcome {
    Outcome::Returned(Value::Int(v))
}

fn atom(a: &str) -> Outcome {
    Outcome::Returned(Value::Atom(a.into()))
}

fn case(want: Outcome, body: impl FnOnce(&mut Beam)) -> Case {
    Case { bytes: main0(body), args: vec![], stdin: b"", want, out: b"" }
}

/// `x0 = name(args...)`, then return.
fn bif(want: Outcome, name: &str, args: &[i128]) -> Case {
    case(want, |m| {
        let args: Vec<Op> = args.iter().map(|&v| i(v)).collect();
        m.bif(name, 0, &args, x(0));
        m.op(RETURN, &[]);
    })
}

/// Return 1 if the test instruction falls through and 0 if it branches.
fn test(holds: bool, opcode: u8, operands: impl FnOnce(&mut Beam) -> Vec<Op>) -> Case {
    case(returns(holds.into()), |m| {
        let mut ops = vec![f(7)];
        ops.extend(operands(m));
        m.op(opcode, &ops);
        m.op(MOVE, &[i(1), x(0)]);
        m.op(RETURN, &[]);
        m.op(LABEL, &[u(7)]);
        m.op(MOVE, &[i(0), x(0)]);
        m.op(RETURN, &[]);
    })
}

/// Build the list of `items` in `x(into)`, with `x0..live-1` kept.
fn list(m: &mut Beam, items: &[i128], into: u32, live: u32) {
    m.op(TEST_HEAP, &[u(2 * items.len() as u32), u(live)]);
    m.op(MOVE, &[nil(), x(into)]);
    for &item in items.iter().rev() {
        m.op(PUT_LIST, &[i(item), x(into), x(into)]);
    }
}

/// `[1, 2 | 3]` in `x0`.
fn improper(m: &mut Beam) {
    m.op(TEST_HEAP, &[u(4), u(0)]);
    m.op(PUT_LIST, &[i(2), i(3), x(0)]);
    m.op(PUT_LIST, &[i(1), x(0), x(0)]);
}

fn text(m: &mut Beam, s: &str, into: u32, live: u32) {
    let items: Vec<i128> = s.bytes().map(i128::from).collect();
    list(m, &items, into, live);
}

/// Print the list in `x0` with `io:put_chars` and return.
fn print(m: &mut Beam) {
    m.ext("io", "put_chars", 1);
    m.op(RETURN, &[]);
}

fn printing(out: &'static [u8], body: impl FnOnce(&mut Beam)) -> Case {
    Case { out, ..case(atom("ok"), body) }
}

macro_rules! cases {
    ($($name:ident => $case:expr;)*) => {
        fn all() -> Vec<(&'static str, Case)> {
            vec![$((stringify!($name), $case)),*]
        }
        $(#[test]
        fn $name() {
            check(stringify!($name), $case);
        })*
    };
}

fn check(name: &str, c: Case) -> BTreeSet<String> {
    let (report, out) = run_with(&c.bytes, &c.args, c.stdin, LIMITS);
    assert_eq!(report.outcome, c.want, "{name}");
    assert_eq!(out, c.out, "{name}: stdout");
    report.executed
}

const MAX: i128 = i64::MAX as i128;
const MIN: i128 = i64::MIN as i128;

cases! {
    // -- instructions ------------------------------------------------------
    move_and_return => case(returns(-7), |m| {
        m.op(MOVE, &[i(-7), x(3)]);
        m.op(MOVE, &[x(3), x(0)]);
        m.op(RETURN, &[]);
    });
    wide_integer_operands_keep_their_sign => case(returns(MIN), |m| {
        m.op(MOVE, &[i(MIN), x(0)]);
        m.op(RETURN, &[]);
    });
    integers_above_i64_stay_exact => bif(returns(MAX + 1), "+", &[MAX, 1]);
    a_nine_byte_operand_is_read => case(returns(1 << 70), |m| {
        m.op(MOVE, &[i(1 << 70), x(0)]);
        m.op(RETURN, &[]);
    });
    call_saves_the_return_address => case(returns(42), |m| {
        m.op(ALLOCATE, &[u(1), u(0)]);
        m.op(MOVE, &[i(2), y(0)]);
        m.op(CALL, &[u(0), f(1003)]);
        m.bif("+", 1, &[x(0), y(0)], x(0));
        m.op(DEALLOCATE, &[u(1)]);
        m.op(RETURN, &[]);
        m.function("forty", 0);
        m.op(MOVE, &[i(40), x(0)]);
        m.op(RETURN, &[]);
    });
    jump_skips => case(returns(1), |m| {
        m.op(MOVE, &[i(1), x(0)]);
        m.op(JUMP, &[f(5)]);
        m.op(LABEL, &[u(6)]);
        m.op(MOVE, &[i(2), x(0)]);
        m.op(RETURN, &[]);
        m.op(LABEL, &[u(5)]);
        m.op(RETURN, &[]);
    });
    a_loop_counts_to_ten => case(returns(10), |m| {
        m.op(MOVE, &[i(0), x(0)]);
        m.op(LABEL, &[u(5)]);
        m.op(IS_LT, &[f(6), x(0), i(10)]);
        m.bif("+", 1, &[x(0), i(1)], x(0));
        m.op(JUMP, &[f(5)]);
        m.op(LABEL, &[u(6)]);
        m.op(RETURN, &[]);
    });
    is_lt_holds => test(true, IS_LT, |_| vec![i(-2), i(1)]);
    is_lt_is_strict => test(false, IS_LT, |_| vec![i(1), i(1)]);
    is_ge_holds_when_equal => test(true, IS_GE, |_| vec![i(1), i(1)]);
    is_ge_fails_below => test(false, IS_GE, |_| vec![i(0), i(1)]);
    is_eq_exact_holds => test(true, IS_EQ_EXACT, |m| vec![m.a("eof"), m.a("eof")]);
    is_eq_exact_is_typed => test(false, IS_EQ_EXACT, |m| {
        let one = m.literal(&[70, 0x3f, 0xf0, 0, 0, 0, 0, 0, 0]);
        vec![i(1), one]
    });
    signed_zeros_are_not_exactly_equal => test(false, IS_EQ_EXACT, |m| {
        let pos = m.literal(&[70, 0, 0, 0, 0, 0, 0, 0, 0]);
        let neg = m.literal(&[70, 0x80, 0, 0, 0, 0, 0, 0, 0]);
        vec![pos, neg]
    });
    is_ne_exact_holds => test(true, IS_NE_EXACT, |_| vec![i(1), nil()]);
    is_ne_exact_fails_when_equal => test(false, IS_NE_EXACT, |_| vec![nil(), nil()]);
    // 2^53 + 1 is above the float 2^53, which a rounded comparison misses.
    mixed_comparison_is_exact => test(true, IS_LT, |m| {
        let two53 = m.literal(&[70, 0x43, 0x40, 0, 0, 0, 0, 0, 0]);
        vec![two53, i((1 << 53) + 1)]
    });
    lists_compare_element_by_element => test(true, IS_LT, |m| {
        let ab = m.literal(&[107, 0, 2, b'a', b'b']);
        let b = m.literal(&[107, 0, 1, b'b']);
        vec![ab, b]
    });
    a_prefix_sorts_first => test(true, IS_LT, |m| {
        let a = m.literal(&[107, 0, 1, b'a']);
        let ab = m.literal(&[107, 0, 2, b'a', b'b']);
        vec![a, ab]
    });
    numbers_sort_before_atoms_and_lists => test(true, IS_LT, |m| vec![i(MAX), m.a("a")]);
    is_integer_holds => test(true, IS_INTEGER, |_| vec![i(3)]);
    is_integer_fails_for_an_atom => test(false, IS_INTEGER, |m| vec![m.a("error")]);
    is_nil_holds => test(true, IS_NIL, |_| vec![nil()]);
    is_nil_fails_for_zero => test(false, IS_NIL, |_| vec![i(0)]);
    nonempty_list_holds => test(true, IS_NONEMPTY_LIST, |m| vec![m.literal(&[107, 0, 1, 9])]);
    nil_is_not_a_nonempty_list => test(false, IS_NONEMPTY_LIST, |_| vec![nil()]);
    put_list_and_get_list => case(returns(12), |m| {
        m.op(MOVE, &[nil(), x(0)]);
        list(m, &[1, 2], 1, 1);
        for dead in 2..6 {
            m.op(MOVE, &[nil(), x(dead)]);
        }
        m.op(GET_LIST, &[x(1), x(2), x(3)]);
        m.op(GET_LIST, &[x(3), x(4), x(5)]);
        m.bif("*", 6, &[x(2), i(10)], x(0));
        m.bif("+", 6, &[x(0), x(4)], x(0));
        m.op(RETURN, &[]);
    });
    get_list_of_nil_faults => case(Outcome::Fault(Fault::BadTerm), |m| {
        m.op(MOVE, &[nil(), x(0)]);
        m.op(GET_LIST, &[x(0), x(1), x(2)]);
        m.op(RETURN, &[]);
    });
    y_registers_survive_a_library_call => Case { out: b"a", ..case(returns(5), |m| {
        m.op(ALLOCATE, &[u(1), u(0)]);
        m.op(MOVE, &[i(5), y(0)]);
        text(m, "a", 0, 0);
        m.ext("io", "put_chars", 1);
        m.op(MOVE, &[y(0), x(0)]);
        m.op(DEALLOCATE, &[u(1)]);
        m.op(RETURN, &[]);
    })};

    // -- arithmetic --------------------------------------------------------
    subtraction_keeps_order => bif(returns(-3), "-", &[4, 7]);
    multiplication_widens => bif(returns(MAX * MAX), "*", &[MAX, MAX]);
    beyond_128_bits_is_unmodelled => bif(
        Outcome::Unmodelled("an integer beyond 128 bits".into()), "*", &[i128::MAX, 2]);
    div_truncates_toward_zero => bif(returns(-3), "div", &[-7, 2]);
    rem_has_the_dividends_sign => bif(returns(-1), "rem", &[-7, 2]);
    div_by_zero_is_badarith => bif(Outcome::Fault(Fault::Badarith), "div", &[1, 0]);
    slash_gives_a_float => bif(Outcome::Returned(Value::Float(3.5)), "/", &[7, 2]);
    slash_by_zero_is_badarith => bif(Outcome::Fault(Fault::Badarith), "/", &[1, 0]);
    negation_leaves_i64 => bif(returns(-MIN), "-", &[MIN]);
    band_of_negatives => bif(returns(12), "band", &[-4, 15]);
    bor_and => bif(returns(7), "bor", &[5, 3]);
    bxor_and => bif(returns(6), "bxor", &[5, 3]);
    bnot_is_minus_x_minus_one => bif(returns(-6), "bnot", &[5]);
    bsl_does_not_wrap => bif(returns(1 << 64), "bsl", &[1, 64]);
    bsr_is_arithmetic => bif(returns(-1), "bsr", &[-1, 200]);
    bsr_by_a_negative_shifts_left => bif(returns(8), "bsr", &[1, -3]);
    float_of_an_integer => bif(Outcome::Returned(Value::Float(-2.0)), "float", &[-2]);
    trunc_toward_zero => case(returns(-2), |m| {
        let v = m.literal(&[70, 0xc0, 0x04, 0, 0, 0, 0, 0, 0]); // -2.5
        m.bif("trunc", 0, &[v], x(0));
        m.op(RETURN, &[]);
    });
    floor_rounds_down => case(returns(-3), |m| {
        let v = m.literal(&[70, 0xc0, 0x04, 0, 0, 0, 0, 0, 0]);
        m.bif("floor", 0, &[v], x(0));
        m.op(RETURN, &[]);
    });
    sqrt_of_four => case(Outcome::Returned(Value::Float(2.0)), |m| {
        m.op(MOVE, &[i(4), x(0)]);
        m.ext("math", "sqrt", 1);
        m.op(RETURN, &[]);
    });
    sqrt_of_a_negative_is_badarith => case(Outcome::Fault(Fault::Badarith), |m| {
        m.op(MOVE, &[i(-1), x(0)]);
        m.ext("math", "sqrt", 1);
        m.op(RETURN, &[]);
    });

    // -- where the model stops --------------------------------------------
    trim_of_a_carriage_return_is_unmodelled => case(
        Outcome::Unmodelled("string:trim of a carriage return".into()), |m| {
        text(m, "\r\na", 0, 0);
        let direction = m.a("leading");
        m.op(MOVE, &[direction, x(1)]);
        text(m, "\r", 2, 2);
        m.ext("string", "trim", 3);
        m.op(RETURN, &[]);
    });
    split_at_a_carriage_return_is_unmodelled => case(
        Outcome::Unmodelled("string:split at a carriage return".into()), |m| {
        text(m, "a\r\n", 0, 0);
        text(m, "\r", 1, 1);
        m.ext("string", "split", 2);
        m.op(RETURN, &[]);
    });
    // `lists:sublist/3` walks lazily, as OTP's source does.
    sublist_past_an_empty_list_ignores_the_length => case(Outcome::Returned(Value::Nil), |m| {
        m.op(MOVE, &[nil(), x(0)]);
        m.op(MOVE, &[i(2), x(1)]);
        m.op(MOVE, &[i(-1), x(2)]);
        m.ext("lists", "sublist", 3);
        m.op(RETURN, &[]);
    });
    sublist_stops_before_an_improper_tail => case(returns(2), |m| {
        improper(m);
        m.op(MOVE, &[i(1), x(1)]);
        m.op(MOVE, &[i(2), x(2)]);
        m.ext("lists", "sublist", 3);
        m.bif("length", 1, &[x(0)], x(0));
        m.op(RETURN, &[]);
    });
    sublist_into_an_improper_tail_is_an_error => case(Outcome::Fault(Fault::FunctionClause), |m| {
        improper(m);
        m.op(MOVE, &[i(1), x(1)]);
        m.op(MOVE, &[i(3), x(2)]);
        m.ext("lists", "sublist", 3);
        m.op(RETURN, &[]);
    });

    // -- errors, lists, strings --------------------------------------------
    error_raises_the_atom => case(Outcome::Raised("Trap.DivZero".into()), |m| {
        let kind = m.a("Trap.DivZero");
        m.op(MOVE, &[kind, x(0)]);
        m.ext("erlang", "error", 1);
        m.op(RETURN, &[]);
    });
    length_of_a_list => case(returns(3), |m| {
        list(m, &[1, 2, 3], 0, 0);
        m.bif("length", 1, &[x(0)], x(0));
        m.op(RETURN, &[]);
    });
    length_of_an_integer_is_badarg => bif(Outcome::Fault(Fault::Badarg), "length", &[3]);
    hd_of_a_list => case(returns(8), |m| {
        list(m, &[8, 9], 0, 0);
        m.bif("hd", 1, &[x(0)], x(0));
        m.op(RETURN, &[]);
    });
    append_joins => printing(b"abcd", |m| {
        text(m, "ab", 0, 0);
        text(m, "cd", 1, 1);
        m.ext("erlang", "++", 2);
        print(m);
    });
    sublist_stops_at_the_end => printing(b"bc", |m| {
        text(m, "abc", 0, 0);
        m.op(MOVE, &[i(2), x(1)]);
        m.op(MOVE, &[i(9), x(2)]);
        m.ext("lists", "sublist", 3);
        print(m);
    });
    sublist_from_zero_is_an_error => case(Outcome::Fault(Fault::FunctionClause), |m| {
        text(m, "abc", 0, 0);
        m.op(MOVE, &[i(0), x(1)]);
        m.op(MOVE, &[i(1), x(2)]);
        m.ext("lists", "sublist", 3);
        m.op(RETURN, &[]);
    });
    nth_counts_from_one => case(returns(i128::from(b'b')), |m| {
        text(m, "abc", 1, 0);
        m.op(MOVE, &[i(2), x(0)]);
        m.ext("lists", "nth", 2);
        m.op(RETURN, &[]);
    });
    nth_past_the_end_is_an_error => case(Outcome::Fault(Fault::FunctionClause), |m| {
        text(m, "abc", 1, 0);
        m.op(MOVE, &[i(4), x(0)]);
        m.ext("lists", "nth", 2);
        m.op(RETURN, &[]);
    });
    apply_calls_an_export_by_name => case(returns(30), |m| {
        list(m, &[10, 20], 2, 0);
        let (module, name) = (m.a("t"), m.a("add"));
        m.op(MOVE, &[module, x(0)]);
        m.op(MOVE, &[name, x(1)]);
        m.op(ALLOCATE, &[u(0), u(3)]);
        m.ext("erlang", "apply", 3);
        m.op(DEALLOCATE, &[u(0)]);
        m.op(RETURN, &[]);
        m.function("add", 2);
        m.bif("+", 2, &[x(0), x(1)], x(0));
        m.op(RETURN, &[]);
    });
    apply_of_a_missing_function_is_undef => case(Outcome::Fault(Fault::Undef), |m| {
        let (module, name) = (m.a("t"), m.a("missing"));
        m.op(MOVE, &[module, x(0)]);
        m.op(MOVE, &[name, x(1)]);
        m.op(MOVE, &[nil(), x(2)]);
        m.ext("erlang", "apply", 3);
        m.op(RETURN, &[]);
    });
    to_integer_parses_a_prefix => case(returns(-12), |m| {
        text(m, "-12x", 0, 0);
        m.ext("string", "to_integer", 1);
        m.op(GET_TUPLE_ELEMENT, &[x(0), u(0), x(0)]);
        m.op(RETURN, &[]);
    });
    to_integer_without_digits_is_an_error_tuple => case(atom("no_integer"), |m| {
        text(m, "+", 0, 0);
        m.ext("string", "to_integer", 1);
        m.op(GET_TUPLE_ELEMENT, &[x(0), u(1), x(0)]);
        m.op(RETURN, &[]);
    });
    list_to_integer_takes_the_whole_list => case(returns(-40), |m| {
        text(m, "-40", 0, 0);
        m.ext("erlang", "list_to_integer", 1);
        m.op(RETURN, &[]);
    });
    list_to_integer_of_junk_is_badarg => case(Outcome::Fault(Fault::Badarg), |m| {
        text(m, "4x", 0, 0);
        m.ext("erlang", "list_to_integer", 1);
        m.op(RETURN, &[]);
    });
    trim_leading => printing(b"12", |m| {
        text(m, "0012", 0, 0);
        let leading = m.a("leading");
        m.op(MOVE, &[leading, x(1)]);
        text(m, "0", 2, 2);
        m.ext("string", "trim", 3);
        print(m);
    });
    trim_trailing => printing(b"a\r", |m| {
        text(m, "a\r\n\n", 0, 0);
        let trailing = m.a("trailing");
        m.op(MOVE, &[trailing, x(1)]);
        text(m, "\n", 2, 2);
        m.ext("string", "trim", 3);
        print(m);
    });
    split_at_the_first_separator => printing(b"5.2", |m| {
        text(m, "1.5.2", 0, 0);
        text(m, ".", 1, 1);
        m.ext("string", "split", 2);
        m.op(GET_LIST, &[x(0), x(1), x(2)]);
        m.op(GET_LIST, &[x(2), x(0), x(3)]);
        print(m);
    });

    // -- process state, atomics, ets ---------------------------------------
    get_of_an_unset_key_is_undefined => case(atom("undefined"), |m| {
        let key = m.a("k");
        m.op(MOVE, &[key, x(0)]);
        m.bif("get", 1, &[x(0)], x(0));
        m.op(RETURN, &[]);
    });
    put_then_get => case(returns(9), |m| {
        let key = m.a("k");
        m.op(MOVE, &[key.clone(), x(0)]);
        m.op(MOVE, &[i(9), x(1)]);
        m.ext("erlang", "put", 2);
        m.op(MOVE, &[key, x(0)]);
        m.bif("get", 1, &[x(0)], x(0));
        m.op(RETURN, &[]);
    });
    atomics_hold_signed_words => case(returns(-4), |m| {
        atomics(m, 3);
        m.op(MOVE, &[y(0), x(0)]);
        m.op(MOVE, &[i(3), x(1)]);
        m.op(MOVE, &[i(-4), x(2)]);
        m.ext("atomics", "put", 3);
        m.op(MOVE, &[y(0), x(0)]);
        m.op(MOVE, &[i(3), x(1)]);
        m.ext("atomics", "get", 2);
        m.op(DEALLOCATE, &[u(1)]);
        m.op(RETURN, &[]);
    });
    atomics_index_past_the_end_is_badarg => case(Outcome::Fault(Fault::Badarg), |m| {
        atomics(m, 3);
        m.op(MOVE, &[y(0), x(0)]);
        m.op(MOVE, &[i(4), x(1)]);
        m.ext("atomics", "get", 2);
        m.op(DEALLOCATE, &[u(1)]);
        m.op(RETURN, &[]);
    });
    atomics_size_through_info_and_maps_get => case(returns(3), |m| {
        atomics(m, 3);
        m.op(MOVE, &[y(0), x(0)]);
        m.ext("atomics", "info", 1);
        m.op(MOVE, &[x(0), x(1)]);
        let size = m.a("size");
        m.op(MOVE, &[size, x(0)]);
        m.ext("maps", "get", 2);
        m.op(DEALLOCATE, &[u(1)]);
        m.op(RETURN, &[]);
    });
    ets_insert_then_lookup => case(returns(77), |m| {
        ets(m);
        object(m);
        m.ext("ets", "insert", 2);
        lookup(m, 5);
    });
    ets_lookup_of_a_missing_key_gives_the_default => case(returns(-1), |m| {
        ets(m);
        object(m);
        m.ext("ets", "insert", 2);
        lookup(m, 6);
    });

    // -- input and output --------------------------------------------------
    put_chars_writes_every_byte_as_latin1 => printing(b"\x00\n\x7f\xc8\xff", |m| {
        list(m, &[0, 10, 127, 200, 255], 0, 0);
        print(m);
    });
    put_chars_above_255_is_unmodelled => case(
        Outcome::Unmodelled("a code point above 255 on a latin1 device".into()), |m| {
        list(m, &[256], 0, 0);
        print(m);
    });
    format_w_prints_an_integer => printing(b"-5", |m| {
        text(m, "~w", 0, 0);
        list(m, &[-5], 1, 1);
        m.ext("io", "format", 2);
        m.op(RETURN, &[]);
    });
    format_w_n_ends_the_line => printing(b"6\n", |m| {
        text(m, "~w~n", 0, 0);
        list(m, &[6], 1, 1);
        m.ext("io", "format", 2);
        m.op(RETURN, &[]);
    });
    display_writes_a_line => Case { out: b"-3\n", ..case(atom("true"), |m| {
        m.op(MOVE, &[i(-3), x(0)]);
        m.bif("display", 1, &[x(0)], x(0));
        m.op(RETURN, &[]);
    })};
    get_line_keeps_the_newline => Case { stdin: b"\xc8x\nrest", ..printing(b"\xc8x\n", |m| {
        let empty = m.a("");
        m.op(MOVE, &[empty, x(0)]);
        m.ext("io", "get_line", 1);
        print(m);
    })};
    get_line_at_the_end_is_eof => case(atom("eof"), |m| {
        let empty = m.a("");
        m.op(MOVE, &[empty, x(0)]);
        m.ext("io", "get_line", 1);
        m.op(RETURN, &[]);
    });
    get_chars_reads_one_byte => Case { stdin: b"\xffz", ..printing(b"\xff", |m| {
        let empty = m.a("");
        m.op(MOVE, &[empty, x(0)]);
        m.op(MOVE, &[i(1), x(1)]);
        m.ext("io", "get_chars", 2);
        print(m);
    })};
}

fn atomics(m: &mut Beam, size: i128) {
    m.op(ALLOCATE, &[u(1), u(0)]);
    m.op(MOVE, &[nil(), y(0)]);
    m.op(MOVE, &[i(size), x(0)]);
    m.op(MOVE, &[nil(), x(1)]);
    m.ext("atomics", "new", 2);
    m.op(MOVE, &[x(0), y(0)]);
}

fn ets(m: &mut Beam) {
    m.op(ALLOCATE, &[u(1), u(0)]);
    m.op(MOVE, &[nil(), y(0)]);
    let name = m.a("farray");
    m.op(MOVE, &[name, x(0)]);
    m.op(MOVE, &[nil(), x(1)]);
    m.ext("ets", "new", 2);
    m.op(MOVE, &[x(0), y(0)]);
}

/// `x0 = Tab, x1 = {5, 77}`, the tuple made as the back end makes it.
fn object(m: &mut Beam) {
    list(m, &[5, 77], 0, 0);
    m.ext("erlang", "list_to_tuple", 1);
    m.op(MOVE, &[x(0), x(1)]);
    m.op(MOVE, &[y(0), x(0)]);
}

fn lookup(m: &mut Beam, key: i128) {
    m.op(MOVE, &[y(0), x(0)]);
    m.op(MOVE, &[i(key), x(1)]);
    m.op(MOVE, &[i(2), x(2)]);
    m.op(MOVE, &[i(-1), x(3)]);
    m.ext("ets", "lookup_element", 4);
    m.op(DEALLOCATE, &[u(1)]);
    m.op(RETURN, &[]);
}

/// SM22: the committed tables and the set of forms with cases are the same.
/// `func_info` and `int_code_end` are never executed: the checker rejects any
/// module in which control could reach them (see `loader.rs`).
#[test]
fn every_table_row_has_a_case() {
    let mut ran = BTreeSet::new();
    for (name, c) in all() {
        ran.extend(check(name, c));
    }
    let mut want: BTreeSet<String> = FORMS
        .iter()
        .map(|f| f.name.to_string())
        .filter(|n| n != "func_info" && n != "int_code_end")
        .collect();
    want.extend(SHIMS.iter().filter(|s| s.modelled).map(|s| format!("{}:{}/{}", s.module, s.name, s.arity)));
    assert_eq!(ran, want);
    assert!(SHIMS.iter().any(|s| s.used_as == Use::Bif));
}

#[test]
fn every_budget_ends_a_run() {
    let forever = main0(|m| {
        m.op(LABEL, &[u(5)]);
        m.op(JUMP, &[f(5)]);
    });
    let recurse = main0(|m| {
        m.op(CALL, &[u(0), f(1001)]);
        m.op(RETURN, &[]);
    });
    let grow = main0(|m| {
        m.op(MOVE, &[nil(), x(0)]);
        m.op(LABEL, &[u(5)]);
        m.op(TEST_HEAP, &[u(2), u(1)]);
        m.op(PUT_LIST, &[i(1), x(0), x(0)]);
        m.op(JUMP, &[f(5)]);
    });
    for (bytes, want) in [(forever, LimitKind::Steps), (recurse, LimitKind::Frames), (grow, LimitKind::Memory)] {
        let limits = beam_strict_machine::Limits { steps: 100_000, memory: 64 << 10, frames: 64 };
        assert_eq!(run_with(&bytes, &[], b"", limits).0.outcome, Outcome::Limit(want));
    }
}

#[test]
fn arguments_arrive_in_x_registers() {
    let mut m = Beam::new();
    m.function("main", 2);
    m.bif("-", 2, &[x(0), x(1)], x(0));
    m.op(RETURN, &[]);
    let bytes = m.bytes();
    let (report, _) = run_with(&bytes, &[Value::Int(10), Value::Int(3)], b"", LIMITS);
    assert_eq!(report.outcome, returns(7));
    assert_eq!(beam_strict_machine::load(&bytes).unwrap().export_arities("main"), [2]);
    assert_eq!(run(&bytes), Outcome::Fault(Fault::Undef), "main/0 does not exist");
}
