# safex-lang

The source front end of **SafeX**, a readable pattern language
(`code/specs/SAFEX20-safex-pattern-language.md`).

SafeX patterns are written in words, say where they apply, and are refused at
compile time when the same text can be read two ways. Matching is done by
`safex-vm`, which does not backtrack.

## Where it sits

```text
safex-lang          this crate: source -> checked pattern, explain
  |-- parser        shared grammar-driven parser
  |-- lexer         shared grammar-driven lexer
  |-- grammar-tools the grammar file format
  `-- safex-vm      pattern IR, validators, ambiguity check, matching
```

Nothing below depends on this crate (`tests/layering.rs`). It does no host
I/O and needs no capabilities.

## Use

```rust
use safex_lang::{compile, explain, Options, Parameters};

let source = "\
pattern pair:
    anywhere in the text
    capture key: letters
    \"=\"
    capture value: between 1 and 5 of digit
";
let options = Options::default();
let pattern = compile(source, None, &Parameters::new(), &options).unwrap();
assert_eq!(pattern.find_all("a=1, bb=22").unwrap().len(), 2);
assert_eq!(
    pattern.replace("a=1", "{value}:{key}").unwrap(),
    "1:a"
);
let words = explain(source, &Parameters::new(), &options).unwrap();
assert!(words.contains("captures: key"));
```

`cargo run -p safex-lang --example safex -- "$(cat p.safex)" 'some input'`
explains a pattern and runs it once.

Outside text enters a pattern only through a `parameter`, and is always
matched literally.

## What it cannot do yet

These parse and are explained, but compiling them returns `SFX-NYI-001`:
`the same text as`, `nested`, `the same NAME`, count comparisons, `a run of
the same character`, `all of`, `except` between things that are not both sets,
`trimmed`, `ignoring case (Unicode)`, `each line (Unicode line breaks)`,
`a line starting with`, and a capture inside `optionally wrapped in`. Modules
are a later milestone.

## Grouping and binding

- Parentheses group steps: `(digit, "x")`.
- A suffix (`as a whole word`, `, except`, `, repeated, separated by`) applies
  to everything before it in its step: `between 1 and 2 of "a" as a whole
  word` checks the word around the repetition. Parenthesize to bind tighter.
- `one of` takes every following comma-separated literal. Put it in
  parentheses if a literal step follows on the same line.
- The branches of an inline `either X or Y` cannot use the set operator `or`.

## Evidence

Tested, not proved. SAFEX21 §12 lists each claim's status; all are `not-live`
or modelled.

```sh
cargo test -p safex-lang
cargo +nightly fuzz run parse_source        # from code/packages/rust/safex-lang
```

The generated tables in `src/_tokens.rs` and `src/_grammar.rs` follow the
grammar files: `SAFEX_REGENERATE=1 cargo test -p safex-lang --test grammar`.
