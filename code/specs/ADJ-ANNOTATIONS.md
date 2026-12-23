# ADJ-ANNOTATIONS: author metadata, and trust leaves the core

**Status:** Approved design, not implemented.
Owner approval 2026-12-22. Facts about today's code were checked at `origin/main`
`ffa2444fc9`. Paths are relative to `code/`.

Companion specs: [ADJ-PACKAGES](ADJ-PACKAGES.md) (importable rulebooks) and
[ADJ-CONSENSUS](ADJ-CONSENSUS.md) (several rulebooks must agree). Each is proposed in
its own pull request, so a link resolves once that request merges. Overview:
[ADJ-OVERVIEW](ADJ-OVERVIEW.md).

## 1. Rule

Under this design, authors may attach data to what they write. ADJ carries it into answers and proofs
unchanged. **ADJ never reads it to decide anything.**

This covers trust, "inferred or not", review status, reviewer, date and anything else.
The language has no list of allowed keys or values, no default, no ordering, and no
propagation.

Unchanged, because they are provenance mechanics and not ratings: `source`, `locator`,
`cites`, `quote ... at ... snapshot`, the "a shipped table must be sourced" lints, and
quote verification.

Also unchanged: `priority:` and `context_order`. They are the author's explicit
instruction about which rule defeats which. See decision 3.

## 2. What the language does with trust today

| Behaviour | Where |
|---|---|
| Five reserved tier words; any other value is an error | `grammars/adj_lang/adj_lang.tokens`, `adj_lang.grammar:573-587`; `adj-lang/src/adapter.rs:3354-3381`; `ast.rs:1002` |
| Default: `authoritative` if there is a `source`, else `unattributed` | `adj-lang/src/lower.rs:2634-2640` |
| At most one per clause; row block overrides the table | `lower.rs:2544-2558`, `2602-2614` |
| Total order `consensus < ... < unattributed` | `logic-engine/src/provenance.rs:325-352`, test at `:498-505` |
| "Weakest link" over a proof, printed on the decision line | `adj-lang-cli/src/explain.rs:463`, `684-752` |
| `[unattributed]` when the tier or source is missing | `explain.rs:959` |
| `"trust"` on every citation and step | `adj-lang-cli/src/main.rs:437-497`; `formula_audit.rs:256,657-688` |
| Spec text | ADJ-REASON-MATH P3 (`:709`) and `:237`; ADJ-TABLES `:96,211,228`; ADJ-A9 `:46`; ADJ-FORMULA-LIBRARIES `:152,558`; ADJ-CPU-FIRST section 5 |

The engine's decision, ranking and defeat code does **not** read the tier. Removing it
changes output fields and the `--explain` headline, not any decision.

A second labelled field behaves the same way: an `argument` premise kind must be one of
`extracted | imported | inferred` (`lower.rs:1740`). It has no other effect.

## 3. Syntax

Proposed:

```
annotation      = source_annotation | locator_annotation | cites_annotation
                | quote_annotation  | meta_annotation ;
meta_annotation = AT IDENT [ LPAREN ( IDENT | STRING | NUMBER ) RPAREN ] ;
```

`@key` alone means `@key("true")`. `AT` is a new token.

```
relate part_of(cusp, tooth)
    source "..." locator "https://..."
    @trust(authoritative) @reviewed_by("A. R.") @checked("2026-12-22")

table planet_type {
  columns planet, kind
  row (mars, rocky)
  row (mercury, rocky) { source "..."  @trust(inferred) }
  source "..." locator "https://..."
  @trust(authoritative)
}

argument fatigue @status(draft) {
  premise a1 : extracted shows(surface, beach_marks) source "..." @trust(inferred)
  infer   s1 : because conclude failed_by(axle, fatigue) from a1 source "..."
}

rulebook triage @owner("er-team") { ... }
```

They may be attached to: `prior`, `contributes`, `interacts`, `uncertain`, `observe`,
`relate`, `rule`, `formula`, `symbolic`, `table`, `row`, `statemachine`, `premise`,
`infer`, and the `argument` and `rulebook` blocks. A package's manifest has its own
`annotations` object.

