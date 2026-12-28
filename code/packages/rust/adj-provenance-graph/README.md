# adj-provenance-graph

Provenance graphs over document bytes: stage PG-3 of
[ADJ-PROVENANCE-GRAPH](../../../specs/ADJ-PROVENANCE-GRAPH.md), the primary
implementation of the graph layer.

A **provenance graph** (PG) is a graph over one document's bytes. Each node is
a mention, a value, a sentence or a section. Each edge is a relation between
them. Every
node and edge points back into the document by byte offsets, so every step of
an answer can cite the bytes it came from.

```text
  doc:  "Troponin was 0.04 ng/mL (ref < 0.03 ng/mL)."

  n0 Document
   └─Contains─▶ n1 Sentence [0, 43)
                 ├─Contains─▶ n2 Fact troponin_test [0, 8)
                 ├─Contains─▶ n3 Quantity result_value [13, 23)    = quantity(0.04, ng_per_ml)
                 └─Contains─▶ n4 Quantity reference_limit [31, 41) = quantity(0.03, ng_per_ml)
  n3 ──result_of──▶ n2   (cue "was")
  n4 ──limit_of───▶ n3   (cue "ref <")
```

A document of several fields adds one level (PG-1.1). ADJ110 lays out a VAERS
report as four fields, each under a header line:

```text
  "SYMPTOM_TEXT:\n" "Chest pain began."  "\n\nLAB_DATA:\n" "Troponin was 0.04 ng/mL."  "\n..."
   header           field                header             field

  n0 Document ─▶ n1 Section symptom_text ─▶ n2 Sentence ─▶ n3 Fact chest_pain
             └─▶ n4 Section lab_data     ─▶ n5 Sentence ─▶ n6 Fact troponin_test ...
```

A Section's span is its field's bytes; the headers belong to no node, so V9
counts them. V4 checks the containment table (Document → Section, Sentence,
Entity, Discarded; Section → Sentence; Sentence → mentions), that a graph
uses Sections throughout or not at all, and that no two Sections overlap
(`verify::overlapping_sections`, one sweep over the sorted spans). A Section
lowers as `node/6` with its type, like a Sentence.

The Python reference in ADJ110's
[`pgraph/`](../../../specs/data/adj110-vaers-myocarditis/pgraph/) defines the
semantics and stays as the independent second implementation. A cross-check
(`pgraph/pg3_crosscheck.py`) runs both on a seeded synthetic corpus of valid
and single-mutation graphs. They must agree exactly on the failure codes, the
canonical bytes, the lowered facts and the comparison facts.

## Where it fits

```text
  extractor ──PG-JSON──▶ pgraph verify (V0..V10) ──Verified──┬─▶ lower   ──▶ node/value/edge facts ─┐
                                                            └─▶ compare ──▶ cmp facts ─────────────┴─▶ adj-lang rulebook (adjrun)
```

The extractor only points at bytes. The verifier refuses any graph that does
not account for its bytes exactly. The rulebook reasons over the facts, and
the comparison stage does the only arithmetic, on exact decimal strings.

## Modules

| Module | What it holds |
|---|---|
| `model` | `Node`, `Edge`, `Graph`, `Value`, `Limits`, and the vocabulary, taken from `adjudication-ir`'s `NodeKind` and `EdgeRelation` enums rather than copied |
| `schema` | a task's closed vocabulary (`Schema`), read from a schema JSON file shared with Python |
| `json` | the canonical writer and the strict reader (size and depth before parsing; no duplicate keys, floats, unknown fields or integers outside i64) |
| `values` | the deterministic value reader that V7 re-runs (quantities, dates, durations) |
| `verify` | checks V0 to V10, every failure collected; the only maker of `Verified` |
| `lower` | Adj-Lang `node/6`, `value/3` and `edge/6` facts |
| `compare` | `cmp/4` facts by exact decimal comparison, same unit only |
| `batch` | the `pgraph batch` line protocol and JSON reports (pure functions) |

## Usage

```rust
use adj_provenance_graph::{lower, schema::Schema, values::DefaultReader, verify, Limits};

let schema = Schema::from_json(&schema_bytes)?;
let report = verify::verify(&graph_bytes, &doc_bytes, &schema, &Limits::default(), &DefaultReader);
match report.verified {
    Some(v) => {
        for line in lower::lower(&v, "c0")? {
            println!("{line}"); // relate node(c0, n2, troponin_test, affirmed, present, extracted)
        }
    }
    None => {
        for f in &report.failures {
            eprintln!("{}: {}", f.check.code(), f.message); // V2: node n6: span [9, 12] cuts a word
        }
    }
}
```

## The `pgraph` executable

```text
  pgraph verify  --schema S --doc D --graph G            JSON report; exit 0 if ok, 1 if not
  pgraph canon   --schema S --doc D --graph G            the canonical PG-JSON of a verified graph
  pgraph lower   --schema S --doc D --graph G --atom A   the Adj-Lang node/value/edge facts
  pgraph compare --schema S --doc D --graph G --atom A   the cmp/4 facts
  pgraph batch   --schema S                              JSON lines on stdin, one result line out per input line
```

