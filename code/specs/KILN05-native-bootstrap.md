# KILN05 — Native Kiln plan bootstrap

**Status:** Accepted implementation profile for the first native Kiln slice.
**Builds on:** KILN00 §6–§7, KILN01 §2–§5 and §6.4, KILN04 §4.9.

## Scope

`kiln plan --root DIR --package REL` parses and validates one explicit `kiln 1`
one-off BUILD target and emits deterministic JSON describing an **unresolved
structural plan**. It does not resolve tools, execute actions, compute action
keys, write a ledger, or convert repository packages. The command is an
inspection surface for native BUILD work while the existing BUILD and
BUILD_windows system remains authoritative.

The parser uses the repository's `grammar-tools`, `lexer`, and `parser` Go
modules with a source-embedded `.tokens`/`.grammar` definition and the shared
lexer `indentation` mode. Kiln must not implement a handwritten tokenizer or
parser. Bounded byte preflight, marker recognition, and validation of the
parser's AST are permitted. Input is UTF-8; CRLF and LF are equivalent, a
missing final newline is accepted, and a BOM, NUL, lone CR, or leading tab is
refused. Comments and blank lines may precede the marker.

## Accepted profile

The first nonblank, noncomment line must be exactly `kiln 1`. Exactly one
target is allowed, with a simple identifier followed by `:`. Rules, loads,
variables, interpolation, fetch, shell blocks, environment settings,
append forms, dependencies, overlays, and unknown fields are rejected with a
clear unsupported-feature diagnostic; they are never ignored and never
trigger a legacy fallback.

Allowed fields are `inputs`, `test-inputs`, `tools`, and `outputs`. A field is
a single bare path/name or parenthesized list of bare or double-quoted
strings; `()` means explicitly empty. Paths are literal, package-relative,
portable slash-separated paths. Absolute paths, `..` components, backslashes,
drive/UNC forms, and paths that escape the package are rejected. Quoted strings
are one literal value; quote characters and shell punctuation inside a quoted
value do not invoke a shell or interpolation. Indentation uses spaces, and
every indentation depth must be a multiple of the first nonzero indentation
width.

Allowed phases are `build:` and `test:`. Every target has a build phase,
including when no build block was written. The test phase is optional; when
present, it depends on that target's own build phase. Each phase contains
ordered steps, one per line. A step is either a tool invocation with literal
argv words, or one of the built-ins `copy`, `mkdir`, `remove`, and `write`.
The built-ins use literal path operands and `write` takes exactly one literal
text operand. Tool invocations must name a tool in `tools`; the planner does
not resolve or execute that name. Shell metacharacters outside quoted words
are invalid step syntax. Step order and argv order are preserved.

A package that contains a root-level `BUILD_windows` or another `BUILD_*`
platform overlay is refused. This prevents the native plan from shadowing a
legacy platform-specific recipe.

Declared output paths and built-in path operands use normalized portable
relative paths: no empty, `.` or `..` component, Windows drive syntax, or
reserved Windows device-name component. `write` requires its content operand
to be double-quoted.

When `inputs` is omitted, the planner calls `Source.Files(package, nil)` and
uses its package-relative files, including its own BUILD file and excluding
`.build/` and any nested directory containing its own `BUILD`. `inputs: ()`
means no source inputs. Explicit
patterns are expanded through `Source.Files`, are package-relative, and may
not include a nested package. The test phase receives the resolved `inputs`
plus `test-inputs`; those extra patterns appear only on test. A `test-inputs`
field without a `test` phase is rejected. `outputs` are declared literal
paths and are attached to the build phase.
Resolved paths are sorted and deduplicated; targets and phases have stable
ordering, while step and argv ordering remain source ordering.

The plan JSON labels itself as unresolved and structural. It carries no action
key, cacheability claim, resolved executable, or inferred host state. Any
validation or source error fails closed: stderr receives a diagnostic, the
command exits nonzero, and stdout contains no partial JSON.

## Acceptance checks

Tests cover deterministic output under whitespace/comment variation, LF/CRLF
and missing-final-newline equivalence, quoted argv literals, built-ins and
declared-tool checks, missing/default versus explicit-empty inputs, nested
package exclusion, invalid and unsupported constructs, path escapes including
Windows forms, and CLI failure atomicity. Tests call the pure planner with a
controlled `Source`; they do not launch host tools.

This profile is deliberately smaller than KILN01. It introduces no reusable
rules, overlays, interpolation, fetch phase, shell escape hatch, keys, or
execution semantics. Any expansion of the accepted profile requires an
explicit spec change before implementation.
