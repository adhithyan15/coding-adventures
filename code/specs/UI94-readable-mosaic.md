# UI94 — Readable Mosaic: no typo can pass, and a layout reads at a glance

**Status:** Accepted, 2026-12-25. The owner approved every §10
recommendation (Q1 to Q11). Nothing here is implemented yet.
**Tracked by:** [#22260](https://github.com/adhithyan15/coding-adventures/issues/22260)
(Mosaic backlog).
**Builds on:** [UI13](UI13-mosmodel.md) (`.mil`), [UI14](UI14-moslayout.md)
(`.mll`), [UI15](UI15-mosstyle.md) (`.msl`), [UI29](UI29-primitive-kernel.md)
(kernel, `If`/`For`, expressions), [UI34](UI34-moslayout-pkg-reference-syntax.md)
(package references), [UI49](UI49-mosstyle-slot-states.md) (`one-of` states),
[UI92](UI92-mosaic-verified-building-blocks.md) (the verified-blocks plan),
[VER00](VER00-verified-shipping-program.md) §3, §5 and §7 (the evidence bar).
**Coordinates with:** the `mosaic-expr` series, #22332 to #22343. The
expression syntax in §5.6 is the one #22332 implements (§7.2).
**Supersedes, once migrated:** UI14's `slot:` / `emit:` value prefixes, UI29
§3.4's kebab/camelCase aliasing and its "which bare NAMEs are literals" rule,
UI34 §2's inline `pkg::P::C` form.
**Evidence:** probes run against `mosaic-compile` at `c8ea65c96e6`
(Appendix D). Every "today" claim below is one of those probes or a count over
the repository at that commit.

---

## 1. Why this exists

Two bars, in this order.

1. **No typo can ever pass.** The owner has lost a great deal of time to bugs
   that turned out to be a misspelled name. Every name a person writes must be
   checked against a declaration. A name nothing declares is a compile error
   that names the file, line and column and suggests the closest declared
   name. Nothing is silently ignored or dropped.
2. **Readable at a glance.** Someone who has never seen Mosaic should be able
   to look at a layout and say what it does.

They are one problem. Today the *reader* cannot tell what a token means
without knowing a table, and for the same reason the *compiler* cannot tell a
typo from a legitimate name.

## 2. What is wrong today

| # | Finding | Evidence |
|---|---|---|
| W1 | Layouts are full of nested colons. | 2,272 `prop: slot: name` / `prop: emit: name` values in 128 `.mll` files (1,598 `slot:`, 674 `emit:`); 112 `each: slot:` and 111 `when: slot:` among them. |
| W2 | A bare name means three things. A loop variable, an enum literal (`axis: both`), or either one depending on the callee. | The resolver's "Which bare NAMEs are literals" table, `mosaic-package-resolver/src/lib.rs:5186`. The compiler needs the table. A person cannot hold it. |
| W3 | One name has two spellings. `selected-index` and `selectedIndex` both name the slot, and which one works depends on where you write it. | UI29 §3.4; #22419, #22428. `SegmentedControl.mll` carries a 6-line comment explaining why it must write `selectedIndex`. |
| W4 | A misspelled name in an expression compiles. | `If ( when: selindex == 1 )` with slot `sel-index`: exit 0, React output contains `selindex == 1`. |
| W5 | A misspelled prop compiles. | `HostButton ( lable: … )`, `HostButton ( onClik: emit: onClick )`, and at a call site `Button ( sise: "md", onClik: emit: onGo )`: all exit 0, the binding is dropped (#22278). |
| W6 | A misspelled `one-of` value compiles. | `Button ( variant: "primray" )` and `Button ( variant: primray )`: exit 0. `If ( when: variant == "primray" )`: exit 0. |
| W7 | A misspelled style property or value compiles. | `bakground : "#fff"` is emitted as `bakground: "#fff"`. `font-weight : blod`, `color : "#ggg"`, `display : flx`, `padding : 4xp` (emitted as `"4 xp"`): all exit 0. |
| W8 | Checkable values hide in strings. | 2,436 colours are written as quoted strings (`"#dee2e6"`) against 182 as colour literals. `"solid"`, `"center"`, `"uppercase"`, `"980px"` are strings too. Nothing can check a string. |
| W9 | A misspelled type compiles. | `slot label : txt ;`, `slot n : nubmer ;`, `list<txet>`: exit 0 (read as a named type nobody declares). |
| W10 | A misspelled file name or flag compiles. | `C.tuch.mll` is compiled as a layout variant called `tuch`. `C.lihgt.msl` is ignored. `--theme drak`: exit 0. |
| W11 | A misspelled fixture or manifest key compiles. | `--strict-fixtures` accepts `{"lable": "x", "variant": "primray", "off": "yes"}`. `licence = "x"` under `[package]`: exit 0. |
| W12 | Types are not checked. | `label : slot: <a bool slot>`, `disabled : "true"`, `onClick : slot: label`, a prop written twice: all exit 0. |
| W13 | A backend may drop what it cannot express. | The HTML emitter drops `checked:`, `disabled:` and `a11y-label` expressions (#22327). `HostSwitch` is accepted by the compiler and refused by every emitter (#22280). An unknown tag is caught only by each emitter, one at a time. |
| W14 | No diagnostic carries a line or a column. | Every error in Appendix D. The best one gives a node path (`Column[root] > For#1 > HostButton[btn]`). |
| W15 | Expressions are pasted as text into generated code. | #22273. The kebab spelling emits `selected - index`, a subtraction. |

What already works and stays: an unknown `slot:` or `emit:` reference, an
unknown loop variable, an unknown part in `.msl`, an unknown state, an unknown
design token, a duplicate slot or part, and a bad `axis:` value are all
refused today. They gain positions and suggestions (§3.3).

## 3. R1: no typo can pass

### 3.1 The rule

> **R1.** Every name a person writes in a Mosaic source is either a
> *declaration* or a *use*. Every use must resolve, by exact spelling, to
> exactly one declaration of the right kind that is in scope at that point,
> and the value written there must have the type the declaration requires.
> A use that does not is a compile error at that file, line and column. No
> stage after the check may meet a name it does not know: there is no
> "ignore", "filter", "fall back" or "pass through" path for names.

Four consequences make the rule checkable.

- **R1.1 One spelling.** A name has one spelling, the declared one. There is
  no aliasing and no case folding anywhere (§5.1).
- **R1.2 Closed rosters.** Anything the kernel defines (primitives, their
  props, events, enum values, style properties, units, built-in states,
  manifest keys) is a closed list in one place. Anything a person defines is
  declared in a `.mil`, a manifest, or a `for`.
- **R1.3 Strings are only text.** A quoted string is legal only where the
  declared type is free text. Nothing ever looks inside a string for a name
  (§3.4).
- **R1.4 Nothing is dropped.** A construct a backend cannot express is a
  compile error for that backend or a recorded, gated degradation (§3.5).

**The limit, stated plainly.** R1 guarantees that a name *nothing declares*
cannot pass. A typo that happens to spell *another declared name of the same
kind and type* is, to any compiler, a different correct program. §3.6 shrinks
that hole; §10 Q5 asks how far.

### 3.2 Every kind of name

"Today" is the probe result: **passes** means exit 0 with no diagnostic.

| # | Kind of name | Written in | Declared by | Today | Error |
|---|---|---|---|---|---|
| N1 | Kernel primitive tag (`Column`, `HostButton`) | `.mll` | the kernel roster (one enum; §4.4) | caught per emitter, no position; two rosters drift | `unknown-tag` |
| N2 | Component tag, same package | `.mll` | `[components].exports` and `<Name>.mil` | caught per emitter, no position | `unknown-tag` |
| N3 | Component tag, other package | `.mll` `use` line | that package's `exports` | caught, no position | `unknown-export` |
| N4 | Package name | `.mll` `use` line | `[dependencies]` of this manifest | caught, no position; two spellings tried | `unknown-package` |
| N5 | Kernel prop (`label`, `placeholder`) | `.mll` | the primitive's prop roster | **passes** (W5) | `unknown-prop` |
| N6 | Kernel event (`onClick`, `onChange`) | `.mll` | the primitive's event roster | **passes** (W5) | `unknown-event` |
| N7 | Slot of a mounted component | `.mll` call site | the callee's `.mil` | **passes**, binding dropped (W5) | `unknown-slot` |
| N8 | Event of a mounted component | `.mll` call site | the callee's `.mil` | **passes**, binding dropped (W5) | `unknown-event` |
| N9 | Own slot, as a value or in an expression | `.mll` | own `.mil` | caught as `slot: x`; **passes** in an expression (W4) | `unknown-name` |
| N10 | Own event (right of `->`) | `.mll` | own `.mil` | caught, no position | `unknown-event` |
| N11 | Loop variable | `.mll` | an enclosing `for` | caught, node path only | `unknown-name` |
| N12 | Enum value of a kernel prop (`.horizontal`, `.heading`) | `.mll` | the prop's value roster | caught for the 8 listed props only | `unknown-value` |
| N13 | `one-of` value | `.mll` call site and comparison, fixture, `.msl` state | the slot's `one-of` list | **passes** in `.mll` and fixtures (W6, W11); caught in `.msl` | `unknown-value` |
| N14 | Part, marked in `.mll` | `.mll` `#part` | itself (a declaration) | duplicate caught | `duplicate-part`, `unstyled-part` (§3.6) |
| N15 | Part, styled in `.msl` | `.msl` `part x` | a `#x` in the component's `.mll` | caught, no position | `unknown-part` |
| N16 | Sub-part (`sheet/cell`) | `.msl` | the primitive's sub-part roster (UI27 §5) | not checked | `unknown-sub-part` |
| N17 | Style property (`background`) | `.msl`, `transition` | the style-property roster | **passes**, emitted (W7) | `unknown-style-property` |
| N18 | Style keyword value (`bold`, `solid`) | `.msl` | the property's value domain | **passes** (W7) | `unknown-value` |
| N19 | Colour | `.msl` | the colour literal grammar, a token, or a named colour | **passes** as a string (W7, W8) | `bad-colour` |
| N20 | Length, duration, unit | `.msl` | the unit roster | **passes** (`4xp`) | `bad-unit` |
| N21 | Design token (`$opacity-disabled`) | `.msl` | the token palette | caught, no position | `unknown-token` |
| N22 | State (`hover`, `primary`, `disabled`) | `.msl` | built-in roster, or a `one-of` value or `bool` slot of the `.mil` | caught, no position | `unknown-state` |
| N23 | Slot or payload type (`text`, `number`) | `.mil` | the type roster | **passes** (W9) | `unknown-type` |
| N24 | Slot, event, payload-parameter name | `.mil` | itself (a declaration) | duplicate caught | `duplicate-name`, `bad-name-shape` |
| N25 | Header name (`component X`, `layout X`, `style X`) | all three | the file stem | mismatch caught for `style` | `header-mismatch` |
| N26 | File stem (`Accordion.`) | file name | `[components].exports` | missing file caught; an extra file **passes** unseen | `unclaimed-file` |
| N27 | Theme (`.light.msl`, `--theme`) | file name, CLI | `[themes]` in the manifest | **passes** (W10) | `unknown-theme` |
| N28 | Form factor (`.touch.mll`, `--variant`) | file name, CLI | `[layouts]` in the manifest | **passes** (W10) | `unknown-variant` |
| N29 | Manifest table and key | `mosaic-package.toml` | the manifest schema | partly: `licence` **passes** (W11) | `unknown-manifest-key` |
| N30 | Fixture key | `*.stories.json` | the component's slots | **passes** (W11) | `unknown-slot` |
| N31 | Fixture value | `*.stories.json` | the slot's type | **passes** (W11) | `type-mismatch`, `unknown-value` |
| N32 | Story name | `*.stories.json` | itself (a declaration) | not checked | `duplicate-name` |
| N33 | Degradation-ledger entry (component, backend, construct) | `mosaicbook-degradations.json` | exports, the backend roster, the capability matrix | not checked here | `unknown-ledger-entry` |

Outside this table: text inside comments and inside quoted strings. Host code
that drives a component is checked by its own compiler against the generated
typed interface; that boundary is UI92's, not this spec's.

### 3.3 What an error looks like

Every diagnostic has the same six parts: file, line, column, a stable code,
one sentence, and a suggestion.

```text
Accordion.mll:6:9: error[unknown-prop]: `HostButton` has no prop `lable`.
  |
6 |         lable: header,
  |         ^^^^^
  help: did you mean `label`?
  note: `HostButton` props are: label, disabled, selected, a11y-label.
```

(The prop list in the note is illustrative; the real one comes from the
roster built in brick B4.)

- **Suggestion.** The closest name of the same kind that is in scope, by
  Damerau-Levenshtein distance, when the distance is at most
  `max(1, length / 3)`. Up to three on a tie. A kebab/camel or case variant of
  a declared name always suggests that name.
- **Note.** When there are eight or fewer candidates, list them.
- **All errors, not the first.** The check reports every bad name in the
  package in one run, up to a bound (default 100), in file and line order.
- **Positions are a contract.** A diagnostic with no span is itself a test
  failure (§4.3).

### 3.4 Strings never hide a checkable thing

1. A `"…"` literal has type `text`. It is accepted only where the declared
   type is `text`: a `text` slot, a kernel prop of type `text`, a
   `font-family` value, a `text` fixture.
2. Every closed-domain value has its own literal form, and that form is the
   only one accepted there: `.primary` for an enum or `one-of` value, `#dee2e6`
   for a colour, `12px` for a length, `true` for a bool, `$name` for a token.
   `variant: "primary"`, `disabled: "true"` and `color: "#dee2e6"` are
   `type-mismatch` errors that suggest the right form.
3. No stage parses a string for meaning. A string compared to a `one-of`
   slot (`variant == "primary"`) is a `type-mismatch`.
4. `.msl` values that are genuinely free-form today (20 `box-shadow` strings,
   4 `transform: "rotate(45deg)"` strings) get the one explicit escape: `unchecked "…"`. Each
   use is counted by a shrink-only ratchet and listed in the build report. It
   cannot be used for a property whose domain is closed (§10 Q6).

### 3.5 A backend never drops

The kernel roster (§4.4) has one cell per *primitive × prop × backend* and
per *style property × backend*. Each cell is exactly one of:

| Cell | Meaning | Build behaviour |
|---|---|---|
| `native` | the backend expresses it | emitted |
| `degraded(id)` | a documented approximation | emitted, recorded in `mosaic-degradations.json`, refused by `--profile native-complete` |
| `unsupported` | cannot be expressed | compile error `unsupported-on-backend` naming the construct, its position and the backend |

There is no fourth outcome. Each emitter matches the roster enum with no
wildcard arm, so a new primitive or prop does not build until every backend
has chosen a cell. #22327 (HTML drops three expression props) and #22280
(`HostSwitch`) each become a cell that must be `native` or an error.

### 3.6 Rules that shrink the residual hole

A typo can still land on another declared name. These rules remove the common
cases.

- **No shadowing.** A `for` variable may not have the name of a slot of the
  component, nor of an enclosing `for` variable (`shadowed-name`). Today the
  loop variable silently wins. With no shadowing, a bare name has one meaning
  wherever it appears in a file.
- **Types.** A use must have the type the position requires. `rows` where
  `row` was meant is usually a `list` where a `text` is needed.
- **Both directions for parts.** A `part x` in `.msl` with no `#x` in the
  layout is `unknown-part`. A `#x` in a layout with no `part x` in a theme
  file of that component is `unstyled-part`. Write `part x { }` to say
  "deliberately unstyled". A node that needs no style needs no mark.
- **Both directions for declarations.** A slot or event that no layout
  variant uses is `unused-declaration`. A `one-of` value is exempt (it may
  exist only for the host).
- **No duplicate props.** Writing a prop twice on one node is
  `duplicate-prop`.
- **Near names.** Two names of the same kind and type in one scope that are
  one edit apart are `near-names` (§10 Q5).

## 4. How R1 is proved

The bar is VER00's: unit tests, property tests, fuzzing, fault simulation,
and exhaustive or solver checks wherever a roster is finite. No Mosaic crate
uses `test-bootstrap`'s engines today; the first brick adds the dependency.

### 4.1 The typo-mutation property test (E3)

> **Claim T.** For every name occurrence *o* in the repository's Mosaic
> sources, and every single edit *e* of *o*, compiling the package with only
> that edit applied either **(a)** is refused with a diagnostic whose span
> covers *o* and whose code is one §3.2 allows for *o*'s kind, or **(b)**
> the edited text is itself a name declared, in scope and type-correct at
> that position.

| Part | Definition |
|---|---|
| Sources | all 122 `.mil`, 128 `.mll`, 189 `.msl`, 54 `mosaic-package.toml`, 61 `*.stories.json`, and the name segments of every such file name |
| Occurrence | every token of kinds N1 to N33, uses and declarations |
| Edits | delete one character; insert one of `[a-z0-9-]` at any position; substitute one character; transpose two adjacent characters; flip the case of one letter; kebab to camelCase and back; `-` to `_` |
| Oracle for (b) | an independent *roster extractor*: a small, separate program that lists the declared names per scope from the sources. It shares no code with the checker. |
| Mutating a declaration | must be refused at one of its uses, or as `unused-declaration`, or as `header-mismatch` |
| Vacuity checks | the occurrence count per kind is at least a committed floor; a regex count over the raw text agrees with the token count; every diagnostic code is produced at least once |
| Reported | mutants refused, mutants that hit case (b) (listed, by pair), survivors (must be zero) |

**Scale.** A 12-character name has about 950 single edits. The run uses a
check-only mode (no emit). Per PR: every delete, transpose, case flip and
kebab/camel edit for every occurrence, plus a seeded sample of inserts and
substitutions, plus the full edit set for files the PR touches. Nightly: the
full set. The budget is measured in brick B2 and committed; a run that
exceeds it fails, it does not skip.

**It starts as a ratchet.** The harness lands early (B2) in report mode with
a committed count of survivors per kind. Each later brick lowers the count in
the same change. When a kind reaches zero it becomes blocking for that kind.
The scoreboard for this whole spec is that table reaching zero.

### 4.2 Negative controls

A test that cannot fail proves nothing.

- **Per-check control.** The checker takes its set of checks as a parameter
  (dependency injection, no global switch). For each check, the mutation test
  is run with that one check left out and **must fail**, with at least one
  survivor of that check's kind. A check whose removal changes nothing is
  either dead or untested, and that is a failure.
- **Comparison mutants.** Hand-written mutants of the name comparison
  (case-insensitive compare, prefix match, kebab/camel folding, "skip if the
  callee failed to load") are each killed by a named test.
- **Oracle control.** The roster extractor is tested against a package with a
  known declared set.

### 4.3 Unit tests (E1)

One golden test per diagnostic code: a minimal source, the exact message,
line, column, suggestion and note. A registry test matches exhaustively on
the diagnostic enum, so a new diagnostic without a golden does not build.
Each probe in Appendix D becomes a failing-first test.

### 4.4 Exhaustive and solver checks (E5)

Each of these is over a finite roster, so it is checked completely.

| Claim | Method |
|---|---|
| The capability matrix is total: every primitive × prop × backend and style property × backend has a cell. | exhaustive `match`, plus an enumeration test over the product |
| Every prop and style property has a declared type and, if closed, a value roster. | enumeration |
| The lexical shapes of the name kinds are pairwise disjoint (§5.1), so no token can be read as two kinds. | automata intersection is empty, by SAT over bounded lengths |
| The kebab to target-identifier mapping is injective per backend and never yields a reserved word of that target. | proof for the mapping; enumeration over each target's reserved-word list and every declared name |
| The suggestion is always a candidate in scope and within the distance bound. | property test; exhaustive over names up to length 4 |
| The `.mll` grammar is LL(1) and unambiguous. | the grammar tool's conflict check, blocking |
| `parse(print(e)) == e` for expressions. | #22332's property test, plus exhaustive over all expressions of depth ≤ 3 on a 4-name alphabet |
| Every state in a `.msl` resolves to exactly one owner (built-in, `one-of` value, or `bool` slot). | enumeration per component (UI49 §4.1 collisions) |

### 4.5 Fuzzing (E4)

Targets: the three lexers and parsers, the manifest reader, the fixture
reader, the checker, and (with #22332) the expression parser.

- **Total.** Any byte string yields a tree or a list of positioned
  diagnostics. Never a panic.
- **Bounded.** Depth, token count, diagnostic count and output size have
  stated limits; past a limit the answer is a `limit-exceeded` diagnostic.
- **Positions are real.** Every span lies inside the input and on a character
  boundary.
- Seeds: the whole repository corpus, mutated with `fuzz.rs`
  (`mutate_sequence`, `splice`, `boundary_insert`), and a grammar-aware
  generator built on `pbt.rs` `Gen`. Crashes are deduplicated with
  `crash_signature` and committed as regression inputs.

### 4.6 Fault simulation

Mosaic is built on unreliable things, so the checker is tested against them,
not only against bad names.

- **Files.** The checker reads files only through an injected file capability
  (the `PackageSource` port, UI92 B3). Fault plans inject a missing `.msl`, an
  unreadable manifest, a truncated or oversized file, invalid UTF-8, an I/O
  error part-way through a read, and a directory where a file is expected.
  Each must produce a positioned diagnostic and never a silent fallback. The
  `lihgt` and `drak` probes are this class.
- **Stack.** Every parser and the checker run on a 1 MiB thread in a child
  process (a small-stack harness in the Rust `test-bootstrap`, tracked under [#22650](https://github.com/adhithyan15/coding-adventures/issues/22650)). Input nested past each stated
  limit must give `limit-exceeded`, never an abort.
- **Memory.** Under the fuzz engine's allocation ceiling ([#22650](https://github.com/adhithyan15/coding-adventures/issues/22650) §4), a hostile
  source must give `limit-exceeded`, never an out-of-memory abort.
- **Time.** Under the fuzz engine's step budget, no input may make the checker
  or the mutation harness hang.
- **Partial packages.** A dependency that fails to load must not make the
  checker skip names that refer to it ("skip if the callee failed to load" is
  one of §4.2's comparison mutants). Its uses are reported as unresolved.

## 5. R2: the readable surface

### 5.1 One spelling per name, and the shape tells the kind

| Kind | Shape | Example | Why |
|---|---|---|---|
| Component and primitive | PascalCase | `HostButton`, `Accordion` | already universal |
| Slot, prop, part, loop variable, state, enum value, style property, package | lower kebab-case | `selected-index`, `accordion-header` | all 1,201 slot declarations already are; `.msl` is CSS-shaped; no shift key |
| Event | `on` + PascalCase | `onClick`, `onToggle` | all 504 event declarations already are; it is every target platform's handler convention |
| Reserved words | lower-case | `if`, `else`, `for`, `in`, `at`, `use`, `from`, `as`, `insert`, `true`, `false` | cannot be used as names |

The three shapes are disjoint, so a reader (and the lexer) knows the kind of
a name from its form: a capital first letter is something that draws, `on…`
is something that fires, everything else is data or style.

**Why kebab, not camelCase.** The language has no arithmetic (UI29 §3.3), so
`-` is never an operator and `selected-index` is one token. The `selected -
index` bug (W15) is not caused by kebab-case; it is caused by pasting source
text into JavaScript. The typed AST (#22332) ends that. Keeping kebab changes
zero declarations. Moving to camelCase would rewrite every slot, part and
style property and make `.msl` unlike CSS.

**One spelling, enforced.** A declaration of the wrong shape is
`bad-name-shape`. A use in any other spelling is an error that suggests the
declared one. Each backend derives its own identifier (`selectedIndex`,
`selected_index`) from the declared name by one function (§4.4); a person
never writes the derived form.

### 5.2 The six rules of form

| Rule | Form | Replaces |
|---|---|---|
| F1 A bare name is always something in scope: a slot or a loop variable. | `label: header` | `label: slot: label`, and the literal table |
| F2 A literal looks like a literal. | `"text"`, `12`, `true`, `.heading` | bare `heading`, `"primary"` |
| F3 A value uses `:`. An event uses `->`. | `onClick -> onToggle` | `onClick: emit: onToggle` |
| F4 A style part is marked with `#`. | `Text #accordion-body` | `Text [ accordion-body ]` |
| F5 Control flow is lower-case and has no parentheses or keys. | `if vertical { }`, `for option at i in options { }` | `If ( when: slot: vertical )`, `For ( each: slot: options, as: option, index: i )` |
| F6 A package is named once, at the top. | `use EmptyState from mosaic-pkg-toolkit` | `pkg::mosaic-pkg-toolkit::EmptyState` at every mount |

After these, a `.mll` has no nested colon anywhere. A colon always means
"this prop gets this value".

### 5.3 A node

```text
Tag  #part  ( prop: value, onEvent -> onOwnEvent )  { children }
```

Every piece but the tag is optional. Read aloud: "a `HostButton`, styled as
`accordion-header`, whose label is `header`; on click it fires `onToggle`."

### 5.4 Values

| You write | It is | Checked against |
|---|---|---|
| `title` | a slot or a loop variable | scope (N9, N11) |
| `rows[i]`, `row.cells` | index or field access on a name | scope, then type |
| `"New entry"` | text | the position must take `text` |
| `300`, `1.5`, `-1` | a number | the position must take `number` |
| `true`, `false` | a bool | the position must take `bool` |
| `.heading`, `.primary` | an enum or `one-of` value | the position's value roster (N12, N13) |
| `i == selected-index`, `editing && !read-only` | an expression | each name, then operand types |

A leading dot was chosen for enum values because it is short, it cannot be
confused with a name or a string, and it is the form Swift readers already
know. The alternative is in §10 Q2.

### 5.5 Events

`onClick -> onToggle` reads "on click, fire `onToggle`". The left side must
be an event of the tag (N6, N8). The right side must be an event of this
component (N10). The two sides are checked against different rosters, and
neither can be mistaken for a value because of the arrow.

### 5.6 Expressions (the syntax #22332 implements)

Operators and precedence are UI29 §3.3's, unchanged: `||`, `&&`, `==` `!=`,
`<` `<=` `>` `>=`, `!`, then `.field` and `[index]`. Still excluded:
arithmetic, concatenation, ternary, calls. What changes is the primaries:

- the `slot: name` primary is removed (a bare name is the slot);
- `.name` is added (enum literal);
- `true` and `false` are reserved words, not names;
- a signed number literal is allowed (`-1`);
- redundant parentheses are no longer needed: `content: bodies[i]`.

Type rules: `==` and `!=` need both sides of one type; a `one-of` slot
compares only with a `.value` of its own list; `if` needs a `bool`, or a `text` or `list`
slot under the truthiness the kernel already gives them (`if journal-error`
is in use today). Comparing a slot with itself or a literal with a literal
is `constant-condition`.

### 5.7 Control flow

```text
if searching { … }
else if no-matches { … }
else { … }

for header at i in headers { … }
for option in options { … }
```

`else if` is new surface only: it lowers to the nested `Else { If … }` that
authors write by hand today (§7). `for x at i in xs` reads in English and
cannot be confused about which name is the index.

### 5.8 Imports and child content

```text
use SegmentedControl, RecordList, EmptyState from mosaic-pkg-toolkit
use Card as JournalCard from mosaic-pkg-card
```

`use` lines come before `layout`. The package must be a `[dependencies]` key,
spelled exactly as it is there (the resolver's second guess, with or without
`mosaic-pkg-`, is removed). A tag then resolves to exactly one of: an
imported name, a same-package export, a kernel primitive. Two candidates is
`ambiguous-tag`; `as` renames. An unused import is `unused-import`.

Authored children are placed with `insert content`, where `content` is a
`node` or `list<node>` slot. It replaces the bare `slot: content` child form.

### 5.9 `.mil`: three small changes

`.mil` reads well. It keeps its syntax.

1. **Shapes are enforced** (§5.1). A slot must be kebab, an event `onXxx`.
2. **Types are a closed roster** (N23): `text`, `number`, `bool`, `image`,
   `node`, `list<T>`, `one-of …`, or the name of a component this package
   exports or imports. `txt` is `unknown-type`, suggesting `text`.
3. **A `one-of` slot may have a default**, written as a declared value
   (`= .md`). This is what lets `Button` be used without restating `variant`
   and `size`. It depends on the unbound-slot decision
   ([mosaic-unbound-slot-semantics-v1](mosaic-unbound-slot-semantics-v1.md)
   §7) and is listed here only so the literal form is settled.

### 5.10 `.msl`: values become typed

`.msl` keeps `style X { part x { prop: value; state s { … } } }`.

1. **Properties are a closed roster** (N17). 66 distinct properties are in
   use today; the roster starts as exactly those, each with a value domain
   and a per-backend cell.
2. **Each property has one value domain**:

   | Domain | Literal | Example |
   |---|---|---|
   | colour | `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, a named colour, or a token | `#dee2e6`, `transparent`, `$color-border` |
   | length | number, or number + unit from `px % em rem vh vw` | `12`, `980px`, `100vh` |
   | duration | number + `ms` or `s` | `80ms` |
   | number | number | `500`, `0.4` |
   | keyword | one of the property's listed words | `bold`, `solid`, `center` |
   | text | string | `font-family: "system-ui"` |

3. **A quoted colour, length or keyword is an error** (§3.4). The 2,436
   quoted colours are rewritten to colour literals by the migration (§8).
4. **Named colours and keywords are bare here**, not dotted. A `.msl` value
   position never holds a name in scope (tokens carry `$`), so there is
   nothing for a bare word to be confused with. This keeps `.msl` reading as
   CSS.
5. **States** stay as they are (already checked). Parts are checked in both
   directions (§3.6).

### 5.11 Files and the manifest

- The manifest gains two lists: `[themes] names = ["light", "dark"]` and
  `[layouts] variants = ["desktop", "touch", "compact"]`.
- Every file in `src/` with a Mosaic extension must be exactly
  `<Export>.mil`, `<Export>[.<variant>].mll`, `<Export>[.<theme>].msl` or
  `<Export>.stories.json`. Anything else is `unclaimed-file`,
  `unknown-theme` or `unknown-variant`, with a suggestion.
- `--theme` and `--variant` must name a declared value.
- Every manifest table and key is in a closed schema. An unknown one is
  `unknown-manifest-key` with a suggestion (`licence` → `license`).
- A new key says which syntax the package is written in:
  `[package] edition = "2"`. It exists for the migration (§8) and is the only
  switch; a file never mixes the two syntaxes.

### 5.12 Grammar

The full delta is Appendix A. In summary, `moslayout.grammar` version 2:

```ebnf
file        = { use_decl } layout_def ;
use_decl    = "use" import { "," import } "from" NAME ;
import      = NAME [ "as" NAME ] ;
layout_def  = "layout" NAME "{" { item } "}" ;

item        = element | if_chain | for_loop | insert ;
element     = NAME [ PART ] [ "(" arg { "," arg } [ "," ] ")" ] [ "{" { item } "}" ] ;
arg         = NAME ":" expr            (* value *)
            | NAME "->" NAME ;         (* event *)
if_chain    = "if" expr block { "else" "if" expr block } [ "else" block ] ;
for_loop    = "for" NAME [ "at" NAME ] "in" expr block ;
insert      = "insert" NAME ;
block       = "{" { item } "}" ;

primary     = NAME | "." NAME | NUMBER | STRING | "true" | "false" | "(" expr ")" ;
```

New tokens: `PART = /#[a-z][a-z0-9]*(-[a-z][a-z0-9]*)*/`, `ARROW = "->"`,
signed `NUMBER`. An enum literal is `.` then a name where a value starts; a
`.` after a value is field access, so one token of look-ahead decides. Removed: `[ part ]`, the `slot:` and
`emit:` primaries, the shorthand prop, `pkg::P::C`, and the tags `If`,
`Else`, `For`. The grammar stays LL(1).

## 6. Four real components, before and after

Current text is copied from the repository. Comments are omitted on both
sides for space; the migration keeps every comment (§8.1). "Proposed" is the
final form. Between bricks B11 and B13 the author's parentheses are still
there (`content: ( bodies[i] )`), for the reason in §8.2.

### 6.1 Toolkit `Accordion`

Current (`Accordion.mll`):

```text
layout Accordion {
  Column [ accordion ] {
    For ( each: slot: headers , as: header , index: i ) {
      Column [ accordion-item ] {
        HostButton [ accordion-header ] (
          label : header ,
          onClick : emit: onToggle
        )
        Text [ accordion-body ] (
          content : ( bodies[i] )
        )
      }
    }
  }
}
```

Proposed:

```text
layout Accordion {
  Column #accordion {
    for header at i in headers {
      Column #accordion-item {
        HostButton #accordion-header (label: header, onClick -> onToggle)
        Text #accordion-body (content: bodies[i])
      }
    }
  }
}
```

In the current text `headers` needs `slot:`, `header` must not have it, and
`bodies` has neither but needs parentheses. In the proposed text all three
are simply names.

Current (`Accordion.light.msl`, one part):

```text
  part accordion-item {
    padding      : 0 ;
    border-width : 1 ;
    border-color : "#dee2e6" ;
  }
```

Proposed (the colour is a colour, so `#dee2e` or `#dee2eg` is an error):

```text
  part accordion-item {
    padding      : 0 ;
    border-width : 1 ;
    border-color : #dee2e6 ;
  }
```

### 6.2 Toolkit `Button`

Current (`Button.mll`):

```text
layout Button {
  HostButton [ button ] (
    label : slot: label ,
    disabled : slot: disabled ,
    onClick : emit: onClick
  )
}
```

Proposed:

```text
layout Button {
  HostButton #button (label: label, disabled: disabled, onClick -> onClick)
}
```

`Button.mil` is unchanged. A consumer today writes
`pkg::mosaic-pkg-toolkit::Button ( variant : "primary" , size : "md" , … )`,
and `"primray"` compiles. Proposed:

```text
use Button from mosaic-pkg-toolkit
…
Button (label: save-label, variant: .primary, size: .md, onClick -> onSave)
```

`.primray` is `unknown-value`: "`Button.variant` has no value `primray`; did
you mean `.primary`?" The story fixture `"variant": "primary"` stays JSON and
is checked against the same list (N31).

### 6.3 Toolkit `SegmentedControl` (loops and `If`/`Else`)

Current (`SegmentedControl.mll`, the vertical half; the horizontal half is
the same with `Row [ segmented ]` and the `segmented-option` parts):

```text
layout SegmentedControl {
  Column [ segmented-root ] {
    If ( when: slot: vertical ) {
      Column [ segmented-vertical ] {
        For ( each: slot: options , as: option , index: i ) {
          If ( when: i == selectedIndex ) {
            HostButton [ segmented-vertical-option-selected ] (
              label : option ,
              selected : true ,
              disabled : slot: disabled ,
              onClick : emit: onSelect
            )
          }
          Else {
            HostButton [ segmented-vertical-option ] (
              label : option ,
              selected : false ,
              disabled : slot: disabled ,
              onClick : emit: onSelect
            )
          }
        }
      }
    }
    Else {
      Row [ segmented ] {
        …
      }
    }
  }
}
```

Proposed:

```text
layout SegmentedControl {
  Column #segmented-root {
    if vertical {
      Column #segmented-vertical {
        for option at i in options {
          if i == selected-index {
            HostButton #segmented-vertical-option-selected (
              label: option, selected: true, disabled: disabled, onClick -> onSelect
            )
          } else {
            HostButton #segmented-vertical-option (
              label: option, selected: false, disabled: disabled, onClick -> onSelect
            )
          }
        }
      }
    } else {
      Row #segmented {
        …
      }
    }
  }
}
```

The slot is `selected-index` everywhere. The file's "`selectedIndex`, not
`selected-index`" comment is deleted, because the trap it warns about is
gone.

### 6.4 A slice of `JournalApp` (a real app layout)

Current (`JournalApp.mll`, three excerpts in file order):

```text
        Row [ search-bar ] {
          HostInput [ search-input ] (
            value : slot: search-query ,
            placeholder : "Search" ,
            a11y-label : "Search entries" ,
            disabled : false ,
            onChange : emit: onSearchChange
          )
          If ( when: slot: searching ) {
            HostButton [ search-clear ] (
              label : "Clear" ,
              onClick : emit: onClearSearch
            )
          }
        }
        …
        If ( when: slot: has-on-this-day ) {
          Text [ on-this-day-title ] (
            content : "On this day" ,
            a11y-role : heading
          )
          pkg::mosaic-pkg-toolkit::RecordList (
            rows : slot: on-this-day-rows ,
            selected-key : slot: selected-key ,
            onSelect : emit: onSelectOnThisDay
          )
        }
        If ( when: slot: timeline-empty ) {
          pkg::mosaic-pkg-toolkit::EmptyState (
            title : "No entries yet" ,
            message : "Write your first entry, then save it. It is filed under today." ,
            action-label : ""
          )
        }
        Else {
          If ( when: slot: no-matches ) {
            pkg::mosaic-pkg-toolkit::EmptyState (
              title : "No entries match" ,
              message : "Every word must appear in an entry. Try fewer words, or Clear." ,
              action-label : ""
            )
          }
          Else {
            If ( when: slot: journal-empty ) {
              pkg::mosaic-pkg-toolkit::EmptyState (
                title : "No entries in this journal" ,
                message : "New entries you write while it is selected are filed here." ,
                action-label : ""
              )
            }
            Else {
              If ( when: slot: no-starred ) {
                pkg::mosaic-pkg-toolkit::EmptyState (
                  title : "No starred entries" ,
                  message : "Star an entry to keep it here." ,
                  action-label : ""
                )
              }
              Else {
                …the timeline…
```

Proposed:

```text
use SegmentedControl, RecordList, EmptyState from mosaic-pkg-toolkit

        Row #search-bar {
          HostInput #search-input (
            value: search-query,
            placeholder: "Search",
            a11y-label: "Search entries",
            disabled: false,
            onChange -> onSearchChange
          )
          if searching {
            HostButton #search-clear (label: "Clear", onClick -> onClearSearch)
          }
        }
        …
        if has-on-this-day {
          Text #on-this-day-title (content: "On this day", a11y-role: .heading)
          RecordList (
            rows: on-this-day-rows,
            selected-key: selected-key,
            onSelect -> onSelectOnThisDay
          )
        }
        if timeline-empty {
          EmptyState (
            title: "No entries yet",
            message: "Write your first entry, then save it. It is filed under today.",
            action-label: ""
          )
        } else if no-matches {
          EmptyState (
            title: "No entries match",
            message: "Every word must appear in an entry. Try fewer words, or Clear.",
            action-label: ""
          )
        } else if journal-empty {
          EmptyState (
            title: "No entries in this journal",
            message: "New entries you write while it is selected are filed here.",
            action-label: ""
          )
        } else if no-starred {
          EmptyState (title: "No starred entries", message: "Star an entry to keep it here.", action-label: "")
        } else {
          …the timeline…
        }
```

Four levels of nesting become one chain. `heading` (a literal) and
`searching` (a slot) no longer look alike.

## 7. R3: the same intermediate form

### 7.1 The boundary

```text
 .mil .mll .msl  manifest  stories
        │
        ▼
 ┌────────────────────────────────────────────┐
 │ FRONT END (this spec changes it)           │
 │ lexers, parsers, the R1 checker            │
 └────────────────────────────────────────────┘
        │  mosmodel Interface, moslayout LayoutNode tree
        │  (LayoutProp / LayoutPropValue), mosstyle sheet
        ▼        ◄── THE BOUNDARY: byte-identical before and after
 ┌────────────────────────────────────────────┐
 │ resolver, artifact builder, nine emitters  │
 │ (this spec does not change them)           │
 └────────────────────────────────────────────┘
```

The new syntax lowers to exactly the IR the old syntax produces:

| New surface | Existing IR (`moslayout-compiler`, `LayoutPropValue`) |
|---|---|
| `label: label` (a slot) | `SlotRef("label")` |
| `label: header` (a loop variable) | `Keyword("header")` |
| `a11y-role: .heading` | `Keyword("heading")` |
| `variant: .primary` at a call site | `String("primary")`, as the resolver's `one_of_literals` expects today |
| `disabled: true` | `Keyword("true")` |
| `placeholder: "Search"`, `pane-width: 300` | `String`, `Number` |
| `onClick -> onToggle` | prop `onClick` = `EmitRef("onToggle")` |
| `i == selected-index` | `Expr("i == selectedIndex")`: the checker resolves the name and prints the spelling the emitters consume today |
| `#accordion-body` | the node's part, and its `PartEntry` |
| `if c { }` / `else { }` / `else if d { }` | nodes tagged `If` / `Else` / `Else { If … }` |
| `for x at i in xs { }` | node tagged `For` with `each`, `as`, `index` |
| `use C from p` … `C ( )` | the node's package reference `(p, C)` |
| `insert content` | the child-mount node |

The emitters cannot tell which syntax a component was written in. That is the
whole of R3, and §8.2 tests it.

### 7.2 Coordination with `mosaic-expr` (#22332 to #22343)

That series replaces `Expr(String)` with a typed AST and moves the nine
emitters to it. It is the one planned IR change, and it is where the literal
table (W2) and the alias (W3) can finally be deleted rather than hidden. This
spec asks five things of it.

| # | Requirement on #22332 / #22333 | Why |
|---|---|---|
| X1 | The AST's concrete syntax is §5.6. `parse(print(e)) == e` is over that syntax. | one expression language, not two |
| X2 | A legacy reader for today's `Expr` text exists only as an adapter (used by the migration and by edition 1), not in the AST. | the old text can then be deleted in one place |
| X3 | Literals and names are different nodes: `Text`, `Number`, `Bool`, `Enum(value)`; `Slot(name)`, `Binding(id)`. No "keyword" node. No parenthesis node. | the meaning is in the tree, not in a table |
| X4 | Every node has a source span. Names are stored in their one declared spelling. | positions (§3.3); one spelling (§5.1) |
| X5 | #22333's scope checker *is* this spec's check for N9, N11, N12 and N13 inside expressions. One implementation, in one crate, called for prop values and for conditions alike. | two scope checkers would disagree, as the scope check and the substitution do today (#22419) |

**Order.** The two efforts interleave; neither waits for the whole of the
other (§8.3). Until #22343 lands, the front end prints `Expr` text for the
emitters as the table in §7.1 says. After it, the front end hands over the
AST and that printing step is deleted.

## 8. R4: migration

### 8.1 The rewriter

`mosaic-migrate` rewrites one package from edition 1 to edition 2. It works
on the parsed tree with spans and edits only the spans it must, so comments,
blank lines and alignment survive.

| Rewrite | Count today |
|---|---|
| `prop: slot: x` → `prop: x`; `prop: emit: e` → `prop -> e` | 2,272 |
| `[ part ]` → `#part` | about 1,270 nodes |
| `If` / `Else` / `For` → `if` / `else` / `for … at … in` | 149 / 52 / 89 |
| `Else { If … }` with nothing else in it → `else if` | where it applies |
| `pkg::P::C` → one `use` line and a bare tag | 75 mounts in 18 files |
| bare enum literal → `.value` | 8 kernel props (`KEYWORD_LITERAL_PROPS`) |
| call-site `"primary"` or `primary` on a `one-of` slot → `.primary` | every such site |
| camelCase alias in an expression → the declared kebab name | every such site |
| `.msl` quoted colour, length, keyword → the typed literal | 2,436 colours, plus the rest |
| manifest: add `edition`, `[themes]`, `[layouts]` | 54 |

Scope: **554 files** (122 `.mil`, 128 `.mll`, 189 `.msl`, 54 manifests, 61
story files). `.mil` and story files are checked, not rewritten.

The rewriter refuses a file it cannot rewrite with certainty, with a
position. Known cases needing a hand edit, to be counted in brick B9: a `for`
variable that shadows a slot (§3.6); a reserved word used as a name (none found: no slot, event or loop variable
is named `if`, `else`, `for`, `in`, `at`, `use`, `from`, `as` or `insert`; a
loop variable named `slot` appears 21 times and stays legal, because `slot`
is no longer a keyword in `.mll`); a `box-shadow` or `transform` string (§3.4).

### 8.2 The equivalence proof

> **Claim M.** For every component in the repository, for every theme and
> layout variant, the IR at the §7.1 boundary compiled from the migrated
> sources is byte-identical to the IR compiled from the original sources.

- Checked for all components, not a sample, in the PR that migrates them.
- A second, independent check: the emitted output of all nine backends is
  byte-identical before and after.
- **Parentheses.** Today's `Expr` text keeps the author's parentheses
  (`( bodies[i] )`). The rewriter keeps them, so the text is identical. They
  are removed by a formatter pass after #22343, when the IR is a tree and
  equality no longer depends on them (brick B13).
- **Exceptions are listed, never implied.** Two kinds are expected. A source
  that is wrong today in a way the migration fixes (a kebab name inside an
  expression, which emits a subtraction). And a `one-of` call-site value
  written bare today (`variant: primary`, a `Keyword`) rather than quoted (a
  `String`): both become `.primary`, which lowers to the `String` form, and
  the resolver already treats the two alike, so the nine-backend output is
  still identical. Each such site is listed in the PR with its
  before and after. The first kind is expected to be zero or close to it.
- **Not yet confirmed.** That the style IR holds `"#dee2e6"` and `#dee2e6`
  as the same value. Brick B10 checks it first. If they differ, that is a
  third listed kind, covered by the nine-backend check.
- **Negative control.** A rewriter with one rule deliberately broken (drop a
  part, swap `if` branches, rename one slot) must make Claim M fail.
- The rewriter is idempotent, and `migrate` then `check` is clean: both are
  property tests over the corpus and over generated layouts.

### 8.3 The bricks, in order

Each is one PR. "T" is the mutation test of §4.1; "ratchet" means the PR
lowers T's committed survivor count.

| # | Brick | Tests it lands with |
|---|---|---|
| B0 | This spec, with the §10 decisions recorded. Spec deltas to UI13, UI14, UI15, UI29 §3.4, UI34 §2. | none (spec) |
| B1 | `mosaic-diagnostics`: the positioned diagnostic type, codes, rendering, and the closest-name function. Adds the in-repo `test-bootstrap` as a dev-dependency. | golden per rendering; property: suggestion is a candidate within the bound; fuzz: total |
| B2 | The T harness and the roster extractor, in report mode, with the first committed survivor table. | the harness's own unit tests; vacuity floors; oracle control |
| B3 | Spans through the three compilers. Every existing error gains file, line, column and suggestion. | golden per existing error kind; fuzz: spans inside input; ratchet (location) |
| B4 | The kernel roster: one enum of primitives, props, events, types, value rosters; the capability matrix; `unknown-tag`, `unknown-prop`, `unknown-event`, `unknown-value`, `unsupported-on-backend`. Closes #22278(b)(c), #22280. | golden per code; exhaustive matrix; negative control per check; ratchet N1, N5, N6, N12 |
| B5 | Call-site checks: `unknown-slot`, `unknown-event`, `one-of` values, `duplicate-prop`, `type-mismatch` for prop values. Closes #22278(a), #22251 F2. | golden per code; negative controls; ratchet N7, N8, N13 |
| B6 | #22332 then #22333, built to X1 to X5. Names and types inside expressions. | #22332's own list; ratchet N9, N11 in expressions |
| B7 | Style roster and value domains: `unknown-style-property`, `bad-colour`, `bad-unit`, `unknown-value`, parts both ways, sub-parts. Folds in #22329(a). | golden per code; exhaustive per property; ratchet N14 to N20 |
| B8 | Files, manifest and fixtures: closed manifest schema, `[themes]`, `[layouts]`, `unclaimed-file`, fixture keys and values, `.mil` types and name shapes; fault simulation. | golden per code; fault-plan tests; ratchet N23 to N33 |
| B9 | Edition 2 grammar and parser for `.mll` and `.msl`, lowering to today's IR. Both editions accepted; `edition` selects. | grammar conflict check; parser fuzz; round-trip property; every §6 example as a golden; Claim M on hand-migrated fixtures |
| B10 | `mosaic-migrate` and the Claim M checker. | idempotence; Claim M negative control; refuses-with-position goldens |
| B11 | Migrate the packages, leaf to root, one PR per package or small group: `mosaic-std-*`, `mosaic-pkg-toolkit`, the other `mosaic-pkg-*`, then the nine apps. Edition 1 now warns (`deprecated-edition`). | Claim M and nine-backend byte identity in each PR; MosaicBook `--check`; T stays at its ratchet |
| B12 | Remove edition 1: its parser, the resolver's literal table and alias code, the second package spelling. T becomes blocking with zero survivors for every kind. | T at zero; negative controls for every check; the deleted code's tests are replaced, not dropped |
| B13 | After #22343: drop redundant parentheses with a formatter; equivalence is AST identity. | AST-identity check over the corpus |

B4 to B8 are valuable before any syntax changes: they close the typo holes
in today's files. A real typo found in the corpus by any brick is fixed in
its own small PR, with the diagnostic that found it quoted.

## 9. What this spec does not do

- It adds **no third-party dependency**. `mosaic-diagnostics`, the roster
  extractor, the mutation harness and `mosaic-migrate` depend only on crates in
  this repository; each brick's PR attaches `cargo tree` before and after.

- It does not change any emitter, the resolver's inlining, or a runtime.
- It does not add struct-typed slots. Positional rows such as `row[5]` (about
  140 uses) are a typo hole this spec cannot close; a follow-on spec does
  (§10 Q7).
- It does not decide unbound-slot semantics; it only fixes the literal form
  a default would use.
- It does not make event payloads explicit (§10 Q8).

## 10. Decisions (all recommendations accepted, 2026-12-25)

| # | Question | Decision | Trade-off |
|---|---|---|---|
| Q1 | **Part mark: `#name`, or the word `part name`?** | `#name`. | `#` is one character and reads as "this element's id", which is what a part is (unique per layout). `part name` matches `.msl` word for word and needs no symbol, but adds a word to about 1,270 nodes. |
| Q2 | **Enum literal: `.heading`, or something else?** | `.heading`. | Short, and cannot be a name or a string. A reader who has not seen Swift must learn it once. Quoting (`"heading"`) is the familiar alternative and is exactly the hole W8 describes. |
| Q3 | **Event binding: `onClick -> onToggle`, or `onClick: emit onToggle`?** | The arrow. | The arrow makes events a different shape from values, so the two rosters can never be confused. `emit` is a word a newcomer can read, but leaves events looking like props. |
| Q4 | **Keep `onClick` (camelCase) for events while everything else is kebab?** | Keep it. | It is a second shape, but a useful one: `on…` always means an event, all 504 declarations already conform, and the generated host APIs keep their names. `on-click` would be uniform and would rename every event in every host. |
| Q5 | **Near names: is it an error to declare two same-typed names one edit apart in one scope (`row-height` / `row-heigth`, `label` / `labels`)?** | Yes, as an error with an explicit per-declaration waiver, after B2 measures how many pairs exist. | It is the only defence against a typo that lands on another real name. It will reject some honest pairs (`x1` / `x2` exist in `Path`; kernel rosters would be exempt by review). |
| Q6 | **`unchecked "…"` for `box-shadow` and `transform`?** | Allow it, ratcheted, and replace `box-shadow` with `elevation` tokens over time. | Without it, 24 values block the migration or force a shadow sub-language now. With it, 24 strings stay uncheckable, visibly. |
| Q7 | **Struct-typed slots**, so `row[5]` becomes `row.due-date`? | A separate spec, **written in parallel with B4 to B8 and implemented right after them**, not deferred to after B12. | `row[5]` where `row[6]` was meant passes every check in this spec. Under the owner's "no typo can pass" bar that is a typo hole, not only a readability problem, and there are about 140 such uses. It changes `.mil`, the IR and every host, so it cannot ride on R3; that is why it is its own spec, not why it waits. |
| Q8 | **Explicit event payloads** (`onClick -> onToggle(index: i)`)? | A separate spec. | Today the payload a forwarded event carries is decided by the emitter, not written in the layout. Making it explicit is an IR change, so it cannot ride on R3. |
| Q9 | **Unstyled parts and unused slots as errors** (§3.6)? | Errors. | They catch the mismatched pair (`#bnt` in the layout, `part btn` in the style) at both ends. The cost is an empty `part x { }` for a deliberately bare part, and removing slots kept "for forward compatibility" (`Accordion`'s `open-index` is one). |
| Q10 | **Edition switch in the manifest**, per package, not per file? | Per package. | No marker line in 317 files, and a package is never half-migrated. A package cannot be migrated one component at a time. |
| Q11 | **Does #22332 start now, to §5.6?** | Yes. B6 is #22332 and #22333 with X1 to X5 added to their "done when" lists. | Starting it to today's syntax means writing its parser twice. |

---

## Appendix A: grammar deltas

### A.1 `moslayout.tokens`, version 2

```text
- keywords: layout slot emit pkg
+ keywords: layout use from as if else for in at insert true false

- NAME   = /[a-zA-Z][a-zA-Z0-9]*(-[a-zA-Z][a-zA-Z0-9]*)*/
+ TAG    = /[A-Z][A-Za-z0-9]*/
+ EVENT  = /on[A-Z][A-Za-z0-9]*/
+ NAME   = /[a-z][a-z0-9]*(-[a-z][a-z0-9]*)*/
+ PART   = /#[a-z][a-z0-9]*(-[a-z][a-z0-9]*)*/
- NUMBER = /[0-9]+(\.[0-9]+)?/
+ NUMBER = /-?[0-9]+(\.[0-9]+)?/
+ ARROW  = "->"
- LBRACKET, RBRACKET          (kept for index access only)
- DOUBLE_COLON = "::"
```

`EVENT` is tried before `NAME`; the two cannot both match a whole token,
because `NAME` has no capital. `DOT NAME` at the start of a primary is an
enum literal; `DOT NAME` after a primary is field access. `PART` is legal
only directly after a `TAG`.

### A.2 `moslayout.grammar`, version 2

```ebnf
file       = { use_decl } layout_def ;
use_decl   = "use" import { COMMA import } "from" NAME ;
import     = TAG [ "as" TAG ] ;
layout_def = "layout" TAG LBRACE { item } RBRACE ;

item       = element | if_chain | for_loop | insert ;
element    = TAG [ PART ] [ LPAREN arg { COMMA arg } [ COMMA ] RPAREN ]
                 [ LBRACE { item } RBRACE ] ;
arg        = NAME COLON expr
           | EVENT ARROW EVENT ;
if_chain   = "if" expr block { "else" "if" expr block } [ "else" block ] ;
for_loop   = "for" NAME [ "at" NAME ] "in" expr block ;
insert     = "insert" NAME ;
block      = LBRACE { item } RBRACE ;

expr       = or_expr ;
or_expr    = and_expr { OR and_expr } ;
and_expr   = eq_expr { AND eq_expr } ;
eq_expr    = rel_expr [ ( EQ | NEQ ) rel_expr ] ;
rel_expr   = unary [ ( LT | LE | GT | GE ) unary ] ;
unary      = NOT unary | postfix ;
postfix    = primary { DOT NAME | LBRACKET expr RBRACKET } ;
primary    = NAME | DOT NAME | NUMBER | STRING | "true" | "false"
           | LPAREN expr RPAREN ;
```

LL(1): `item` is chosen by `TAG`, `if`, `for` or `insert`; `arg` by `NAME` or
`EVENT`; `else if` against `else {` by the token after `else`. An `if`
condition is followed by `{`, which no expression can start with or continue
with.

Removed productions: `part_name`, `child_slot_mount`, `qualified_name`, the
`KEYWORD COLON NAME` alternatives of `prop` and `primary`.

### A.3 `mosmodel.grammar`

```text
- slot_default = STRING | NUMBER | KEYWORD ;
+ slot_default = STRING | NUMBER | "true" | "false" | DOT NAME ;
```

Tokens split as in A.1 (`TAG` for component and named types, `EVENT` for
`emit` names, `NAME` for slots, parameters and `one-of` values). No other
change.

### A.4 `mosstyle.grammar`

```text
- style_value = TOKEN_REF | HASH_COLOR | DIMENSION | NUMBER | STRING | NAME ;
+ style_value = TOKEN_REF | HASH_COLOR | DIMENSION | NUMBER | STRING | NAME
+             | "unchecked" STRING ;
```

The grammar barely moves; the change is semantic. `HASH_COLOR` is validated
as 3, 4, 6 or 8 hex digits. `DIMENSION`'s unit must be in the unit roster.
`STRING` is accepted only for a `text` domain. `NAME` must be in the
property's keyword list.

## Appendix B: diagnostic codes

One golden test each (§4.3). All are errors unless marked.

| Code | Raised when |
|---|---|
| `unknown-tag`, `ambiguous-tag` | N1, N2: a tag resolves to nothing, or to two things |
| `unknown-package`, `unknown-export`, `unused-import` | N3, N4 |
| `unknown-prop`, `unknown-event`, `duplicate-prop` | N5, N6, N8, N10 |
| `unknown-slot` | N7, N30 |
| `unknown-name`, `shadowed-name` | N9, N11 |
| `unknown-value` | N12, N13, N18, N31 |
| `type-mismatch`, `constant-condition` | any typed position (§3.4, §5.6) |
| `unknown-part`, `unstyled-part`, `duplicate-part`, `unknown-sub-part` | N14 to N16 |
| `unknown-style-property`, `bad-colour`, `bad-unit`, `unknown-token`, `unknown-state` | N17 to N22 |
| `unknown-type`, `bad-name-shape`, `duplicate-name`, `near-names`, `unused-declaration` | N23, N24, N32 |
| `header-mismatch`, `unclaimed-file`, `unknown-theme`, `unknown-variant` | N25 to N28 |
| `unknown-manifest-key`, `unknown-ledger-entry` | N29, N33 |
| `unsupported-on-backend` | §3.5 |
| `limit-exceeded` | §4.5 |
| `deprecated-edition` (warning, then error at B12) | §8 |

## Appendix C: counts used in this spec

Measured at `c8ea65c96e6` over tracked files.

| What | Count |
|---|---|
| `.mil` / `.mll` / `.msl` files | 122 / 128 / 189 |
| `mosaic-package.toml` / `*.stories.json` | 54 / 61 |
| form-factor layouts (`.desktop.mll`, `.touch.mll`, `.compact.mll`) | 2 / 3 / 3 |
| theme styles (`.light.msl` / `.dark.msl`) | 95 / 70 |
| `prop: slot: x` / `prop: emit: x` values | 1,598 / 674 |
| `each: slot:` / `when: slot:` | 112 / 111 |
| `pkg::` mounts / files containing one | 75 / 18 |
| `If` / `Else` / `For` nodes | 149 / 52 / 89 |
| slot / emit declarations | 1,201 / 504 (0 slots with a capital, 0 emits not `on` + PascalCase) |
| nodes with a `[ part ]` mark | about 1,270 |
| constant-index uses such as `row[5]` | 143 |
| quoted hex colours / colour literals / token references in `.msl` | 2,436 / 182 / 98 |
| distinct style properties in use | 66 |
| distinct `.msl` states in use | 19 |

## Appendix D: probes

Run with `mosaic-compile` built at `c8ea65c96e6`, on throwaway fixture
packages that are not committed. Brick B2 turns each probe into a committed
failing-first test. The fixture component has
slots `label : text`, `items : list<text>`, `sel-index : number`,
`variant : one-of primary danger`, `off : bool`, and `emit onClick`.

| Probe | Result |
|---|---|
| `HostButton ( lable : slot: label )` | exit 0; `lable` absent from output |
| `HostButton ( onClik : emit: onClick )` | exit 0 |
| `Colum [ root ] { … }` | exit 1, per emitter: "primitive 'Colum' is not yet supported by the pipeline React emitter" |
| `label : slot: lable` | exit 1, `UnknownSlot`, no position |
| `onClick : emit: onClik` | exit 1, `UnknownEmit`, no position |
| `label : itm` inside `For ( as: item )` | exit 1, `UnboundName`, node path |
| `axis : horizntal` | exit 1, lists the three values |
| `disabled : ture` | exit 1, `UnboundName` |
| `If ( when: selindex == 1 )` | exit 0; output has `selindex == 1` |
| `If ( when: sel-index == 1 )` | exit 0; output has `sel-index == 1` |
| `If ( when: selIndex == 1 )` | exit 0 (the working spelling) |
| `If ( when: variant == "primray" )` | exit 0 |
| `For ( each: …, az: item )`, `If ( wen: … )` | exit 1, lists allowed keys |
| part `[ bnt ]` with `.msl` `part btn` | exit 1: "Unknown part 'btn' — not exported by the layout"; the misspelled `bnt` is not mentioned |
| two nodes with `[ btn ]` | exit 1, `DuplicatePart` |
| `For ( …, as: label )` with slot `label` | exit 0 (silent shadow) |
| `label` written twice on one node | exit 0 |
| `label : slot: off` (bool), `disabled : "true"`, `onClick : slot: label` | exit 0 |
| `.msl` `bakground : "#fff"` | exit 0; emitted as `bakground: "#fff"` |
| `.msl` `font-weight : blod`, `color : "#ggg"`, `display : flx`, `padding : 4xp` | exit 0; `4xp` emitted as `"4 xp"` |
| `.msl` `state hovr`, `state primry` | exit 1, lists built-in and model states |
| `.msl` `$opacity-disabld` | exit 1, `UnresolvedToken` |
| `.msl` `transition bakground 80ms` | exit 1, `TransitionPropertyNotDeclared` |
| `.msl` `style Cc` for component `C` | exit 1, names both files |
| `.mil` `txt`, `nubmer`, `list<txet>`, payload `nmber` | exit 0 |
| `.mil` duplicate slot | exit 1, `DuplicateName` |
| fixtures `{"lable":"x","variant":"primray","off":"yes"}` with `--strict-fixtures` | exit 0 |
| call site `Button ( sise : "md" , onClik : emit: onGo , … )` | exit 0; neither name in output |
| call site `Button ( variant : "primray" )`, `Button ( variant : primray )` | exit 0 |
| `pkg::mosaic-pkg-toolkit::Buton`, `pkg::mosaic-pkg-tolkit::Button` | exit 1, clear message, no position |
| file `C.tuch.mll` in `src/` | exit 0; `C.tuch.tsx` is produced |
| file `C.lihgt.msl` in `src/` | exit 0; ignored |
| `pkg --theme drak` | exit 0 |
| manifest `licence = "x"` under `[package]` | exit 0 |
| manifest `[kernell]` | exit 1: "missing required field [kernel]" (the typo itself is not named) |
| export `"E"` with no `E.mil` | exit 1 |
| `D.mil` present but not exported | exit 0; not compiled, not mentioned |

Not probed: the SwiftUI, Compose, Flutter, Qt, XAML, Web Components and Paint
emitters on these inputs (the React and HTML emitters were used); sub-part
paths; the degradation ledger.
