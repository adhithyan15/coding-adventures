# Changelog

All notable changes to this package will be documented in this file.

## Unreleased

### Fixed

- Descendant combinators between selector components are preserved:
  `.a .b`, `div .a`, `.a :hover`, `.a [x]`, `& .b` and `:not(.b .c)` no longer
  collapse to `.a.b`, `div.a`, ... Whitespace/comments in the source become one
  space; truly adjacent components (`.a.b`, `.a:hover`) stay compound. Variable
  substitution in selectors keeps the replaced token's source span (#21009).

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).

## [0.2.2] - 2026-03-29

### Fixed

- **Function arguments not resolved in caller scope** — calling a `@function` with a variable
  argument (e.g. `space($i)` inside a `@for` loop) previously produced a compile-time error
  `Cannot multiply '$i' and '0.25rem'`. The bug was in `_parseFunctionCallArgs`: VARIABLE tokens
  were converted to `LatticeIdent("$i")` via `tokenToValue` without consulting the caller scope,
  so the unresolved ident reached the function body and failed arithmetic. The fix passes the
  caller `ScopeChain` into `_parseFunctionCallArgs` so VARIABLE tokens are looked up and replaced
  with their concrete `LatticeValue` before being bound to the function parameter. This is the
  same pattern the mixin `evaluateArg` helper already used.

## [0.2.1] - 2026-03-25

### Fixed

- **Mixin parameter parsing with multiple defaults** — `@mixin card($bg: #fff, $shadow: true)` now
  parses correctly. Previously `value_list` in `mixin_param` greedily consumed the comma separator
  between parameters, causing the entire `mixin_definition` to fail to parse and silently fall
  through to a generic CSS `at_rule`. The grammar now uses a new `mixin_value_list` / `mixin_value`
  pair (identical to `value_list` / `value` except COMMA is excluded) so parameter defaults never
  consume the comma that separates adjacent parameters.

- **Less-than operator `<`** — Added `LESS` token to `lattice.tokens` and `LESS` alternative to
  `comparison_op` in `lattice.grammar`. Previously `@if $val < $min` raised a `LexerError:
  Unexpected character: "<"` because `<` was not a defined token. `compareValues` in `values.ts`
  now handles the `"LESS"` operator type.

- **Division operator `/` in expressions** — `@return $px / 16 * 1rem` now evaluates correctly.
  Previously `/` was not part of `lattice_multiplicative` so the expression parser stopped at
  `$px`, leaving `/ 16 * 1rem` unparsed and causing the entire `@function` definition to fall
  through to `at_rule` (never registered). Changes:
  - Grammar: `lattice_multiplicative = lattice_unary { ( STAR | SLASH ) lattice_unary }`
  - New `divideValues` export in `values.ts` with zero-division guard
  - `ExpressionEvaluator._evalMultiplicative` now dispatches on `*` vs `/`

- **User functions shadow CSS built-ins of the same name** — `_expandFunctionCall` in
  `transformer.ts` now checks the user function registry before the CSS built-in list. Previously
  `isCssFunction` was checked first; since `rem` appears in the CSS math built-ins list, a
  user-defined `@function rem($px)` would silently pass through as a plain CSS `rem()` call
  instead of being evaluated. User functions now take priority.

  These three bugs caused the Mixins, Functions, and Full Example tabs in the live playground at
  `https://adhithyan15.github.io/coding-adventures/lattice/` to show errors or silently wrong output.

### Added

- `divideValues(left, right)` exported from the package — divides two `LatticeValue` operands with
  the same unit rules as `multiplyValues`, raising `ZeroDivisionInExpressionError` on a zero divisor.


## [0.2.0] - 2026-03-23

### Added

- **Lattice v2 features** ported from the Python reference implementation:

#### New Error Types
- `MaxIterationError` -- raised when `@while` exceeds max iterations (default 1000)
- `ExtendTargetNotFoundError` -- raised when `@extend` target is not found
- `LatticeRangeError` -- raised when a value is outside valid range (e.g., nth out of bounds)
- `ZeroDivisionInExpressionError` -- raised when `math.div()` encounters zero divisor

#### Scope Chain
- `ScopeChain.setGlobal(name, value)` -- sets a variable in the root scope, implementing `!global`

#### Value Types
- `LatticeMap` -- ordered key-value map type with `get()`, `keys()`, `values()`, `hasKey()`
- `LatticeColor.toRgb()` / `toHsl()` / `fromRgb()` / `fromHsl()` -- color space conversions

#### Built-in Functions (37 total)
- **Map**: `map-get`, `map-keys`, `map-values`, `map-has-key`, `map-merge`, `map-remove`
- **Color**: `lighten`, `darken`, `saturate`, `desaturate`, `adjust-hue`, `complement`, `mix`, `rgba`, `red`, `green`, `blue`, `hue`, `saturation`, `lightness`
- **List**: `nth`, `length`, `join`, `append`, `index`
- **Type**: `type-of`, `unit`, `unitless`, `comparable`
- **Math**: `math.div`, `math.floor`, `math.ceil`, `math.round`, `math.abs`, `math.min`, `math.max`

#### Transformer Features
- `@while` loops with max-iteration guard
- `!default` flag -- only sets variable if not already defined
- `!global` flag -- sets variable in root scope from any depth
- Variables in selectors (`.col-$i`, `$tag-name`)
- `@content` blocks -- pass content to mixins via `@include mixin { ... }`
- `@at-root` -- hoist rules to stylesheet root, escaping nesting context
- `@extend` and `%placeholder` selectors -- placeholder-only rules are removed from output
- Property nesting (`font: { size: 14px; weight: bold; }` becomes `font-size: 14px; font-weight: bold;`)
- Built-in function dispatch in transformer (user functions shadow built-ins)
- Map/list iteration in `@each` (`@each $key, $value in $map`)

## [0.1.0] - 2026-03-23

### Added

- Initial package scaffolding generated by scaffold-generator
