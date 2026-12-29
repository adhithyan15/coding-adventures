//! # Reading and writing Erlang terms, defensively
//!
//! Every value a NIF receives comes from code it does not control. The BEAM
//! guarantees each argument is *a* term, but nothing about which kind: an
//! instruction list may be an atom, an integer may be a bignum, a "list" may
//! be improper (`[1 | 2]`) or ten million cells long. The helpers here are
//! the only place the crate reads terms, and each one answers three
//! questions before any Rust library sees the value:
//!
//! | Question | Helper answer when it fails |
//! | --- | --- |
//! | Is it the right kind of term? | `Err(Badarg)`, which becomes `ArgumentError` in Elixir |
//! | Is it within the bounds this NIF accepts? | `Err(Badarg)` |
//! | Is a list proper and short enough to walk? | `Err(Badarg)`, before walking past the bound |
//!
//! A *well-shaped* value that a Rust library later refuses (a module with a
//! bad magic number, a frame with a bad CRC) is not a `Badarg`: the NIF
//! returns `{:error, reason}` for it, because that is data the caller can
//! reasonably hand over and wants explained.
//!
//! Writing is the easy direction: the helpers build atoms, integers,
//! binaries, tuples, lists and maps from Rust values the crate produced.

use std::ffi::{c_char, c_int, c_uint};
use std::ptr;

use erl_nif_bridge::{
    atom, binary_to_bytes, enif_get_atom, enif_get_list_cell, enif_get_list_length,
    enif_get_tuple, enif_make_new_binary, enif_make_tuple_from_array, get_i64, make_i64,
    make_list, make_map_from_pairs, ErlNifEnv, ERL_NIF_LATIN1, ERL_NIF_TERM,
};

/// The argument had the wrong shape or was out of bounds. The NIF entry
/// point turns this into `enif_make_badarg`, which raises `ArgumentError` in
/// the calling process: the process can rescue it, and the BEAM is unharmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Badarg;

pub type TermResult<T> = Result<T, Badarg>;

/// Longest atom name we read. Instruction and option names are short; a
/// 255-byte atom is the BEAM's own limit, so a bigger buffer is never needed.
const ATOM_BUFFER: usize = 256;

/// Read an atom's name as a `String`, or `Badarg` for any other term.
pub unsafe fn get_atom(env: ErlNifEnv, term: ERL_NIF_TERM) -> TermResult<String> {
    let mut buf = [0u8; ATOM_BUFFER];
    // Returns the number of bytes written *including* the NUL, or 0 when the
    // term is not an atom (or does not fit, which cannot happen at 256).
    let written = enif_get_atom(
        env,
        term,
        buf.as_mut_ptr() as *mut c_char,
        ATOM_BUFFER as c_uint,
        ERL_NIF_LATIN1,
    );
    if written <= 0 {
        return Err(Badarg);
    }
    let len = (written - 1) as usize;
    Ok(String::from_utf8_lossy(&buf[..len]).into_owned())
}

/// Read an integer in `min..=max`. Floats, bignums and other terms are
/// `Badarg`; so is an integer outside the range. The range is how a NIF says
/// "a u8", "a u16" or "a u32" without trusting the caller to know.
pub unsafe fn get_int_in(
    env: ErlNifEnv,
    term: ERL_NIF_TERM,
    min: i64,
    max: i64,
) -> TermResult<i64> {
    match get_i64(env, term) {
        Some(value) if value >= min && value <= max => Ok(value),
        _ => Err(Badarg),
    }
}

pub unsafe fn get_u8(env: ErlNifEnv, term: ERL_NIF_TERM) -> TermResult<u8> {
    get_int_in(env, term, 0, u8::MAX as i64).map(|v| v as u8)
}

pub unsafe fn get_u16(env: ErlNifEnv, term: ERL_NIF_TERM) -> TermResult<u16> {
    get_int_in(env, term, 0, u16::MAX as i64).map(|v| v as u16)
}

pub unsafe fn get_u32(env: ErlNifEnv, term: ERL_NIF_TERM) -> TermResult<u32> {
    get_int_in(env, term, 0, u32::MAX as i64).map(|v| v as u32)
}

pub unsafe fn get_i16(env: ErlNifEnv, term: ERL_NIF_TERM) -> TermResult<i16> {
    get_int_in(env, term, i16::MIN as i64, i16::MAX as i64).map(|v| v as i16)
}

pub unsafe fn get_i8(env: ErlNifEnv, term: ERL_NIF_TERM) -> TermResult<i8> {
    get_int_in(env, term, i8::MIN as i64, i8::MAX as i64).map(|v| v as i8)
}

/// Read `true`/`false`. Elixir booleans are the atoms `true` and `false`.
pub unsafe fn get_bool(env: ErlNifEnv, term: ERL_NIF_TERM) -> TermResult<bool> {
    match get_atom(env, term)?.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(Badarg),
    }
}

