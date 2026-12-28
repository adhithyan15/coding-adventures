# Changelog — mosstyle-compiler

## [Unreleased]

### Fixed — a malformed part map is refused, not read as empty (#22282)

`validate(def, Some(json))`'s part map was read leniently, so a document that was not JSON, was truncated,
or lacked its array became an empty set. Validation then ran against
nothing. That was never a clean bypass, but always a wrong answer:
- every reference was reported unknown, blaming source that was fine;
- a source with no references passed vacuously;
- a nameless entry was dropped silently.

The document is now deserialized into a typed shape, and any defect is a
single `MalformedPartMap` error, raised before anything is checked. Defects include:
not JSON, every truncation, a byte-order mark, trailing data, a missing or
mistyped array, a nameless entry, a duplicate key (CWE-436), the
producer's own serialisation-failure fallback, and nesting that would
overflow (CWE-674). `unmatched_parts`, which has no error channel, reports every part as unmatched for a map it cannot read, never none. `moslayout-compiler` is a new dev-dependency, so the tests attack the real producer's output.

The diagnostic is one line of at most 160 characters of serde's message,
printed with `{:?}` (CWE-117). `None` still skips these checks on
purpose (UI14/UI15 §9).

The new test file is failing-first, and every mutant is killed except one
equivalent mutant: removing the `{:?}` escaping, which serde already
applies to quoted input.

### Added — the mosstyle v2 property table and checker (UI90 §6 step 2)

- New module `v2`. Its `v2::check(&StyleDef)` returns every declaration
  that the closed, typed property table of UI90 §3.1 rejects:
  - `UnknownProperty` for a name v2 does not have. When there is a direct
    replacement, the message names it: `border-radius` → `corner`,
    `box-shadow` → `elevation`, `position` → a `.mll` placement, and so on.
  - `TypeMismatch` (a new `ErrorKind`) for a value of the wrong type. That
    includes a unit on a length, `rgba()`, a named colour, 3- or 8-digit
    hex, a numeric `font-weight`, or a word outside a closed set.
- Colours follow UI90 §3.2: `#RRGGBB` or `#RRGGBB / A`, with `A` from 0
  to 1. Lengths are plain non-negative numbers.
- The module also exposes `property_type`, `value_matches`,
  `replacement_hint`, `describe` and `TYPE_ROLES` (Material 3's 15 type
  roles).
- It only checks. Nothing it does changes what an emitter receives. It
  runs after token resolution, so the built-in v1 palette (`4px`,
  `rgba(…)`) is not v2 until §6 step 3.
- Not yet checked: whether a property belongs on its part's kind.

### Added — `PlatformValue`: mosstyle values are platform-neutral (X-4)

- mosstyle describes every styling decision without platform vocabulary.
  A value that starts with `{` is never CSS, and XAML reads it as a markup
  extension. So a quoted `"{x:Bind Secret}"` or
  `"{ThemeResource SystemAccentColor}"` in a `.msl` reached the generated
  WinUI page as a live binding or resource lookup.
- Such a value, after token resolution, in a base style or a state, is now
  a compile error, `ErrorKind::PlatformValue`. Because it is checked after
  token resolution, a manifest token palette cannot carry one either.
- No `.msl` or manifest in the repo uses one. UI15 §8 rule 8 states the
  principle.


### Fixed -- a style value could break out of its Lattice rule, and the comment saying it could not (#15222)

A quoted STRING in `.msl` reaches `StyleProp::value` with its delimiters
**already stripped** and its escapes decoded -- `color : "#6fb489"` arrives
as `#6fb489`. So interpolating the value verbatim into `  {name}: {value};`
puts its contents into CSS structure. Authoring

```
color : "#fff; } .evil { x: y"
```

emitted a rule that closed early and opened another:

```css
.mos-X-p {
  color: #fff; } .evil { x: y;
  background: #abc;
}
```

`background` fell outside the rule entirely.

**The comment in `style_value` asserted the opposite** -- that the token
value "includes the surrounding double-quote delimiters", and concluded
"No CSS injection is possible via the grammar's STRING tokens". Both halves
were wrong, and the claim was **load-bearing**: a helper in
`mosaic-package-artifact-builder` was written against it and had to be
removed once the real shape was measured. The comment now records what the
value actually is, and points consumers at their own escaping.

