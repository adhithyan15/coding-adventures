# Changelog — moslayout-compiler

## [Unreleased]

### Fixed — a malformed interface descriptor is refused, not read as empty (#22282)

`validate(def, Some(json))`'s interface descriptor was read leniently, so a document that was not JSON, was truncated,
or lacked its array became an empty set. Validation then ran against
nothing. That was never a clean bypass, but always a wrong answer:
- every reference was reported unknown, blaming source that was fine;
- a source with no references passed vacuously;
- a nameless entry was dropped silently.

The document is now deserialized into a typed shape, and any defect is a
single `MalformedInterface` error, raised before anything is checked. Defects include:
not JSON, every truncation, a byte-order mark, trailing data, a missing or
mistyped array, a nameless entry, a duplicate key (CWE-436), the
producer's own serialisation-failure fallback, and nesting that would
overflow (CWE-674). A slot without a `type`, and `slots` given twice, are refused too.

The diagnostic is one line of at most 160 characters of serde's message,
printed with `{:?}` (CWE-117). `None` still skips these checks on
purpose (UI14/UI15 §9).

The new test file is failing-first, and every mutant is killed except one
equivalent mutant: removing the `{:?}` escaping, which serde already
applies to quoted input.

### Added — `UnboundName`: a bare name must be bound (UI29 §3.4, backlog 6f1p)

A bare NAME prop value in a name-reference position (`Text ( content:
hello )`) is a `name_ref`, and every backend lowers it to a variable read.
One that nothing bound passed the validator and then failed late and
differently per backend: `tsc`, `swiftc`, `kotlinc` and `dart analyze`
errors, or a runtime `ReferenceError` that blanked the whole Web Component.

- `validate` now rejects it with the new `ErrorKind::UnboundName`, one
  error per occurrence (at most 100 per layout, then one count of the rest;
  layout text in the message is cut to 64 characters, so a malformed
  dependency cannot produce unbounded error output), naming the component, the bare name, the prop and
  the node path, and suggesting the fixes:

  ```text
  UnboundName: `Greeting` layout: bare name `hello` in `Text ( content: hello )`
  at Column[root] > Text#1 is not bound — no enclosing `For` binds it and
  Greeting.mil declares no slot `hello`. Declare `slot hello : …` in
  Greeting.mil, bind it with `For ( …, as: hello )`, or quote it as a string
  literal "hello"
  ```

- Bound means an enclosing `For`'s `as:`/`index:` (matched as written,
  nested loops included) or one of the component's slots in kebab-case or
  camelCase: the same lookups as the package resolver's
  `check_callee_scope`.
- Exempt, exactly as the resolver exempts them: `true`/`false`,
  `KEYWORD_LITERAL_PROPS` positions, and the props of `For`/`If`/`Else`
  (which have their own rules). Component call sites (any tag that is not a
  kernel primitive) are also skipped, because a bare value there may be one
  of the callee's `one-of` values; the artifact builder's post-inlining
  validate pass checks them once they sit in the callee's primitives.
- Skipped without an interface (`validate(def, None)`), like `UnknownSlot`.
- Expressions remain opaque to the validator; their free names are not
  covered by this rule.
- Also collapses a pre-existing `if` inside the `SlotRef` match arm into a
  match guard, which current clippy rejects under `-D warnings`.

### Added — `KEYWORD_LITERAL_PROPS` and `is_keyword_literal` (E6 F1)

A bare NAME prop value parses as `LayoutPropValue::Keyword`. Nothing in the
IR says whether it is an enum value (`axis: both`) or a variable the emitters
read (`content: row` becomes React `{row}`).

- `KEYWORD_LITERAL_PROPS` lists the `(tag, prop)` positions where it is an
  enum value on every backend: `Text a11y-role`, `Box`/`Text
  table-cell-role`, `HostScroll axis`, `HostNavigationSplit collapse`,
  `Path kind`, `HostTable dir` and `HostLink target`.