/// Borrow a binary's bytes, refusing one longer than `max_len`.
///
/// The slice points into the BEAM's binary and is valid for the duration of
/// this NIF call: the argument keeps the binary alive. Callers copy what they
/// need to keep.
pub unsafe fn get_binary<'a>(
    env: ErlNifEnv,
    term: ERL_NIF_TERM,
    max_len: usize,
) -> TermResult<&'a [u8]> {
    match binary_to_bytes(env, term) {
        Some(bytes) if bytes.len() <= max_len => Ok(bytes),
        _ => Err(Badarg),
    }
}

/// Borrow a tuple's elements, whatever its arity.
pub unsafe fn get_any_tuple<'a>(
    env: ErlNifEnv,
    term: ERL_NIF_TERM,
) -> TermResult<&'a [ERL_NIF_TERM]> {
    let mut arity: c_int = 0;
    let mut array: *const ERL_NIF_TERM = ptr::null();
    if enif_get_tuple(env, term, &mut arity, &mut array) == 0 || arity < 0 {
        return Err(Badarg);
    }
    if arity == 0 {
        return Ok(&[]);
    }
    Ok(std::slice::from_raw_parts(array, arity as usize))
}

/// Walk a proper list of at most `max_len` elements.
///
/// The walk stops as soon as it has seen `max_len + 1` cells, so a list of
/// ten million elements costs `max_len` steps, not ten million. The tail is
/// checked last: `[1, 2 | :x]` is refused, because an improper list is not
/// a list of instructions.
pub unsafe fn get_list(
    env: ErlNifEnv,
    term: ERL_NIF_TERM,
    max_len: usize,
) -> TermResult<Vec<ERL_NIF_TERM>> {
    let mut items = Vec::new();
    let mut rest = term;
    loop {
        let mut head: ERL_NIF_TERM = 0;
        let mut tail: ERL_NIF_TERM = 0;
        if enif_get_list_cell(env, rest, &mut head, &mut tail) == 0 {
            break;
        }
        if items.len() == max_len {
            return Err(Badarg);
        }
        items.push(head);
        rest = tail;
    }
    // `rest` is no longer a cons cell. It must be `[]`: the only list whose
    // length is 0. (`enif_get_list_length` fails for every non-list.)
    let mut len: c_uint = 0;
    if enif_get_list_length(env, rest, &mut len) == 0 || len != 0 {
        return Err(Badarg);
    }
    Ok(items)
}

// -- building terms -------------------------------------------------------------

pub unsafe fn make_atom(env: ErlNifEnv, name: &str) -> ERL_NIF_TERM {
    atom(env, name)
}

pub unsafe fn make_int(env: ErlNifEnv, value: i64) -> ERL_NIF_TERM {
    make_i64(env, value)
}

pub unsafe fn make_bool(env: ErlNifEnv, value: bool) -> ERL_NIF_TERM {
    atom(env, if value { "true" } else { "false" })
}

/// A fresh binary holding a copy of `bytes`.
pub unsafe fn make_binary(env: ErlNifEnv, bytes: &[u8]) -> ERL_NIF_TERM {
    let mut term: ERL_NIF_TERM = 0;
    let buf = enif_make_new_binary(env, bytes.len(), &mut term);
    if !buf.is_null() && !bytes.is_empty() {
        ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
    }
    term
}

pub unsafe fn make_tuple(env: ErlNifEnv, elements: &[ERL_NIF_TERM]) -> ERL_NIF_TERM {
    enif_make_tuple_from_array(env, elements.as_ptr(), elements.len() as c_uint)
}

pub unsafe fn make_list_of(env: ErlNifEnv, elements: &[ERL_NIF_TERM]) -> ERL_NIF_TERM {
    make_list(env, elements)
}

/// A map with atom keys, the shape every structured result takes.
pub unsafe fn make_atom_map(env: ErlNifEnv, pairs: &[(&str, ERL_NIF_TERM)]) -> ERL_NIF_TERM {
    let pairs: Vec<(ERL_NIF_TERM, ERL_NIF_TERM)> = pairs
        .iter()
        .map(|(key, value)| (atom(env, key), *value))
        .collect();
    make_map_from_pairs(env, &pairs)
}

pub unsafe fn ok(env: ErlNifEnv, value: ERL_NIF_TERM) -> ERL_NIF_TERM {
    make_tuple(env, &[atom(env, "ok"), value])
}

pub unsafe fn error(env: ErlNifEnv, reason: ERL_NIF_TERM) -> ERL_NIF_TERM {
    make_tuple(env, &[atom(env, "error"), reason])
}

/// `{tag, value}` with an atom tag: the usual shape of a tagged reason.
pub unsafe fn tagged(env: ErlNifEnv, tag: &str, value: ERL_NIF_TERM) -> ERL_NIF_TERM {
    make_tuple(env, &[atom(env, tag), value])
}

/// Read an optional key from a map of options. A missing key is `None`; a
/// non-map is `Badarg`.
pub unsafe fn map_option(
    env: ErlNifEnv,
    map: ERL_NIF_TERM,
    key: &str,
) -> TermResult<Option<ERL_NIF_TERM>> {
    if erl_nif_bridge::enif_is_map(env, map) == 0 {
        return Err(Badarg);
    }
    Ok(erl_nif_bridge::map_get(env, map, atom(env, key)))
}
