# VER04aa — Warrant external names (WX-XN): name literals, rosters and two-way conformance

**Status:** Specification only. Nothing here is implemented and no code changes
with it. The Warrant fragments are **sketches**: none has been run through a
checker, because the syntax does not exist yet. What *was* run is recorded in
section 15: the v1 stand-in form of three real documents, and a prototype of
the conformance check with 23 negative controls.

**Naming.** `VER04a` to `VER04z` are used on `main`, except `VER04q`, which no
branch, commit or text mentions (checked with `git log --all` and a grep of
`code/specs`). This document takes the next name in the form the VER35 family
already uses past `z` (`VER35ag`, `VER35aj`, …): **`VER04aa`**. It does not take
the unused `q`, in case that letter is held for work this search could not see
(section 14, Q1). Backlog id: **WX-XN** (WX-X, WX-N and WX-V are taken or too
close; checked by grep).

**Parent:** [VER04](VER04-warrant-language.md) §2 (identifiers), §3 (types),
§5 (grammar), §6 (bindings), §9 (P006: no handwritten parser in a backend).

**Builds on, by name:**

| Spec | What this document takes from it |
|---|---|
| [VER04a](VER04a-warrant-source-admission.md), [VER04b](VER04b-warrant-layout-capture.md), [VER04c](VER04c-guarded-warrant-parser.md) | source admission, token budgets, the guarded parser that enforces header words the grammar cannot see |
| [VER04d](VER04d-warrant-type-system.md) | the namespaces, contextual ("expected type") checking, `W02xx`/`W03xx` |
| [VER04e](VER04e-warrant-codegen.md), [VER04f](VER04f-claims-to-properties.md), [VER04h](VER04h-warrant-derived-evidence.md) | examples to vectors, claims to properties, domains, manifests, negative controls |
| [VER04g](VER04g-typescript-warrant-compiler.md), [VER04z](VER04z-warrant-go-front-end.md) | the other front ends, which must accept and refuse the same fixtures |
| [VER04i](VER04i-polyglot-warrant-evidence.md), [VER04r](VER04r-warrant-corpus-v2.md) | lane binding files, the corpus, the lane conformance kit |
| [VER04j](VER04j-warrant-v1-extensions.md) §1, §4 | the compatibility rules; `record` and `variant`, which this document extends |
| [VER04k](VER04k-warrant-v1-wave4.md) §1.2 | "no new reserved words": new words are contextual |
| [VER04l](VER04l-warrant-text.md) §2, §5.1 | the `v2` header; the literal token class "a letter immediately followed by `"`" (`t"…"`, `c"…"`); the `Text` type `spelling` returns |
| [VER04m](VER04m-warrant-stateful-objects.md) §3.3 | model lemmas are not subject evidence (used by the first adopter, not by this feature) |
| [VER04o](VER04o-warrant-collections-generics.md) | nothing yet; `members<T>()` returns a `List` until sets exist |
| [VER04y](VER04y-warrant-machine-refines.md) §4.1 | contextual row words, the precedent for the contextual `of` |

**Related:** [VER37](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md)
(the interface profile: lower-case constructors, `state X of Y`, the generated
TypeScript front end, D15), [VER38](VER38-host-capabilities-as-warrant-contracts.md)
(the `--|` convention for proposed syntax), [VER29](VER29-layer-contract-linking.md)
(contract ids). **First adopter:** [UI95](UI95-mosaic-component-warrants.md)
(Mosaic component contracts). **Second adopter, required for acceptance:** one
non-Mosaic contract (section 12, slice X5).

---

## 0. Why this exists

A Warrant document describes a *subject* that has names of its own: the flags
of a command line, the slots of a UI component, the keys of a manifest, the
capability names of a `required_capabilities.json`, the codes `SM-001` to
`SM-026` of an error table. Today a document can refer to those names in two
ways, and both let a typo through.

| How a document names a subject's thing today | What goes wrong | Evidence |
|---|---|---|
| A Warrant identifier chosen by the author (`selected_index` for `selected-index`) | Warrant identifiers match `[A-Za-z_][A-Za-z0-9_]*` (VER04 §2). `-` is subtraction, `#` and a leading `.` are not tokens. The document cannot write the subject's spelling, so the link between the two is in a person's head or in a separate table. | `code/grammars/warrant/warrant.tokens` |
| Bytes in hex (`b"64617461"` for the mode named `data`) | A wrong hex digit is a different, valid name. Nobody can read it, and no tool can know it is wrong. | `state-machine.warrant` writes every state name this way; `cli-builder.warrant` likewise |