- `is_keyword_literal` adds `true`/`false` in any position.
- The package resolver uses the table to decide which bare NAMEs in a
  package component must name one of its slots.
- Literal positions are listed rather than identifier ones so that an
  omission fails closed. A missing entry is a compile error naming the prop,
  not a silent read of the consumer's scope.
- `mosaic-package-artifact-builder` builds every entry on React, SwiftUI
  and HTML to prove it.

### Added — `HostNavigationSplit` requires `pane-title` (UI29-6, #15481)

UI29-6 §4.1 makes the prop required, and this is where that is enforced rather
than five times over in five emitters. An unnamed landmark is the defect the
primitive exists to fix: a pane a screen reader announces as "pane" is no
better than the two `Column`s it replaced, and by lowering time the author is
gone.

### Added — `HostNavigationSplit`, with its child rule (UI29-6, #15481)

Registered in `PRIMITIVES`, and the layout compiler enforces what the spec
calls the primitive's shape: **exactly two children, the pane then the
detail**. The kernel has no named child slots, so order is the surface, as it
already is for `HostTable`'s rows.

Any other count is a named `InvalidPrimitiveUsage` error rather than a silent
lowering: a one-child split renders a pane with nothing beside it on every
backend, and by then the author's intent is unrecoverable.

### Added — `HostScroll` declares the axis it scrolls (UI61, #14854)

`ScrollAxis` — `Vertical` (default), `Horizontal`, `Both` — plus
`ScrollAxis::of(node)` and the `axis` prop it reads.

`HostScroll` had no axis, so each of the eight backends resolved the silence
its own way: three scrolled both directions, four scrolled vertically, and Qt
inherited QML's default. No emitter was wrong, because the kernel had never
said anything for them to be wrong about.

An unknown spelling is rejected here, once, in `validate_node`, rather than in
each emitter. That is what lets `ScrollAxis::of` be infallible: the eight
backends need neither their own notion of validity nor eight copies of the same
error message. Rounding `axis: verticle` down to the default would render a
plausible layout that quietly ignores what the author wrote.

### Added - `HostProgressRing` kernel-contract registration (#13176)

- Registered `HostProgressRing` in `PRIMITIVES` — a leaf primitive (no
  children, like `Icon`/`HostSlider`) preserving the platform's native
  determinate progress-ring accessibility role (`progressbar`,
  announced `aria-valuenow`/value-changed live region) that a
  `Box`+`Box` CSS conic-gradient trick can't provide on native
  backends at all (those backends silently ignore a slot-bound
  `background` on a plain `Box` — the exact gap TaskApp's workspace-
  progress ring hit). One required `value` prop (`Number | SlotRef |
  Expr`, the 0..100 percent) — no new grammar, reuses the same
  three-way numeric binding every other prop already has. This PR is
  kernel-contract only (no backend rendering yet); see #13176 for the
  rollout sequence.

### Added - `Path` kernel drawing primitive (#12028 item 3, UI39)

- Registered `Path` as the kernel drawing primitive — the first primitive
  that draws real geometry rather than looking a name up in a platform icon
  catalog (`Icon`'s `FontIcon`/SF Symbols/Material Icons/CSS icon-font
  class). Four parametric shape kinds, selected by a `kind:` prop:
  `circle` (`cx`/`cy`/`r`), `line` (`x1`/`y1`/`x2`/`y2`), `curve`
  (quadratic bézier: `x1`/`y1`/`cx`/`cy`/`x2`/`y2`), and `arc`
  (`cx`/`cy`/`r`/`start-angle`/`end-angle`, specified now but not required
  by any current backend PR). Deliberately not an arbitrary SVG path-data
  string or a structured path-command list — see
  `code/specs/UI39-mosaic-drawing-primitive.md` §3.1 for why both were
  rejected. Every coordinate prop accepts the same `Number | SlotRef | Expr`
  three-way binding every other numeric prop already has — no new grammar or
  binding mechanism. Fill/stroke reuse the existing `background`/
  `border-color`/`border-width` style props rather than adding new ones.
  Kernel-contract-only: no backend renders `Path` yet (XAML lowering is the
  immediate next PR).