Rules:

1. A key appears at most once per element. A repeat is `DuplicateAnnotation`.
2. A row's block overrides the table's **key by key**. This is the only inheritance, and
   it is the rule rows already use for `source` and `locator`.
3. A block annotation (`rulebook`, `argument`, package) stays on the block. It is **not**
   copied onto the clauses inside. Output names the block once.
4. Keys may be qualified (`er::grade`) so packages do not collide. Nothing enforces it.
5. Bounds: key 64 bytes, value 4 KiB, 32 per element.
6. No inheritance from premises to conclusions, ever.

## 4. Invariant

> Delete every meta annotation from a program. Every answer, binding, posterior,
> decision, defeat status, error and exit code is the same. Only the `annotations` fields
> in the output differ.

v1 has no exception. (A later `reify annotations`, section 6, would be an explicit
opt-in.) The invariant is a test:
run the corpus twice, once stripped, and compare after removing `annotations` fields.
Include a negative control where a deliberately annotation-reading build fails. These tests
run in the affected crates' `BUILD` and locally; this design adds no check that runs on
every pull request.

## 5. Output

`Provenance` loses `trust_tier` and gains an ordered map:

```rust
pub struct Provenance {
    pub source: String,
    pub locator: Option<String>,
    pub quote: Quote,
    pub snapshot: Option<ContentHash>,
    pub corroborations: Vec<Citation>,
    pub annotations: BTreeMap<String, String>,
}
```

JSON, keys sorted, field omitted when empty:

```json
{"source":"...","locator":null,"annotations":{"trust":"inferred"},"corroborations":[]}
```

`--explain` prints `@trust(inferred)` after the citation, escaped by `cite_text`. The
decision line loses `; trust X`. `[unattributed]` now means only "no `source`".
`adj-formula-audit` compares annotations as part of exact provenance identity (equality,
not ranking). `adj-verify` carries and does not check them.

## 6. Policy is ordinary rules

Anyone who wants a policy over annotations writes it. In v1 there is one way, outside the
engine. A second way, inside ADJ, is recorded here for later and is **not in v1**.

**Outside the engine** (works on day one): a tool reads the proof JSON and applies its own
policy to `annotations`. The weakest-link line can be rebuilt this way.

**Inside ADJ** (deferred, not in v1): a program would opt in, and the language would turn annotations and
argument structure into plain facts, copying strings without reading them.

```
reify annotations      % nothing below exists without this line
```

would yield `annotation(Label, Key, Value)` for every labelled element and
`depends_on(Conclusion, Premise)` for each `from` edge in an `argument`. `relate` and
`rule` would gain an optional `label <ident>` so they can be named.

The old "weakest premise" behaviour could then be a library package,
`policy/weakest-premise` (a sketch, never run):

```
rule { head: reaches($C, $P) when: depends_on($C, $P) }
rule { head: reaches($C, $P) when: depends_on($C, $M), reaches($M, $P) }

rule { head: has($C, $T) when: reaches($C, $P), annotation($P, trust, $T) }
rule { head: has($C, $T) when: annotation($C, trust, $T) }

% The order is this package's opinion, written down where it can be changed.
relate weaker_than(inferred, empirical)
relate weaker_than(empirical, authoritative)
relate weaker_than(inferred, authoritative)

rule { head: beaten($C, $T)  when: has($C, $T), has($C, $W), weaker_than($W, $T) }
rule { head: weakest($C, $T) when: has($C, $T), not beaten($C, $T) }
```

It is stratified: `beaten` does not depend on `weakest`. It covers `argument` chains. It
does not cover dependencies created by ordinary rule firing, because a rule cannot see its
own proof. For that, use the outside form. A premise with no `trust` annotation is ignored
here; a package that wants "missing is weakest" adds that rule.

## 7. What happens to `trust <tier>`

About 5,000 uses (not counting comments and strings) in 758 of 1,415 `.adj` files under
`specs/data`. Rewriting them now would
conflict with every citation PR, so:

| Stage | Change |
|---|---|
| 1 | Add `@key(value)` and the `annotations` map. `trust X` becomes sugar for `@trust(X)`; `X` is any identifier. Remove `TrustTier`, the default, the closed set, the ordering and the `--explain` weakest link. Writing both `trust` and `@trust` is a duplicate error. Premise kind accepts any identifier |
| 2 | Output: `"trust":"x"` becomes `"annotations":{"trust":"x"}`, with the test codemod in the same PR |
| 3 | Deferred, not in v1: `reify annotations` and `label` |
| 4 | As each package moves (ADJ-PACKAGES section 8), a separate mechanical PR rewrites `trust X` to `@trust(X)` |
| 5 | After the codemod, remove the `trust` sugar and the tier keywords; the old form is an error that names the new one |

**The default can go.** No shipped file under `adj-facts-stdlib`, `adj-formula-stdlib` or
`mycin-2026` has a `source` without also writing a `trust` somewhere in that file. That
check was per file, not per clause: before stage 1 merges, dump the lowered knowledge base,
list every clause that relied on the default, and write the value into those clauses.

Stages 1 and 2 may be one PR, to break the output format once.

### 7.1 The word `consensus`

Today `consensus` is one of the tier words: "a secondary or multi-society reference". The
new `consensus` construct ([ADJ-CONSENSUS](ADJ-CONSENSUS.md)) is **unrelated**: it runs
several rulebooks and checks that they agree. One is a label the language ignores; the
other is something the language does.

The annotation **key** stays `trust` (the language does not care), and the **value** is
renamed in the codemod of stage 4: `trust consensus` becomes
`@trust(secondary)`, which is what `adj-facts-stdlib/README.md` already says it means
there. About 230 uses, 138 of them in the facts stdlib. Each package checks that its `consensus` uses mean "secondary
reference"; where one means "several societies agree" (the engine's doc comment,
`provenance.rs:333`), it writes `@trust(multi_society)`. From stage 5 the word
`consensus` is no longer a tier keyword; it only starts the construct, and
`@trust(consensus)` gets no special treatment.

## 8. Tests that must change

| Area | Change |
|---|---|
| `logic-engine/src/provenance.rs` | delete tier ordering and tier constructor tests; `cited`/`consensus`/`empirical`/`unattributed` collapse to `cited` and `none` |
| `govern.rs`, `verify.rs`, `lib.rs` unit tests; `tests/test_verify.rs`, `test_lr_aggregation.rs`, `test_quote_and_snapshot.rs` | constructor updates |
| `adj-lang/src/adapter.rs` | the five-keyword round-trip test becomes "any identifier round-trips" |
| `adj-lang/src/lower.rs` | default-tier assertions become "no annotation" |
| `adj-lang/tests/formula_source_map.rs` | fixture text |
| `adj-lang-cli/src/explain.rs` and its e2e | remove the weakest-link headline |
| `adj-lang-cli/tests` | 477 files contain a `"trust":` needle, plain or escaped; `common/steps.rs` has a `trust` field. Mechanical codemod; assertions that pair `trust` with a citation should use the #15209 helper |
| `adj-formula-audit` goldens | field rename |
| `specs/data/mycin-2026/board/board_eval.py` | counts "grounded" as `trust == "authoritative"`. That becomes this application's own policy over `annotations.trust` |
| `specs/data/medical-shorthand/model_knowledge` | `test_knowledge.py` asserts `trust inferred` / not `authoritative`; keeps working on the sugar until stage 4 rewrites it |

New tests: the section 4 invariant with its negative control; duplicate key; bounds; row
override; block annotations not copied; hostile strings escaped in JSON and `--explain`.

Outside the ADJ language: `adjudication-connector` has its own `TrustTier`
(`tentative | reviewed | authoritative`, `src/lib.rs:87`), carried by
`adjudication-pipeline`, which declares but never emits `TrustTierDominates` (`:188`).
`adj-provenance-graph` validates an edge `origin` of `extracted | structural | inferred`.
Neither is part of the language. See decision 4.

