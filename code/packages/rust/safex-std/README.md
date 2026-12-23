# safex-std

**SafeX's built-ins**: the formats people otherwise write by hand, each one
written once in [SafeX](../safex-lang/README.md) from the standard that defines
it. Milestone M6 of the SafeX plan.

## Where it sits

```text
safex-std           this crate: SafeX modules as text, a loader, lock pins
  `-- safex-lang    source -> checked pattern, explain
        `-- safex-vm  pattern IR, checks, matching
```

A built-in is an ordinary module in `modules/`. There is no matcher written in
Rust behind it: what `explain` reports about it is what runs.

## Tier 1: sets and set operations

SAFEX20 §4.4's named sets, `or` and `except` are part of the language, and a
module cannot export a set, so this crate adds no SafeX for them.
`tests/sets.rs` checks them over every Unicode scalar value. SafeX v1 has no
intersection of sets.

## Built-ins

<!-- built-ins -->

## Read this before using one

- A built-in decides the **form** of a text, not whether the thing exists.
- A snippet has no scope. In a search it finds the form wherever it starts,
  including inside a longer run: a search for an IPv4 address finds
  `56.1.1.1` inside `256.1.1.1`. To validate a value, use `whole text`.
- A snippet with `before` or `after` in it cannot itself be put inside
  `before` or `after` (SAFEX21 §3.4).

## Evidence

Tested, not proved. Labels are those of SAFEX21 §12: `modelled` means tests
exercise the claim and nothing has proved it; `not-live` means it has not
been shown. Nothing here is proved.

| Built-in | CWE | Claim | Tests | Status |
|---|---|---|---|---|
| Tier 1 sets | 20, 185 | The named sets and operators mean what SAFEX20 §4.4 says (not the Unicode categories, which `safex-lang` tests) | `tests/sets.rs`, every scalar value | Modelled |
<!-- evidence -->
| The loader | 22, 829 | A `safex-std/` name is never passed to another loader | `tests/loader.rs` | Modelled |
| The crate | 22 | No host I/O | `required_capabilities.json` declares none; no capability audit has run | `not-live` |

## Testing

```sh
sh BUILD
# The long fuzz campaigns:
SAFEX_FUZZ_SECONDS=600 cargo test --release -p safex-std --test fuzz_targets \
    long_ -- --ignored --nocapture
```