### Added - HostSwitch kernel contract

- Registered `HostSwitch` as the portable native on/off control, keeping
  authored label, checked, disabled, and change-event bindings in shared layout
  IR for backend lowering.

### Added - HostSlider kernel contract

- Registered `HostSlider` as the portable native range-input primitive, keeping
  authored value, min/max/step, disabled, change, and commit bindings in the
  shared layout IR for backend lowering.

### Added - UI29-2 default authored-children mount

- Added `slot: <name>` in layout child position and a recognizable child-mount
  IR node.
- Child mounts validate against `node` and `list<node>` MIL slots, reject
  unknown/non-node slots, reject root placement, and remain unique per layout.
- Added a checked-in grammar regeneration binary so the canonical grammar and
  embedded parser table stay reproducible.

### Added - HostSurface native composition primitive

`HostSurface` now registers as a kernel primitive for mounting a host-supplied
`node` slot. This gives generated native shells an explicit, typed boundary for
Metal, Direct2D, video, map, and other platform-owned render surfaces without
reimplementing surrounding application UI outside Mosaic.

### Fixed - a string literal inside an expression lost its quotes

`( status == "done" )` reconstructed as `status == done` — a comparison against an
undefined identifier rather than against the string. The lexer strips a STRING token's
surrounding quotes and resolves its escapes before storing the value, and
`reconstruct_expr_text` pushed that value verbatim. Every backend interpolates this text
into generated source, so the bug reached all of them; any `.mll` expression comparing
against a string was silently wrong.

String tokens are now re-quoted and re-escaped when the expression text is rebuilt.
Non-string tokens are untouched, so identifiers and numbers are unaffected.

This also closes the only route by which expression text could contribute *structural*
characters (`}`, `,`, a bare quote) to emitted source — see
`code/specs/UI36-data-driven-sizing.md` §6, which recorded it as a follow-on.

3 new tests (86 total). All eight Mosaic emit backends plus the resolver and
`mosaic-compile` re-run clean (1,078 tests).


### Added — U29-G3: `expr` non-terminal in prop values

- Ten new tokens in `moslayout.tokens` for the expression grammar:
  `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`, `||`, `!`, `.`.
  Maximal-munch ordering lists each two-character operator before any
  single-character prefix it shares (e.g. `<=` before `<`).
- Seven new productions in `moslayout.grammar`:
  `expr`, `or_expr`, `and_expr`, `eq_expr`, `rel_expr`, `unary`,
  `postfix`, `primary`. Operator precedence (low→high):
  `||`, `&&`, `== !=`, `< <= > >=`, prefix `!`, postfix `.`/`[]`.
- `prop_value` is now an alias for `expr`. `primary` still includes the
  four legacy forms (slot ref, NAME, NUMBER, STRING) so the chain-rule
  descent collapses cleanly for the no-operator case.
- New `LayoutPropValue::Expr(String)` variant carrying the reconstructed
  source substring (tokens joined with spaces). Backends parse it
  themselves until a future PR lowers it to a typed expression AST.
- `validate_for_node` and `validate_if_node` now accept `SlotRef` OR
  `Expr` for their `each:` / `when:` props. Error messages updated to
  document both shapes.
- Twelve new tests cover comparison, logical-AND, NOT, field access,
  index access, parenthesised, and nested expressions plus regression
  guards that `slot: x`, bare NAME, NUMBER, and STRING values still
  come back in their legacy variants — never as `Expr`.
- Per UI29 §3.3, arithmetic (`+`/`-`/`*`/`/`), string concatenation,
  ternary, and function/method calls are deliberately excluded.
- Grammar version stays at `1`.

### Added — STRING token + string-literal prop values

- New `STRING` token in `moslayout.tokens`: a double-quoted string
  literal with standard `\`-escapes (`\n`, `\t`, `\r`, `\"`, `\\`, `\0`).