`lattice_value` escapes `\`, `;`, `{` and `}` with a backslash -- CSS's own
mechanism -- so a declaration that was going to be meaningless stays
meaningless instead of becoming structure, and the rule survives. A newline
cannot be escaped into a CSS value and becomes a space.

**Hardening, not a change to any shipped stylesheet.** Zero of the 2,736
quoted style values in the corpus contain any of those characters, and the
emitted Lattice for task-app, visicalc and engram-app carries no escapes at
all.

### Fixed - viewport dimensions

- Preserve `vh`, `vw`, `vmin`, and `vmax` as dimension units instead of
  emitting invalid CSS such as `100 vh`. Discovered by the VisiCalc root app.

### Added - model-declared `one-of` states (UI49)

- Added model-neutral `SlotStateAxis` input and model-aware compile entry points.
- Styles may use values declared by a component's `one-of` slot as states, and
  the backend-neutral IR/JSON records the owning slot on each such state.
- Compilation rejects values that collide with built-in states or are declared
  by multiple slots. Existing model-free entry points and built-in state JSON
  remain unchanged.

### Added - `elevation` property, mosstyle's first typed/enum value (#12028 item 1, UI41)

New `elevation: raised | overlay;` property, validated in `validate()`
against a restricted value set (`VALID_ELEVATION_VALUES`) — the
compiler's first property with anything other than freeform string
values. Any other value is a new `ErrorKind::InvalidPropertyValue`
compile error naming the bad value and the two legal ones, checked in
both a part's base style and every state override.

No grammar changes were needed: the existing generic `property: value;`
rule already lexes `raised`/`overlay` as plain `NAME` tokens like any
other keyword-valued property (`text-align: center;`, etc.) —
`elevation`'s type-checking is entirely a post-parse semantic check.

Motivation: native shadow primitives (WinUI `ThemeShadow`, Compose
`Modifier.shadow`, Qt `MultiEffect`) don't take CSS-shaped
blur/spread/color/opacity parameters the way `box-shadow` does, and
every real `box-shadow` usage in this codebase already reduces to one
visual intent ("this part looks raised") expressed as near-identical
rgba pairs differing only by theme. `elevation` states that intent
directly instead of having every native backend re-infer it from a CSS
property that was never designed to carry it. Deliberately additive,
not a replacement — parts keep their existing `box-shadow:` (still
drives correct CSS on web backends), `elevation` is the new
native-semantic-intent channel only native backends read.

### Added - versioned application token palettes

- Added strict schema-v1 JSON token-palette parsing with global values and
  optional per-backend overrides.
- Added `compile_with_tokens` and `analyze_with_tokens`; existing entry points
  retain the built-in palette.
- Single-token aliases resolve recursively, while invalid names, unsafe
  declarations, unknown backends, missing aliases, and cycles are rejected.
- Added validated palette layering so dependency, package, and explicit
  application values can establish deterministic precedence.

### Added - MSL transition declarations

- Added part-level and state-local `transition` declarations with optional
  easing values.
- Duration and easing token references are resolved into a typed
  `StyleTransition` IR and preserved in the backend-neutral style map JSON.
- Generated Lattice emits deterministic comma-separated `transition`
  declarations in authored order.
- Validation now reports `TransitionPropertyNotDeclared` when a transition
  references a property without a base declaration in the same part.

### Added - `unmatched_parts()` to catch style parts that match no layout part

New public `unmatched_parts(&StyleDef, part_map_json) -> Vec<UnmatchedPart>`.
Unlike `validate` — which accepts a sub-path `a/b` as long as its top-level `a`
exists — this reports style parts whose FULL name is not an exact member of the
layout's part map, with a `suggestion` when the sub-path tail is itself an
exported part (the classic stale-naming typo). This is what mosaic-compile uses
to warn when e.g. `Grid.light.msl` writes `sheet/cell` while the composition
exports a flat `cell`: `validate` passed it, but the emitter styled `cell`, so
the light-theme grid rendered with no gridlines and nobody noticed until the web
switcher first rendered the light theme.

### Added - Lattice style emission

- `CompileOutput` now includes `lattice`, a first-class scoped Lattice source
  artifact generated from the resolved `StyleDef`.
- Added `emit_lattice(&StyleDef)` and tests that pass the generated source
  through the Rust Lattice transpiler.
- `CompileOutput` no longer returns CSS. Web callers that need CSS should
  compile `CompileOutput.lattice` through `lattice-transpiler`.

### Added — structural states (`even`, `odd`) for row-stripe sub-parts

- `VALID_STATES` now includes `even` and `odd` alongside the existing
  interaction states (`hover`/`pressed`/`focused`/`disabled`/`selected`/
  `editing`/`error`).
- Unlike interaction states (which depend on input devices), structural
  states resolve from a primitive's child position. Used by Grid's
  `sheet/data-row` sub-part (WA4) to declare alternating row colours:
  `part sheet/data-row { state even { ... } state odd { ... } }`.
- Backwards-compatible: existing `.msl` files don't reference these
  state names; no behaviour change for them.

## [0.1.1] — 2026-07-14

### Fixed — defense-in-depth recursion-depth cap

`parse_style` built its `GrammarParser` with no recursion-depth cap.
Unlike its sibling crates in the mosaic family, tracing every rule in this
grammar (`style_def -> part_def -> part_item -> {state_block |
property_decl} -> style_value`) confirms there is **no recursive shape at
all** — `state_block` only reaches `property_decl` (a terminal), never
back to `part_def`/`state_block`/`style_def`, so the maximum static call
depth is fixed (~5 rule-frames) regardless of input size. There is no
adversarial deep-nesting DoS vector to calibrate against here.

Added `MAX_RULE_DEPTH` set to the shared crate's generic
`parser::grammar_parser::DEFAULT_MAX_RULE_DEPTH` (128) anyway, for
defense-in-depth and consistency with the rest of the mosaic family — at
25x the grammar's real maximum call depth, it can never reject a
legitimate mosstyle file. One new regression test confirms a style file
with 200 flat (non-nested) parts still parses cleanly under the cap.

## [0.1.0] — 2026-05-11

### Added

- Initial implementation of the `.msl` (Mosaic Style Language) compiler.
- `TokenGrammar` and `ParserGrammar` embedded in `_grammar.rs` (no runtime file I/O).
- `tokenize()` — wraps `GrammarLexer`; resolves DIMENSION, HASH_COLOR, TOKEN_REF as
  custom token types via `type_name` (not new `TokenType` variants — they map to
  `TokenType::Name` with `type_name` metadata per the GrammarLexer contract).
- `parse_style()` — wraps `GrammarParser` with the embedded parser grammar.
- `analyze()` — converts the raw `GrammarASTNode` into typed `StyleDef` IR.
- `validate()` — checks part-name existence against the optional part-map JSON.
- `emit_lattice()` - produces scoped Lattice using `.mos-{Component}-{part}` class names.
- `compile()` — convenience function running all stages.
- **Default dark token palette** — `$color-surface`, `$color-text-primary`, etc. resolve
  to hex literals at compile time (UI15 §1 palette).
- **State selectors**: `hover`→`:hover`, `pressed`→`:active`, `focused`→`:focus-visible`,
  `disabled`/`selected`/`editing`/`error` → class-name selectors.
- Unit tests cover tokenizer, Lattice emission, token resolution, state blocks, and validation.

### Grammar

```
file          = style_def ;
style_def     = KEYWORD NAME LBRACE { part_def } RBRACE ;
part_def      = KEYWORD NAME LBRACE { part_item } RBRACE ;
part_item     = state_block | property_decl ;
state_block   = KEYWORD NAME LBRACE { property_decl } RBRACE ;
property_decl = NAME COLON style_value SEMICOLON ;
style_value   = TOKEN_REF | HASH_COLOR | DIMENSION | NUMBER | STRING | NAME ;
```

### Bug fixes

- `GrammarParser::new` takes `Vec<Token>` and `ParserGrammar` by value (not by reference).
  Fixed incorrect `&tokens` and `&grammar` borrows in `parse_style()`.
- `TokenType::Lbrace` → `TokenType::LBrace` (correct capitalisation in test assertion).