Exit status: 0 success, 1 the graph failed verification (or a batch line was
malformed), 2 a usage or I/O error. A `batch` input line is
`{"doc_hex": …, "graph": "<PG-JSON text>", "atom": …}`, or `graph_hex` in
place of `graph` for bytes that are not UTF-8. The output fields are listed
in `src/batch.rs`.

### The command line is a spec

The commands, their flags and the value placeholders are declared in
[`src/bin/pgraph/pgraph.json`](src/bin/pgraph/pgraph.json), in the
[cli-builder](../../../specs/cli-builder-spec.md) format.
[`cli-builder`](../cli-builder/) does all the parsing and writes all the help
and usage-error text, so `pgraph` behaves like the other CLIs built on it:

* `pgraph --help` (or `-h`) lists the commands; `pgraph COMMAND --help` lists
  that command's flags; `pgraph --version` prints the version.
* A flag's value may be written `--schema S` or `--schema=S`. It may not be
  empty.
* Every mistake on a command line is reported at once, numbered, under
  `parse errors:`, with a suggestion for a near-miss flag name. Exit status 2.
* Two cli-builder gaps: a repeated flag left without a value at the end of the
  line (`... --graph g --graph`) is ignored, and so is `=value` on `--help` or
  `--version` (the command runs).
* A line with no command is refused with a pointer to `--help`.

Errors found while running (an unreadable file, a bad schema or document atom)
print one `pgraph: ...` line and exit 2.

To add a command or a flag, edit the spec. A new flag also needs a field in
`Args` (`src/bin/pgraph/cli.rs`); a unit test fails until it has one.

## No host authority

The library takes bytes and returns values. It never opens a file, reads the
clock, the environment or a stream, and the value reader is injected
(CLAUDE.md 16 and 17). The `pgraph` binary is the application boundary, and
`required_capabilities.json` declares only what it does: read the named
files (each through a size cap), read stdin in `batch` mode, write stdout.

The fs read target is `*` because the files are named by whoever runs
`pgraph`, on its command line: `--schema`, `--doc` and `--graph`. The
program itself names no path. It opens exactly those three files, read-only,
and no directory, sibling or other file (CLAUDE.md rule 18). Scoping them any
narrower is the caller's job, for example by running `pgraph` in a sandbox
that holds only those files. `batch` mode opens only the schema file and
reads everything else from stdin.

## Hardening (the PG-3 security review)

* **Lowering checks every token itself.** It does not rely on V5 or any
  other check. Ids, types, relations, enums, units and magnitudes are each
  checked against their slot's whitelist just before they are written (see
  `src/lower.rs`). A token that fails is an `AtomError`, and nothing is
  written.
* **Schemas are capped, and V5 is linear.** The caps are 4,096 type words,
  1,024 relations, 65,536 relation pairs and 64 functional groups. The groups
  must be non-empty and disjoint, so V5 counts single-valued edges in one walk
  over the edges.
* **Reports are bounded.** Each check keeps at most 64 failure messages and
  then a summary message. The set of failed checks and the V9 measure stay
  exact.
* **`batch` checks sizes before decoding.** An oversize document or graph is
  answered from its length, before any hex is decoded or the graph copied.

## The negative control

The cargo feature `control-skip-v5` builds a `pgraph` that never reports V5.
It exists only so the cross-check can show it detects a disagreement. That
build cannot pass for the real one:

* it warns on stderr on every run;
* it refuses `canon`, `lower` and `compare` with exit status 2;
* it marks every report and batch line with `"control_build": true`;
* `BUILD` tests it in its own target directory (`target/pg3-control`), so the
  shared `target/debug/pgraph` is never this build.

`tests/control.rs` runs in both builds and pins the difference. It also lowers
graphs that only the control build accepts, to show that lowering still
refuses their tokens.

## Tests

```bash
cargo test -p adj-provenance-graph
cargo test -p adj-provenance-graph --features control-skip-v5 --test control --target-dir target/pg3-control
```

* `tests/fixture.rs` ports the Python fixture: one negative control per check,
  the canonical round trip, hostile input, lowering and comparison.
* `tests/sections.rs` ports the Python Section tests (PG-1.1): a sectioned
  fixture in the ADJ110 5.3 layout, one negative control per Section rule,
  the overlap sweep, and 20,000 overlapping Sections checked in one sort.
* `tests/cli.rs` runs the executable: every subcommand, exit statuses, usage
  errors, an oversize schema and the batch protocol. Its golden tests compare
  exact stdout, stderr and exit status.
* `tests/control.rs` is the negative control above.
* `tests/batch_caps.rs` counts allocations with a test-only allocator. It
  checks that an oversize batch line is not decoded or copied.

Line coverage is 98.5% (`-C instrument-coverage`, the default and control
builds merged; 2,465 lines, 38 missed, after PG-1.1).

## Dependencies

Repository crates only: `adjudication-ir`, `coding_adventures_bounded_json`
and `coding_adventures_sha256` for the library, and `cli-builder` (which uses
`serde` and `serde_json`) for the `pgraph` binary. The spec also named `multi-directed-graph` for
the graph store. It is not used: its `add_node` merges duplicate ids and its
`add_edge` creates missing endpoints, both of which would hide V3 failures,
and lowering and comparison are linear scans in canonical order that need no
adjacency index.