Three further facts make this a gap and not a style problem.

1. **Nothing checks the document against the subject's own declarations.** A
   contract may claim things about a slot the component removed last month.
   VER04 §6 binds *operations* to exports; nothing binds *names*.
2. **A roster of one name has no v1 form.** A v1 `variant` needs at least two
   constructors (VER04j §4.1; confirmed: `variant E = A` is `W0001`). A
   component with one event, or a tool with one flag, cannot declare that
   closed set. The pilot files carry a pad constructor for this, marked as such.
3. **The owner's rule is that no typo can ever pass** (UI94 R1), and it now
   applies to Warrant files that describe components. R1 needs every use to
   resolve by exact spelling to a declaration, in both directions.

VER04l does not close this. Its `t"…"` literal is free text: `t"selected-indx"`
is a perfectly good text. What is missing is a literal whose value must be a
**member of a declared, closed set**, and a way to hold that set equal to the
subject's own.

## 1. Decisions of record

| # | Decision | Reason |
|---|---|---|
| X1 | **No new declaration kind.** A name literal may stand wherever a *member name* is declared or used: a record field, a variant constructor. A `record` or `variant` may carry a roster clause. | The smallest delta. Rosters are ordinary finite types, so every existing domain, generator, fault and proof rule applies unchanged. |
| X2 | **The roster key is opaque to Warrant.** `mosaic.slot`, `cli.flag`, `capability.kind` are dotted names the language does not interpret. | General purpose: the language gains no knowledge of any adopter. |
| X3 | **The subject's side arrives as data, not code.** A tool the subject owns exports its rosters to a `warrant-rosters/1` file (section 6.2); the Warrant tool compares. An in-process trait exists for Rust callers and means the same thing. | Works in every lane without linking the subject's parser into Warrant, and the file can be hashed, committed and replayed. |
| X4 | **Both directions, always.** There is no "subset" mode and no way to mark a roster open. | UI94 §3.6: a check in one direction leaves the other spelling unchecked. |
| X5 | **Fail closed.** A document with a roster clause yields no evidence until conformance has passed against a rosters file whose digest the manifest records. | CLAUDE.md rule 19: an unresolved analysis is not a clean pass. |
| X6 | **`v2` only.** The elements are added to the `v2` header VER04l defines. | VER04l §2.1 invites this. A new token cannot keep v1 regeneration byte-identical by argument; a header makes it a one-line gate. |
| X7 | **No escapes in a name literal.** | A name is short printable ASCII or it is not a name this feature handles. Escapes would bring back the unreadable form. |

## 2. Versioning and compatibility

