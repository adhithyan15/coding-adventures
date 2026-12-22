# safex-vm: the SafeX pattern VM

SafeX is a pattern language designed to be safe by construction. This crate is
its engine, separate from any syntax: a front end builds a tree (the pattern
IR), and the crate validates it, lowers it to a small program and runs it on a
Pike VM that never backtracks, under explicit budgets.

The specification is [SAFEX21](../../../specs/SAFEX21-pattern-vm.md).

## Status

**Milestone M1: the VM core.** Every safety claim is `not-live` until its
evidence passes (SAFEX21 §12). The crate has tests, not proofs. The cost
formula is **modelled**. Do not describe it as verified.

| In M1 | Not in M1 (rejected with `SFX-M1-001`) |
|---|---|
| Literals, sets, sequence, choice, greedy repetition | `ScanUpTo`, `Context`, equality nodes, `Nested`, `Intersect`, `Except`, `Param`, `Empty` |
| Named captures outside repetition | Captures in repetition, value modifiers |
| Text and line positions (CR LF, LF, CR) | Word boundaries, other line families |
| Exact case | Case folding |
| Leftmost-longest | Leftmost-first, lazy repetition |

There is also **no ambiguity checker** yet, no serialized IR and no parser.
An ambiguous pattern is accepted, `ambiguity_analysis()` says `NotAnalysed`,
and its captures follow branch order.

## Usage

```rust
use safex_vm::{CheckedPattern, Extent, Ir, Limits, TemplatePart};

// anywhere in the text: capture key: letters, "=", capture value: digits
let mut ir = Ir::new();
let letter = ir.set(&[('a', 'z')]);
let key = ir.repeat(letter, 1, None);
let key = ir.capture("key", key);
let equals = ir.literal("=");
let digit = ir.set(&[('0', '9')]);
let value = ir.repeat(digit, 1, None);
let value = ir.capture("value", value);
let root = ir.seq(&[key, equals, value]);
let pattern = ir.finish(root, Extent::Search);

let checked = CheckedPattern::compile(&pattern, Limits::default())?;
let found = checked.find("x: a=1")?.expect("a match");
assert_eq!(found.span, 3..6);
assert_eq!(found.captures, [Some(3..4), Some(5..6)]);

let flipped = checked.replace(
    "a=1 b=2",
    &[
        TemplatePart::Capture(vec!["value".into()]),
        TemplatePart::Literal("=".into()),
        TemplatePart::Capture(vec!["key".into()]),
    ],
)?;
assert_eq!(flipped, "1=a 2=b");
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Behaviour worth knowing

- **Extents.** `whole text` and `at start` permit `is_match` and `find`.
  `search` and `each line` also permit `find_all`, `split` and `replace`;
  other calls fail with `SFX-OP-001`.
- **Empty matches** advance by one scalar. An empty match touching the end of
  the previous match is skipped.
- **Each line.** Text ending in a break has a final empty line. `is_match`
  means some line matches.
- **Budgets** are in `Limits`, shared by the whole call, and never reset per
  start position or line. Running out is a typed error, never "no match".
- **Cost.** One search is modelled as at most `P × (N + 1)` steps. `find_all`,
  `split` and `replace` can be quadratic (for example `a|a*b` over `aaaa…`);
  `max_iteration_steps` bounds them.
- **Offsets** are UTF-8 byte ranges.

## How it fits

```text
 front end (not yet written)      this crate
 source --parse--> IR  ------>    validate -> lower -> check program -> run
```

## Testing

```sh
cargo test -p safex-vm
```

- `tests/support/oracle.rs`: an exhaustive matcher written separately from the
  VM.
- `tests/properties.rs`: 30,000 seeded random cases, and a negative control
  showing the comparison catches a wrong match rule.
- `tests/regex_crosscheck.rs`: yes/no agreement with the `regex` crate.
- `tests/meters.rs`, `tests/rejections.rs`: every budget and diagnostic.