- `prop_value` grammar rule grows a fourth alternative for `STRING`,
  alongside the existing slot/emit binding, keyword, and number forms.
- New `LayoutPropValue::String(String)` enum variant on `LayoutProp`.
  The lexer strips surrounding double quotes; the compiler resolves
  standard escapes so downstream emitters receive the literal text
  the author meant.
- Three new unit tests cover the basic literal, escape resolution,
  and the empty-string case.
- Resolves limitation #3 in `code/programs/typescript/visicalc/README.md` —
  `placeholder: "Enter formula"` is now expressible at the source level.

## [0.1.1] — 2026-07-14

### Fixed — recursion-depth guard against native stack overflow (DoS)

`parse_layout` built its `GrammarParser` with no recursion-depth cap, even
though `moslayout-compiler` is reachable via the `mosaic` CLI on arbitrary
`.mll` files — a real, not theoretical, attack surface. Deeply-nested
input, in any of this grammar's three *independent* recursive shapes
(node-tree nesting, `!`/NOT-chain nesting, or the shared
`primary/expr/.../postfix` re-entry cycle reached via either parenthesised
or bracket-index nesting), would recurse until it overflowed the native
thread stack — an uncatchable process abort — before this crate's own
`Result`-returning entry points ever got a chance to report anything.

All shapes were independently measured (binary search, uncapped parser,
the true default per-test-thread stack — no `RUST_MIN_STACK` override, no
explicit `Builder::stack_size`, matching what `cargo test` and a
production caller both actually get — debug build, adversarial
5000-level input): node-tree nesting (the *binding*, lower floor) safe
through 145 rule-frames, crashes at 146; NOT-chain safe through 210,
crashes at 220; bracket-index nesting safe through 260, crashes at 270;
parenthesised nesting safe through 280, crashes at 290. Added a bespoke
`MAX_RULE_DEPTH = 100` — about 31% below the binding floor — and wired it
into `parse_layout` via `.with_max_depth(...)`.

- Added `MAX_RULE_DEPTH: usize = 100` and wired it into `parse_layout`.
- 12 new regression tests (3 per independent recursive shape): deep
  adversarial input on an enlarged-stack thread returns a clean `Err`,
  input at the measured real-nesting boundary (97 levels for node-tree, 86
  for NOT-chain, 12 for bracket-index, 10 for parenthesised) still parses
  while one level past it doesn't, and the cap trips before the native
  stack would overflow even on a default-stack thread.

No change to behaviour for any input that nests below the cap.

## [0.1.0] — 2026-05-11

### Added

- Initial implementation of the `.mll` (Mosaic Layout Language) compiler.
- `TokenGrammar` and `ParserGrammar` embedded in `_grammar.rs` (no runtime file I/O).
- `tokenize()` — wraps `GrammarLexer` with the embedded token grammar.
- `parse_layout()` — wraps `GrammarParser` with the embedded parser grammar.
- `analyze()` — converts the raw `GrammarASTNode` into typed `LayoutDef` IR.
- `validate()` — checks part-name uniqueness, slot/emit references, and single-root invariant.
- `emit_part_map_json()` — produces the part-map JSON consumed by `mosstyle-compiler`.
- `compile()` — convenience function that runs all stages in sequence.
- **Grammar**: `prop = NAME COLON prop_value | KEYWORD COLON NAME` — the shorthand form
  `slot: label` (without a named prop key) is supported as sugar for single-slot leaf nodes.
- 19 unit tests covering tokenizer, parser, analyzer, validator, and the full `compile()` path.

### Grammar

```
file       = layout_def ;
layout_def = KEYWORD NAME LBRACE { node } RBRACE ;
node       = NAME [ part_name ] [ LPAREN prop_list RPAREN ] [ LBRACE { node } RBRACE ] ;
part_name  = LBRACKET NAME RBRACKET ;
prop_list  = prop { COMMA prop } ;
prop       = NAME COLON prop_value | KEYWORD COLON NAME ;
prop_value = KEYWORD COLON NAME | NAME | NUMBER ;
```
