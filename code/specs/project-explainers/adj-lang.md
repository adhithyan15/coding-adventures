# Adj-Lang

Adj-Lang turns explicit rules and observations into a decision with a trail
that a separate command can replay. The reasoner runs locally from an
`.adj` file. The wider adjudication framework can use a model to propose
structured input, while this demonstration starts directly from the language.
[CLI and verifier](../../packages/rust/adj-lang-cli/) · [Framework overview](../ADJ-OVERVIEW.md)

## Try one decision

This [synthetic fixture](../data/adj-language-expansion/examples/eligibility.adj)
shows how a typed observation drives a threshold rule. Use it to inspect
the engine behavior.

```prolog
prior 0.10 for required_to_file
  source "IRS Pub 501 (2024)" trust authoritative

contributes 1000000 from gross_income >= 14600 to required_to_file
  source "IRS Pub 501 (2024), single filer under 65 filing threshold"
  trust authoritative

observe gross_income(money(18000, usd))

? required_to_file
```

Run from the repository root with the pinned Rust toolchain:

```sh
fixture=code/specs/data/adj-language-expansion/examples/eligibility.adj
cargo run --quiet --locked --manifest-path code/packages/rust/Cargo.toml \
  -p adj-lang-cli --bin adj-lang-cli -- "$fixture"
cargo run --quiet --locked --manifest-path code/packages/rust/Cargo.toml \
  -p adj-lang-cli --bin adj-verify -- "$fixture"
```

The reasoner returned a determinate result for `required_to_file`. Its
evidence trail includes the prior and a predicate step comparing the exact
observed value of 18,000 with the threshold of 14,600. The verifier rechecked
both steps and returned the following fields:

| Verifier output | Observed value |
|---|---|
| `verified` | `true` |
| `fully_verified` | `false` |
| `totals.rechecked` | 2 |
| `totals.quotes_verified` | 0 |

Try changing the observed amount to 14,000 in a temporary copy. Inspect the
predicate contribution and rerun the verifier for that input. The precise
numeric verdict depends on the remaining rules and priors.

## Small language reference

| Syntax | Role in this example |
|---|---|
| `prior … for …` | Declares the starting weight for a hypothesis. |
| `contributes … from … to …` | Applies a weighted contribution when an observed comparison succeeds. |
| `observe name(value)` | Supplies an observation. The example uses a typed money value. |
| `? hypothesis` | Requests a decision for a named hypothesis. |
| `source … trust …` | Attaches provenance information for inspection and replay. |

[Tokens and grammar](../../grammars/adj_lang/) · [Language implementation](../../packages/rust/adj-lang/)

## How it works

1. **Parse.** The shared token and grammar pipeline builds a structured
   representation of the authored program.
2. **Lower.** The language adapter turns clauses into the logic engine’s
   facts, rules, and queries.
3. **Decide.** The deterministic engine evaluates the observations and
   returns a decision with the steps that contributed.
4. **Replay.** A separate command re-executes the reasoning. When provided
   with appropriate pinned snapshots, it can also check quoted bytes at the
   recorded offsets.

[Compiler and evaluator](../../packages/rust/adj-lang/) · [Logic engine](../../packages/rust/logic-engine/) · [Verifier contract](../../packages/rust/adj-lang-cli/#adj-verify--the-second-binary)

## What remains

- The fixture above exercises reasoning replay. Its source labels do not
  carry the pinned quotation snapshots needed for `fully_verified`.
- The next demo should pair a small, redistributable source document with
  exact offsets and its SHA-256. Require a positive run that confirms the
  quote and a negative run that rejects a changed snapshot.
- Keep the first web version static and runnable from the CLI. An interactive
  page becomes useful once the same fixture can be replayed in a reproducible
  browser sandbox with a visible evidence trail.