## 9. Issues

| Issue | Outcome |
|---|---|
| #14766 argument conclusion defaults to `authoritative` | **Close as obsolete** when stage 1 lands: there is no default |
| #15290 which tier for a row read across cites | **Close as a language question.** The facts packages document convention A in their README |
| #14987 row cites accumulate; cross-page row inherits locator | **Still needed.** Provenance mechanics. Decided: row cites override; a foreign span carries its own locator. It was bundled into lane A5 with #14766 and needs its own PR |
| #15197 rows repeat the inherited locator | **Still needed**, small, not about trust: remove the one redundant locator and say so in ADJ-TABLES |
| #15209 citation assertions use two loose needles | **Still needed**, reframed: bind needles to one citation object, including its annotations |
| #13893 table-level provenance | **Unaffected.** Fixed by per-row sources |
| #14986, #15174 envelope never mentions the row | **Unaffected** |
| #14822 rule borrows the table's citation | **Unaffected** |

## 10. Package conventions

A package may define what its annotations mean, in its own README. Example for `facts/*`:

> `@trust(authoritative)`: a primary or official source. `@trust(secondary)`: a secondary
> reference. `@trust(inferred)`: the value was read off a sentence or combined from
> several; the row writes its own `source`. This describes how this package was written.
> ADJ does not act on it.

A package may check its convention in its own `BUILD` (for example, "every row has
`trust`"). That is a package lint, not a compile rule.

## 11. Security

Annotations are author text that reaches output, so they are treated like quoted spans.

| Risk (CWE) | Control | Test |
|---|---|---|
| Output injection (116, 117) | JSON output uses the existing escaper for **keys and values**; `--explain` and error messages use `cite_text`, which neutralises control and bidirectional characters. A `STRING` value cannot forge a line of the trail | newlines, quotes and bidi controls in a value |
| Resource use (400) | the section 3 bounds are enforced during lowering, before anything is stored | one over each bound |
| Sensitive input | annotations on a case's own clauses can hold chart text. On a sensitive run (`ADJ_SENSITIVE_INPUT`) annotation values are redacted like other echoed payloads | a marked value never appears |
| A reader mistakes a label for a check | the documentation and `--explain` present annotations as the author's claim; nothing in ADJ verifies them | |

A tool that applies a policy to annotations is trusting whoever wrote the program. A
missing or unknown value must be treated by that tool as the least trusted case, not
skipped. This matters for `board_eval.py`, which counts an answer as grounded from this
value.

## 12. Decisions (owner, 2026-12-22)

1. **`trust X` sugar is removed after a codemod.** A permanent keyword would give one name
   special standing.
2. **No `reify annotations` in v1.** Stages 1 and 2 ship; reification is added only when a
   rulebook needs in-engine policy.
3. **The fixed `priority` ladder stays for now** (`default < specific < authoritative <
   mandatory`, `logic-engine/src/lib.rs:298`). It drives defeat and is an explicit
   instruction, not a trust rating. Author-declared levels come later, as `context_order`
   does it.
4. **The pipeline tier becomes an opaque string**, and `TrustTierDominates` is deleted, in
   a separate low-priority PR. **Graph `origin` stays as it is**: it is that tool's own
   data schema.
5. **The `: inferred` premise slot stays, and accepts any identifier.** It is emitted as
   the annotation `kind`.
6. **Annotation values are scalars only.** No lists or terms.
7. **The `consensus` tier value is renamed to `secondary`. The key stays `trust`.**

## 13. Implementation status

Nothing in this document is implemented. `@key(value)` does not parse, `Provenance` still
has `trust_tier`, the default, the closed set of tiers, the ordering and the `--explain`
weakest-link line all behave as section 2 describes, and no `.adj` file has been rewritten.
The invariant in section 4 and the tests in sections 8 and 11 are requirements, not
results. The proposed closing of issues in section 9 happens only when the stage that
justifies it has landed.