* A document is a v2 document exactly when its header says `v2` (VER04l §2.1).
  Every element below in a v0 or v1 document is **W0101** ("external-name
  construct in a document older than v2"), never ignored.
* No word becomes reserved. `of` is **contextual**: it is read only directly
  after the type name of a `record` or `variant` declaration. A v2 document
  may still have a model or binder called `of`.
* `n"…"` cannot occur in any document that is valid today: after the NAME `n`
  the character `"` is not a token. So no existing document changes meaning,
  and `tests/v0_compat.rs` (hashes of every committed document, and byte-equal
  regeneration of every adopter's evidence) must pass unchanged.
* A v2 document without a name literal and without a roster clause means
  exactly what VER04l says it means.

## 3. The model

**Member.** A *member* is a field of a record or a constructor of a variant.

**Spelling.** Every member has a *spelling*: a non-empty byte string. A member
declared with a NAME has that identifier as its spelling. A member declared
with a name literal `n"…"` has the bytes between the quotes as its spelling,
including any sigil (`#`, `.`, `--`). Two members of one type may not have the
same spelling (W0910).

**Roster.** A `record` or `variant` declaration with a roster clause
`of key` or `of key(n"arg")` is a *roster declaration*. Its roster is the set
of its members' spellings. The clause says: "this set is the subject's roster
`key`". The optional argument selects one roster of a family: the values of
*this* option, the states of *this* part.

**Conformance.** Given a rosters file R for the subject (section 6), a v2
document D *conforms* when:

1. every roster key in D is a key of R (W0906 otherwise);
2. for every roster declaration in D, its set of spellings **equals** the
   member set R gives for that key: no spelling in D is missing from R
   (W0902), and none in R is missing from D (W0903);
3. every roster R marks `required` is declared by some roster declaration in D
   (W0907);
4. where R gives a member a *shape* (section 6.3), the Warrant type of that
   member has that shape (W0908).

Conformance is a relation between two files. It is decided without running the
subject and without evaluating any model.

**A roster type is an ordinary type.** A variant with a roster clause is a v1
variant in every other respect: nominal, finite when its constructors carry no
payload, enumerated in declaration order (VER04j §4.7), matched exhaustively.
The only relaxations are in section 5 rule T2.

## 4. Surface syntax

### 4.1 Tokens (`code/grammars/warrant/warrant.tokens`)

```text
QNAME_LITERAL = /[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)*\.n"[!#-\[\]-~]{1,128}"/
NAME_LITERAL  = /n"[!#-\[\]-~]{1,128}"/
```

Both are placed **before** `QNAME` and `NAME`, as `BYTES_LITERAL` is. The
character class is printable ASCII without space, `"` (0x22) and `\` (0x5C):
`0x21`, `0x23` to `0x5B`, `0x5D` to `0x7E`. A name literal is 1 to 128 bytes,
the identifier limit of VER04 §2. There are no escapes (X7).

`QNAME_LITERAL` exists because `s.n"open-index"` would otherwise lex as the
QNAME `s.n` followed by a stray quote. It is one token: a dotted head, then
one name literal.

Like `t"…"` and `c"…"` (VER04l §5.1), `n"…"` is "a letter immediately followed
by a quote", so the token budgets of VER04 §2 apply unchanged.

### 4.2 Grammar deltas

`record` and `variant` are not in `warrant.grammar` today: VER04j §4.1 gives
their rules and the guarded parser in `rust/warrant-grammar` implements them.
The deltas are written against VER04j §4.1, in its notation, and slice X1
(section 12) moves all four rules into `warrant.grammar` so that the generated
front ends (VER37 D15) get them from the grammar and not from a second
hand-written parser.

```text
member_name   = NAME | NAME_LITERAL ;
roster_clause = "of" qualified_name [ LPAREN NAME_LITERAL RPAREN ] ;

record_decl   = "record" NAME [ roster_clause ] LPAREN field { COMMA field } RPAREN NEWLINE ;
field         = member_name COLON type ;

variant_decl  = "variant" NAME [ roster_clause ] EQUALS ctor { PIPE ctor } NEWLINE ;
ctor          = member_name [ LPAREN field { COMMA field } RPAREN ] ;

primary       = … | NAME_LITERAL  [ LPAREN [ expression { COMMA expression } ] RPAREN ]
                  | QNAME_LITERAL [ LPAREN [ expression { COMMA expression } ] RPAREN ] ;
pattern       = … | NAME_LITERAL [ LPAREN NAME { COMMA NAME } RPAREN ] ;
```

Without a roster clause and without a name literal, `record_decl` and
`variant_decl` are exactly VER04j's, including "at least two constructors".

### 4.3 Reading the forms

```text
warrant mosaic_pkg_toolkit_SegmentedControl v2
  variant Tag of mosaic.tag = n"Column" | n"Row" | n"HostButton"
  variant Event of mosaic.event = n"onSelect"(index: Int)            -- one member: allowed (T2)
  record Slots of mosaic.slot (options: List<Text>, n"selected-index": Int, vertical: Bool, disabled: Bool)

  model m_view(s: Slots) -> View = (if s.n"selected-index" == 0 - 1 then View_none else View_stale)
  model root() -> Node = Node(0, n"Column", Some(n"#segmented-root"), n"none", t"", t"", false, None)
  model m_next(s: Slots, e: Event) -> Slots = (match e with n"onSelect"(i) -> Slots(s.options, i, s.vertical, s.disabled))
```

| Form | Meaning |
|---|---|
| `n"Column"` as a constructor | the member of the **expected** roster type with that spelling (rule T3) |
| `Tag.n"Column"` | the same, with the type written; needed only where there is no expected type |
| `s.n"selected-index"` | projection of the field with that spelling; `s.options` projects a NAME field as before |
| `n"onSelect"(i)` in a pattern | the constructor pattern; exhaustiveness is unchanged |

### 4.4 Built-ins (reserved names in v2, added to VER04l §2.2's list)

| Form | Type | Meaning |
|---|---|---|
| `spelling(x)` | `Text`, for `x` of a payload-free roster variant | the member's spelling, byte for byte |
| `members<T>()` | `List<T>`, for `T` a payload-free roster variant | every member, in declaration order |

`members<T>()` lets a claim say "for every part" without listing the parts
again, and gives coverage checks a single source. Both are total.

## 5. Checker rules

| # | Rule | Code |
|---|---|---|
| T1 | A roster clause may appear only on a `record` or a `variant`. Its key is a dotted name of two or more segments. | W0901 |
| T2 | A `variant` **with a roster clause** may have exactly one constructor. Without the clause the VER04j minimum of two stands. | W0901 |
| T3 | A bare name literal is checked with an expected type, which must be a roster variant holding a member of that spelling. The expected type comes from: a parameter, field or constructor-argument position; the other operand of `==` or `!=`; the scrutinee of a `match`; the declared result type of a model; the element type of a list. | W0904 (no such member, with a suggestion); W0905 (no expected type: write `Type.n"…"`) |
| T4 | The same spelling may be a member of two different roster types. It may not appear twice in one type. | W0910 |
| T5 | Two spellings in one type that differ only by ASCII case, or only by `-` against `_`, are refused. | W0910 |
| T6 | A name-literal member is in no identifier namespace: it cannot collide with a model, an operation or a NAME constructor, and a NAME cannot refer to it. | — |
| T7 | `spelling` and `members` apply only to payload-free roster variants. | W0301 |
| T8 | An error type (`error`) takes no roster clause and no name literal. | W0901 |

T5 exists because every lane derives a host identifier from a spelling
(section 8). `open-index` and `open_index` would derive the same one.

T8 is a deliberate limit: numbered error codes have their own rules in VER37
(W3702). Whether `SM-001` should become a member spelling is question Q4.

**Suggestions.** W0902, W0904 and W0906 carry the closest candidate of the same
roster, by Damerau-Levenshtein distance, when the distance is at most
`max(1, length / 3)`; up to three on a tie; a case or `-`/`_` variant of a
member is always suggested. This is UI94 §3.3's rule, restated so that Warrant
does not depend on Mosaic for it.

## 6. The subject side

### 6.1 Who produces it

The subject's own tooling. For a Mosaic component it is the independent roster
extractor UI94 §4.1 already requires; for a CLI it is a reader of the CLI spec;
for a capability manifest, a reader of `required_capabilities.json`. Warrant
never parses the subject.

### 6.2 `warrant-rosters/1`

A JSON document, read with the in-house `bounded-json` crate (no new
dependency), at most 1 MiB, depth at most 8, at most 4,096 rosters and 65,536
members in total.

```json
{
  "format": "warrant-rosters/1",
  "subject": "mosaic-pkg-toolkit/SegmentedControl",
  "sources": [
    { "path": "src/SegmentedControl.mil", "sha256": "<64-hex>" }
  ],
  "kinds": [
    { "key": "mosaic.slot", "argument": false },
    { "key": "mosaic.value", "argument": true }
  ],
  "rosters": [
    { "key": "mosaic.slot", "argument": null, "required": true,
      "members": [
        { "name": "options",        "shape": "list<text>", "at": "src/SegmentedControl.mil:38:8" },
        { "name": "selected-index", "shape": "number",     "at": "src/SegmentedControl.mil:42:8" }
      ] }
  ]
}
```

* Rosters are sorted by `(key, argument)`, members by byte order of `name`.
  The file is canonical, so its SHA-256 is its identity.
* `kinds` is the closed list of keys this subject's tool can answer. A key in
  a document that is not in `kinds` is W0906, with a suggestion from `kinds`.
* `at` is `path:line:column` of the declaration in the subject. Diagnostics
  print it, so an error names both files.
* A reader refuses an unknown top-level key, a duplicate key, a duplicate
  roster, a duplicate member, an unsorted list, and any limit exceeded. Each
  is a fixed error with no text taken from the file (CWE-209).

### 6.3 Shapes

`shape` is optional. It is one of `text`, `bool`, `integer`, `number`,
`list<shape>`, `roster:<key>[(arg)]` or `opaque`. The engine holds one fixed
table from shape to admissible Warrant types:

| Shape | Admissible Warrant type of the member |
|---|---|
| `text` | `Text` |
| `bool` | `Bool` |
| `integer` | `Int`, `Nat`, any fixed-width integer |
| `number` | `Int` or `F64` (VER04p), by the document's choice |
| `list<s>` | `List<T>` with `T` admissible for `s` |
| `roster:k` | a roster variant whose clause is `of k` |
| `opaque` | any type (no check) |

A member whose type does not fit is W0908. Shapes are how "the component
retyped a slot" becomes an error in the contract.

### 6.4 The Rust interface (dependency injection, CLAUDE.md rule 16)

```rust
/// The subject's rosters. Implemented by a reader of `warrant-rosters/1`
/// (shipped with warrant-grammar) and by any in-process caller.
pub trait RosterSource {
    fn kinds(&self) -> &[RosterKind];
    fn rosters(&self) -> &[SubjectRoster];
}

pub fn check_conformance(
    document: &CheckedWarrantModule,
    subject: &dyn RosterSource,
    checks: ConformanceChecks,          // which of the four checks run (section 11.3)
) -> Vec<RosterDiagnostic>;
```

`check_conformance` takes its set of checks as a parameter, so that each
check has a negative control: with that check left out, the mutation test of
section 11 must fail.

## 7. Evidence

* **Domains.** A payload-free roster variant is `finite(k)`, enumerated in
  declaration order, exactly as a v1 variant (VER04h §3, VER04j §4.7). No
  generator, shrinker or fault changes.
* **Manifest.** The evidence manifest (VER04h §8, VER04i §8) gains one field,
  `rosters_sha256`: the digest of the rosters file conformance passed against.
  A document with a roster clause and no such digest produces **no** evidence
  (W0909, X5). `--check` recomputes the rosters file from the subject and
  fails on a different digest, so a component that changes a name stales its
  evidence.
* **Corpus.** A member is written in the corpus by its **spelling**, not by a
  constructor index, so that a lane decodes by exact name. This needs the
  record and variant encoding of VER04r slice S11 (`ir.data`, specified, not
  implemented) and one tag for a named constructor. Recorded as amendment A3.
* **Honest labels.** Conformance is not E1, E3 or E5 evidence about the
  subject's behaviour. The report prints it on its own line:
  `names: conform (rosters <digest>, N rosters, M members)` or `names: not checked`.

## 8. Lane bindings

Generated code never embeds a spelling as a host identifier by pasting it.
Each lane's binding file (VER04 §6, VER04i §5) gives, per roster type, either
a named, approved derivation or an explicit table:

```text
roster Tag   derive=pascal            # n"HostButton" -> HostButton
roster Slots derive=kebab-to-camel    # n"selected-index" -> selectedIndex
roster Part  table=parts.tfv          # explicit, for anything a derivation cannot do
```

The generator checks, per lane, that the derivation is **total and injective**
on the roster and that no result is a reserved word of that lane (W0911). This
is UI94 §4.4's claim, made a Warrant check so that it also holds for adopters
that are not Mosaic.

## 9. Diagnostics

| Code | Meaning | Span |
|---|---|---|
| W0101 | a name literal or roster clause in a document older than v2; a malformed name literal | the token |
| W0901 | a roster clause where none may stand; a one-constructor variant without one; a bad key | the declaration |
| W0902 | **unknown name**: a member the subject does not declare | the member, plus a `did you mean` |
| W0903 | **uncovered name**: the subject declares a member the roster lacks | the roster declaration, plus the subject's `at` |
| W0904 | a name literal that is no member of the expected roster | the literal, plus a `did you mean` |
| W0905 | a name literal with no expected type | the literal |
| W0906 | an unknown roster key, or an argument the subject has no roster for | the clause |
| W0907 | **uncovered roster**: a required roster no declaration covers | the header line |
| W0908 | a member's type does not fit the subject's shape | the member |
| W0909 | conformance not established; evidence refused | the header line |
| W0910 | a duplicate or near-duplicate spelling in one roster | the second member |
| W0911 | a lane derivation that is not total, not injective, or yields a reserved word | the binding line |

`W09xx` is unused today (grep of `rust/warrant-grammar/src` and `code/specs`).
Every conformance diagnostic has a span. A diagnostic with no span is a test
failure.

## 10. Limits and security

* At most 256 roster declarations and 4,096 name-literal members in a
  document (W0602, the existing budget code). The document limits of VER04 §2
  are unchanged.
* Conformance work is linear in members; suggestion work is bounded by 4,096
  candidates of at most 128 bytes each, and is skipped (no suggestion, still
  an error) past a recorded step budget.
* The rosters file is untrusted input: bounded reader, no path in it is ever
  opened (`at` and `sources[].path` are text for messages only), and a path
  that is not plain relative is refused.
* **CWE map.** CWE-20: the bounded reader and its refusals. CWE-209: fixed
  error text for a bad rosters file. CWE-400/770: the caps above. CWE-116: a
  diagnostic prints a spelling only after the name-literal character class has
  admitted it, so no control byte reaches a terminal. Not covered: a subject
  tool that lies about its rosters; the rosters file is as honest as the tool
  that wrote it, which is why UI94 keeps that tool independent of the checker.

## 11. Acceptance tests

Nothing below exists yet. Each row is a test that must fail before its slice
and pass after it.

### 11.1 Syntax and compatibility

| # | Test |
|---|---|
| A1 | `tests/v0_compat.rs` passes unchanged: every committed document hashes as before and every adopter's evidence regenerates byte for byte. |
| A2 | Syntax corpus `warrant-syntax-v2-names`: positive cases for every form of 4.2; negative cases for an empty literal, 129 bytes, a space, a quote, a backslash, a non-ASCII byte, `n"x"` in a v1 document, `of` on an `error`, a one-constructor variant without a clause. Each with its code and span. |
| A3 | Lexer pins: `s.n"a-b"` is one `QNAME_LITERAL`; `n - 1` and `n"x"` lex differently; `b"00"`, `t"x"` and `n"x"` each give their own token. |
| A4 | `regenerate --check` passes with `record` and `variant` in `warrant.grammar`, and the guarded parser's v1 behaviour is unchanged on the whole v1 corpus (slice X1). |
| A5 | The Rust and the generated TypeScript front ends accept and refuse the same fixtures with the same subtree witnesses (VER37 §3.7). The Go front end is layout-only (VER04z) and must give the same layout tokens for the new fixtures. |

### 11.2 Checker

| # | Test |
|---|---|
| A6 | One golden per diagnostic W0901 to W0911: minimal source, exact code, span and suggestion. A registry test matches exhaustively on the diagnostic enum, so a new code without a golden does not build. |
| A7 | Expected-type resolution: every position of rule T3 has a positive case; a literal with no expected type is W0905; the same spelling in two rosters resolves by type. |
| A8 | Exhaustiveness and domains of a roster variant equal those of the v1 variant obtained by renaming its constructors (a differential test over the corpus). |

### 11.3 Conformance

| # | Test |
|---|---|
| A9 | **The typo-mutation property test.** For every name literal in a fixture corpus (the three UI95 pilots in v2 form, plus the second adopter's document) and every single edit (delete, insert, substitute, transpose, case flip, `-` to `_`), conformance is refused with a span on that literal, **or** the edited spelling is itself a member of the same roster. The same for every member of every rosters file. Survivors must be zero. |
| A10 | **Per-check negative control.** With each one of the four checks of section 3 left out of `ConformanceChecks`, A9 must fail with at least one survivor of that check's kind. |
| A11 | Comparison mutants are each killed by a named test: case-insensitive compare, prefix match, `-`/`_` folding, "skip a roster the subject file omits", "treat an unreadable rosters file as empty". |
| A12 | Fault simulation on the rosters file, through the injected reader: missing, truncated, oversized, invalid UTF-8, unsorted, duplicate member, an I/O error part-way. Each gives a fixed error; none gives "conforms". |
| A13 | Fuzz targets: the name-literal lexer, and the `warrant-rosters/1` reader. No panic, bounded work, every span inside the input. |
| A14 | Evidence generation for a document with a roster clause and no `rosters_sha256` is W0909; with a stale digest, `--check` fails. |

### 11.4 Adopters

| # | Test |
|---|---|
| A15 | The three UI95 pilot documents, rewritten from their v1 stand-ins to v2 name literals by a mechanical rewrite, check and conform; their generated evidence equals the stand-in evidence modulo member names. The pad constructors are gone. |
| A16 | One non-Mosaic document adopts a roster (X5): the recommendation is `cli-builder`, whose flag and command names are hex bytes today. Without this test the feature is a Mosaic dialect by another name, and it is not accepted. |

## 12. Slices

| Slice | Content | Size |
|---|---|---|
| X0 | Errata pass on this text against the then-current `warrant-grammar`; fix names; confirm `W09xx` and `VER04aa` are still free | small |
| X1 | Move `record` and `variant` into `warrant.grammar`; behaviour unchanged (A4) | medium |
| X2 | Tokens, parser and checker rules T1 to T8 (A2, A3, A6, A7, A8). Depends on the `v2` header of VER04l T1-S0, or lands it | medium |
| X3 | `warrant-rosters/1` reader and `check_conformance` (A9 to A13) | medium |
| X4 | Manifest field, W0909, `--check` (A14); lane derivations and W0911 | medium |
| X5 | Second adopter (A16), then the pilot rewrite (A15) | small each |
| X6 | TypeScript front end agreement (A5) | medium |

X3 does not depend on X2: the conformance engine can run first against the
`--| [VER04aa]` lines of the pilot files (UI95 brick W1), so the two-way check
is live before the syntax is.

## 13. Amendments to other specifications

| # | Spec | Amendment |
|---|---|---|
| A1 | VER04j §4.1 | `record` and `variant` gain `member_name` and the optional roster clause; a variant with a clause may have one constructor |
| A2 | VER04l §2.2 | `spelling` and `members` join the v2 reserved names; `n"…"` joins the literal token class |
| A3 | VER04r | a named-constructor tag for the corpus; depends on `ir.data` (S11) |
| A4 | VER04h §8, VER04i §8 | `rosters_sha256` in the manifest; the `names:` report line |
| A5 | VER37 §3.7 | the two tokens and the grammar rules in the generated TypeScript front end |
| A6 | `code/grammars/warrant/README.md` | the new tokens and rules |

## 14. Open questions

| # | Question | Recommendation |
|---|---|---|
| Q1 | Is `VER04q` held for something? | Use `VER04aa`. If `q` is free and the owner prefers it, the rename is mechanical. |
| Q2 | Should a name literal allow non-ASCII or spaces (a JSON key with a space)? | No, for now. No adopter needs it, and it reopens VER04l's hidden-character problem. |
| Q3 | Should a v1 document be allowed to carry rosters, to avoid waiting for `v2`? | No (X6). The `--|` lines and the stand-in rule of UI95 cover the interval, and they are checked. |
| Q4 | Should error cases carry spellings such as `SM-001`? | Later, with VER37's numbered codes (W3702), so that there is one rule for codes. |
| Q5 | Should `of` also apply to an `op` list (the subject's operation names)? | Not here: VER04 §6 bindings already tie operations to exports. |

## 15. What was run for this document

Against the worktree at `6f9395c7c8d` (a merge of `origin/main` at
`bc991ac5fb1`), with a scratch driver that makes the same four calls as
`check_document` in `rust/warrant-grammar/tests/v0_compat.rs`:

| Probe | Result |
|---|---|
| `variant E = A` in a v1 document | `PARSE FAIL W0001`: a one-member roster has no v1 form |
| `record P()` | `PARSE FAIL W0001` |
| `Tag.Column` for a variant constructor | `W0202 UnboundName`: constructors cannot be qualified |
| `map(range(n), f(s))` | `W0202 NotYetImplemented("map")` (VER04k WX-D2) |
| the three pilot documents in their v1 stand-in form | parse and check: 115, 115 and 107 declarations; 11, 14 and 13 model-only examples evaluate true |
| the prototype conformance check on the pilots' `--| [VER04aa]` lines | pass; 23 of 23 negative controls caught (UI95 Appendix A) |

Not run: every form of section 4, because no tool reads it.

## 16. Change record

- **2026-12-25, r1.** First draft, written with UI95.
