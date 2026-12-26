# mosaic-warrant-gate

Checks that a Mosaic component's Warrant contract and its sources say the same
thing, and that a package which has adopted contracts keeps them
([UI95](../../../specs/UI95-mosaic-component-warrants.md), brick W1).

## Where it fits

```text
  X.mil  X.mll  X.<theme>.msl        X.warrant            mosaic-package.toml
     \      |      /                     |                       |
  mosmodel / moslayout / mosstyle   warrant-grammar     mosaic-package-manifest
                   \                     |                      /
                    +----------- mosaic-warrant-gate ----------+
```

Every name is taken from those parsers; none is found by matching text. The one
exception is temporary: the `--| [VER04aa]` lines are comments until Warrant can
write external names, so this crate reads their three forms itself, strictly.

## What it checks

| | Check | Codes |
|---|---|---|
| Names | both directions: slots, events, payload fields, one-of values, parts, tags, states, themes, slot order and types | C101-C105 |
| Shape | section headings, module name, prelude bytes, node shape, claim groups, examples, hostile fixtures | C107, C109 |
| Data | hex literals against their text twins; stories against `.stories.json` | C106, C108 |
| Package | every export has `src/<Export>.warrant` or is in `missing`; `missing` only shrinks | C110, C111 |
| Input | a file that cannot be read or parsed | C100 |

A check that is skipped prints **not run**. It is never reported as a pass.

## Use

```bash
# one package (from its BUILD)
cargo run -q -p mosaic-warrant-gate -- --package . --base origin/main --require-base
# the three pilot contracts, which still live under code/specs/contracts/
cargo run -q -p mosaic-warrant-gate -- --pilots <repo-root>
# the whole repository, for the full build of main
cargo run -q -p mosaic-warrant-gate -- --reconcile <repo-root>
```

Exit status is 0 (nothing found), 1 (findings) or 2 (could not run).

A finding names the file, place and code:

```text
src/Button.mil:0:0: MOS-C102 ...
```

### Adopting it in a package

1. Add to `mosaic-package.toml`:

   ```toml
   [contracts]
   warrant = "1"
   missing = ["Card", "Table"]   # every export that has no contract yet
   ```

2. Add `mosaic-warrant-gate` as a dev-dependency, so the build tool rebuilds
   the package when the gate changes.
3. Add the `--package` line to the package's `BUILD`, with `--require-base`:
   it makes a run without `--base` a usage error (exit 2). Without a merge base
   a removed `[contracts]` would go unseen.

There is deliberately no repository-wide CI job: the whole-repository pass is one
step of the full build of `main`.

## As a library

The library touches no host. You lend it a `SourceTree` (and, for the
shrink-only rule, a `BaseRevision`):

```rust,ignore
let report = mosaic_warrant_gate::check_package(&tree, "", Some(&base));
assert!(report.passed());
```

## Limits

- A contract cut off after its last required claim group, or with an empty
  `claim render_x`, cannot be told from a complete one (UI95 section 4.5; a
  claim-count trailer is proposed for W2).
- Stories are checked from the JSON to the contract, not the other way.
- Zero-width-joiner and combining-mark hostile fixtures are not yet required.

## Tests

`BUILD` runs the tests once: under coverage on Linux (gate: 95 % of lines),
plainly on Windows. Measured on 4 cores: about **50 s** with a warm target and
**70 s** from an empty one.

No typo may pass. That is walked at two sizes (`tests/typos.rs`):

| | What it edits | Edits | When |
|---|---|---|---|
| Slice | every contract occurrence, and the first source occurrence of each kind (file, name, characters around it); `.x` put after, a substitution, a `.` put inside, and in turn a deletion, insertion or swap | about 720 | every `cargo test` |
| Exhaustive | every single-character delete, insert, substitute and swap at every occurrence | about 240,000; about 5 min | `--ignored` |

The exhaustive walk runs on the full builds of `main`, in the `ci.yml` step
"Reconcile component contracts" with `--reconcile`
([UI95 section 7.2](../../../specs/UI95-mosaic-component-warrants.md)).

```bash
cargo test --locked --release -p mosaic-warrant-gate -- --ignored
```

The slice samples positions within a name; it does not prove what the
exhaustive walk does.
