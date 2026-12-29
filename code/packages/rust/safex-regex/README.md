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
  on it (below);
- whether two parts can read the same text (SafeX's ambiguity check);
- a text on which leftmost-longest, SafeX's rule, finds something else;
- a SafeX source rendering, where one exists (not compiled here);
- anchor and dialect pitfalls.

## The backtracking analysis

The pattern is compiled, branch order and all, into the NFA a backtracking
engine walks, and that NFA is tested for **ambiguity**: how many paths can
read one text.

| Verdict | Criterion |
|---|---|
| exponential | two different paths from a state back to itself over one word |
| about `n^(d+1)` | a chain of `d` pairs of loops `p`, `q` with paths `p->p`, `p->q`, `q->q` over one word |
| rescan, `n^2` | an unanchored search links its retry to a loop that can still fail |
| possible | the counts as written are too large; with loops in their place it blows up |
| not analysed | a budget, a refused construct, or too large a constant factor |
| no blow-up found | none of the above, and the analysis ran to the end |

The method is that of Weber and Seidl (1991), as applied to regexes by
Weideman, van der Merwe, Berglund and Watson (CIAA 2016); see also Allauzen,
Mohri and Rastogi on testing ambiguity (DLT 2008).

**What the verdict is about.**

- **One search.** It does not cover repeating the search over a text
  (`find_all`, `find_iter`, `matchAll`, the `g` flag). `a(?:a*b)?` is linear
  for one search and quadratic for all matches: each match reads to the end
  looking for `b`, then keeps the one `a`. No analysis of iteration is made.
- **For the Rust dialect, another engine.** Rust's `regex` crate is linear.
  The verdict says what happens if the pattern moves to a backtracking engine:
  PCRE2, in UTF mode with or without UCP, or Perl.
- **For the Rust dialect, any of their readings of a class.** `\w`, `\W`,
  `\d`, `\D`, `\s`, `\S`, `\v` and `[[:name:]]` do not mean the same there:
  PCRE2 without UCP reads `\W` as holding `é`, with UCP it reads `\w` as
  holding `²`, and its `\v` is any vertical space. The analysis reads each such
  class as **the union of its readings** (Rust, PCRE2 ASCII, PCRE2 UCP and
  Perl), and a negated one as the union of the complements. A larger set can
  only add ways to read a text, so it cannot hide a blow-up. The price is
  false warnings, because one pattern may be read with two engines' meanings at
  once: in `^(?:\S+\s+)*$`, U+00A0 is taken for both `\S` and `\s`, which no
  single engine does. Matching is not widened. No test runs Perl: its sets are
  included from its documentation. The bounds hold for Unicode 16.0; an engine
  with a later version may add characters to them.
- **The ECMAScript dialect is not widened.** It is about ECMAScript engines,
  and under `u` and `iu` their `\d`, `\w`, `\s`, `\v` and `.` are exactly the
  sets used (checked against Node on every scalar value).

**Modelled:** alternation, greedy (and, for this question, lazy) repetition,
counts written out, each dialect's rule for a round that reads nothing, `^`
and `$` without `m` exactly, and every other assertion as able to pass. In the
Rust dialect the rule is PCRE2's: an empty round leaves `*`, `+` and `{m,}`,
but in `{m,n}` it goes on to the next copy, so `^(?:a|){0,30}b` has up to 2^30
paths.

**It is conservative.** The model counts every path and does not use the order
of the branches to stop at a success, so it can report growth a real engine
does not show: `(?:a|a*b)` is reported as a rescan, and V8 runs it in linear
time, because `a` succeeds before `a*b` is tried. A degree is that of a
backtracker that tries the paths; an engine's optimisations may do better. On
patterns shaped like those in published packages, up to 36% of the warnings
were for patterns not observed to be slow (an upper bound: a weak attack text
also looks like that).

A degree is "at least" when the budget ran out with pairs of loops untried.

**Not analysed:** more than 512 characters and classes once counts are written
out, a program over 32,768 nodes, over 4,000,000 steps of work, anything
refused (lookaround, backreferences and so on), or a constant factor over the
cap: more than 10,000 ways, or ways times length over 100,000 anchored and
2,000 for a search. *Length* counts every node an attempt walks, assertions
and empty groups too.

**What "no blow-up found" claims:** that this NFA model, under the dialect
semantics above, has no growing ambiguity in one search and a constant factor
under the caps above. Under the cap is not the same as small: an anchored
pattern may cost up to 100,000 steps for one character
(`(?:a(?:(?:|){13}^)?)*` costs about 16,000). At that rate a long text can
exceed PCRE2's default match limit (10,000,000), so a pattern called clean can
still fail there. It is not a safety verdict: a host engine may differ from the
model, and can be slow on a long text. The full statement is SAFEX21 §7.5.

## Limitations, and notes for the paper

Measured on 12,965 distinct patterns shaped like those in published packages,
read as Rust syntax:

- **Reading classes for every engine** turned 68 search verdicts (82 for a full
  match) from "no blow-up found" into a warning, 0.6%. Nearly all have a
  negated class holding `\s` next to `\s*`, as in `[^\s"]+\s*$`: the mixed
  reading of U+00A0 described above. Analysing each engine's reading on its own
  and taking the worst verdict would remove these; it is not done.
- **Following PCRE2 through counted copies** (`{m,n}` over parts that can match
  nothing) also costs precision. On the generator corpora, 426 "no blow-up
  found" verdicts became warnings or "not analysed", and 499 "exponential"
  became "possible". The cause is that the walk between two characters visits
  every one of up to `2^n` ways. In a counted copy both ways out of a round
  lead to the same place, so the walk could add up saturating path counts per
  node instead of following each way. That should keep the verdict sound; it is
  not implemented.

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

`has_start_skip()` says whether calls on a compiled regex may pass over the
positions where no match can begin (SAFEX21 §5.2): it does for a literal or a
list of words, and not for an anchored pattern or one that matches empty. It
changes the time a call takes, never its answer, its cost or its errors.

## Status

Milestone M7. In the words of SAFEX21 §12, the safety and fidelity claims are
`tested` and `fuzzed`, and agreement with a host dialect is `cross-checked`
against `regex` (and against PCRE2 and Node in `#[ignore]` tests run by hand),
on the inputs those tests name. None is proved, and a claim with no test named
below is `not-live`.

## Weaknesses and evidence

| CWE | How it is excluded | Tests here |
|---|---|---|
| 1333 (ReDoS) | Compiles only to the non-backtracking VM | `tests/redos.rs`, `redos_families.rs`: classic attack patterns, steps within `P x (N + 1)`; local Node and PCRE2 ReDoS property tests |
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
# What Node is slow on must not be called clean, and how often ordinary
# patterns are decided (a few minutes):
cargo test --release -p safex-regex --test redos_node -- --ignored --nocapture
# The same for the Rust dialect against PCRE2, interpreter and JIT (long):
cargo test --release -p safex-regex --test redos_pcre2 -- --ignored --nocapture
# Ten-minute fuzz campaigns (the bounded ones run with `cargo test`):
cargo test --release -p safex-regex --test fuzz_targets -- --ignored --nocapture
```

The result-byte budget also covers dialect group-number placeholders, including
`None` entries under `CaptureMode::Discard`. Conversion checks the conservative
peak of core and dialect results coexisting before reserving output. It can
therefore refuse a result whose final representation alone would fit, with a
typed `ResultBytes` error. Output reservations are fallible.

Class-item admission counts each written literal, range or shorthand once,
including Rust's initial literal hyphens and closing-bracket literal. Class
negation and the final closing delimiter consume no item allowance. Every
written item is admitted before its range is appended or shorthand expanded.

See [standalone qualification](QUALIFICATION.md) for the reviewed source,
completed checks and platform/oracle scope of this extraction.
