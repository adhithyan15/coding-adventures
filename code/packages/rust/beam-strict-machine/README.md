# beam-strict-machine

A strict, in-repo machine for the `.beam` files `iir-to-beam` ships
([LANG110](../../../specs/LANG110-iir-strict-machines.md), milestone M4,
[#23610](https://github.com/adhithyan15/coding-adventures/issues/23610)). It
reads the same bytes real `erl` gets, checks them, and interprets them, with no
Erlang installed.

```rust
use beam_strict_machine::{load, Host, Limits};

let module = load(&bytes)?;                      // nothing unchecked can run
let (mut stdin, mut stdout): (&[u8], Vec<u8>) = (b"", Vec::new());
let report = module.run(
    "main",
    &[],
    Host { stdin: &mut stdin, stdout: &mut stdout },
    Limits { steps: 1_000_000, memory: 64 << 20, frames: 10_000 },
);
```

## What it checks at load

Chunk set and table indices; labels defined once and branches staying in their
function; call and import arities; X registers written before they are read and
within each live count; Y slots written before any collection point; `allocate`
matched by `deallocate` on every path; list cells only on heap `test_heap`
reserved. `erl` itself checks little of this on load, but it does refuse a
function that ends in an odd number of labels, so this does too.

The library rows state OTP 27 behaviour (`PLATFORM_RELEASE`). The table and the
semantics notes are also pinned by content (`SHIM_TABLE_SHA256`), so a changed
row or sentence fails a test until it is reviewed against real OTP.

## What loading may cost

`load_with_limits` charges every table it builds, entry by entry, before
growing it, and reserves nothing from a count the file only claims
(`tests/memory.rs` measures this with a counting allocator). No input decides
how deep the loader recurses.

## What it runs

The 23 instruction forms in `FORMS` and the functions in `SHIMS`. Integers are
128-bit: anything Erlang would make a wider bignum is `Unmodelled`, never
wrapped. The standard device is latin1 (`erl -noshell` under `LANG=C`).

## Gaps (all `Unmodelled`)

- `erlang:float_to_list/2` (Erlang's shortest float digits) and `math:pow`,
  `sin`, `cos`, `log`, `exp`, `atan`, `tan`.
- A carriage return as the character of `string:trim` or `string:split` (CR LF
  is one grapheme cluster to OTP).
- `FunT`, `StrT` data, compressed (non-stored) or uncompressed `LitT`.
- `~w` of anything but one integer; `display` of anything but an integer.
- No disassembler or trace (LANG110 SM24), and no garbage collector: the memory
  limit bounds everything a run allocates.
- `get_list` and `get_tuple_element` are checked by value at run time; the
  loader does no type proof.
