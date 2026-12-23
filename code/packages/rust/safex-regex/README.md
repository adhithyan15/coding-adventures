# safex-regex: regex dialects as SafeX front ends

This crate reads a regex you already have and either compiles it to the SafeX
engine ([`safex-vm`](../safex-vm)), which never backtracks, or refuses it and
says why. Two dialects: a subset of Rust `regex` syntax, and a subset of
ECMAScript `u`-mode syntax.

The specification is [SAFEX21 §7](../../../specs/SAFEX21-pattern-vm.md).

## Where it sits

```text
safex-regex  (this crate: parse, allowlist, lower, explain)
     |
safex-vm     (IR, checks, Pike VM; no dependencies)
```

It depends only on `safex-vm`. `safex-vm` never depends on it.

## Compiling

```rust
use safex_regex::{compile, ApiMode, Options};

// Rust `regex` syntax, searching.
let re = compile(r"(?i)colou?r", &Options::rust()).unwrap();
assert_eq!(re.find("The Colour").unwrap().unwrap().span, 4..10);

// ECMAScript needs the u flag; the host says which call it uses.
let options = Options::ecmascript("u").api(ApiMode::FullMatch);
let re = compile(r"^\d{4}-\d{2}$", &options).unwrap();
assert!(re.is_match("2026-12").unwrap());
```

The match policy is the dialect's own, leftmost-first: `a|ab` finds `a`.

## Refusals

A pattern is accepted only if the engine can give it exactly the dialect's
meaning. Every refusal has a stable code and the byte range it is about, and
all of them are listed, not just the first. No message echoes the pattern.

```rust
use safex_regex::{compile, Code, Options};

let refused = compile(r"(?=.*\d)x(a)\1", &Options::rust()).unwrap_err();
let codes: Vec<Code> = refused.diagnostics.iter().map(|d| d.code).collect();
assert_eq!(codes, [Code::Lookahead, Code::Backreference]);
```

| Refused | Code | Why |
|---|---|---|
| Backreferences | `SFX-DIA-004` | Not linear in general |
| Lookahead, lookbehind | `005`, `006` | Not on this version's list |
| Atomic groups, possessive quantifiers | `007`, `008` | They steer a backtracking search |
| Recursion, conditionals | `010`, `011` | Grammars, or two branches |
| Lazy quantifiers (unless `{n}?`) | `012` | The engine has no lazy repetition |
| Captures inside `*`, `+`, `{2,}` | `013` | The engine records no rounds. `CaptureMode::Discard` accepts them |
| ECMAScript repetition over a possibly empty item | `014` | V8 discards empty rounds |
| Verbose (`x`) and swap-greed (`U`) flags | `009` | Not supported |

## `explain`

```rust
use safex_regex::{explain, Exposure, Options};

let report = explain(r"^(\w+\s?)*$", &Options::rust());
assert!(matches!(report.backtracking, Exposure::Exponential { .. }));
println!("{report}");
```

It reports, without running the regex on any host engine:

- the refusals;
- whether a **backtracking** engine could take exponential or polynomial time
  on it. This fails closed: "no blow-up found" is said only when the whole
  structure was analysed; a refused part or a budget gives "not analysed".
  It is still a structural check, not a safety verdict. A finding that shows
  only in the model of a large count says "possible", with no degree. "No
  blow-up" is about growth and a small fixed number of ways: a host engine can
  still be slow by a constant factor on a long text;
- whether two parts can read the same text (SafeX's ambiguity check);
- a text on which leftmost-longest, SafeX's rule, finds something else;
- a SafeX source rendering, where one exists (not compiled here);
- anchor and dialect pitfalls.

## Things to know

- Offsets are UTF-8 byte offsets, and inputs are Unicode scalar strings.
  JavaScript counts UTF-16 units; convert at the boundary.
- `find_all` is refused for an ECMAScript pattern that can match the empty
  string, because `matchAll` iterates differently. `split` and `replace` are
  not offered; those on `checked()` follow the engine's rules.
- Non-ASCII characters that have a case are refused under `i`.
- Classes and case folding are **Unicode 16.0** (`UNICODE_VERSION`; tables
  from `regex-syntax` 0.8, Unicode License v3). A host engine on another
  version differs on the characters that version changed.
- The engine allows 65,536 set ranges in one pattern, which is about 85 uses
  of Unicode `\w`. Past that, `compile` refuses; `explain` still analyses.
- The SafeX rendering is not re-parsed by any test here.

## Status

Milestone M7. Every safety and fidelity claim is `not-live` in the sense of
SAFEX21 §12: there are tests and fuzz targets, not proofs.

## Weaknesses and evidence

| CWE | How it is excluded | Tests here |
|---|---|---|
| 1333 (ReDoS) | Compiles only to the non-backtracking VM | `tests/redos.rs`, `redos_families.rs`: classic attack patterns, steps within `P x (N + 1)`; local Node property test |
| 185, 186 (incorrect or over-strict regex) | Allowlist with exact meaning; refusals are typed | `tests/properties.rs`, `negative_controls.rs`, `unicode_tables.rs`, local Node and PCRE2 differentials |
| 400, 770 (resource use) | Budgets on source, depth, nodes, class ranges, counts | `tests/hostile.rs` under a counting allocator, 32 MiB |
| 674 (recursion) | Explicit stacks; no recursion over the pattern | `tests/hostile.rs` on a 64 KiB stack |
| 20 (input validation) | UTF-8, flags and syntax checked; nothing echoed | `tests/constructs.rs`, `tests/fuzz_targets.rs` |

## Testing

```sh
cargo test -p safex-regex
# Local differentials against real engines (node, pcre2test):
cargo test -p safex-regex --test node_differential -- --ignored --nocapture
cargo test -p safex-regex --test pcre2_differential -- --ignored --nocapture
# What Node is slow on must not be called clean (a few minutes):
cargo test --release -p safex-regex --test redos_node -- --ignored --nocapture
# Ten-minute fuzz campaigns (the bounded ones run with `cargo test`):
cargo test --release -p safex-regex --test fuzz_targets -- --ignored --nocapture
```
