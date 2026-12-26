# Changelog

## Unreleased

- Security (#22210): the parse-depth limit is now ON by default, fatal and
  sticky, and also bounds the frame depth and the tree height.
  - **Default on.** `GrammarParserOptions.maxDepth` defaults to
    `defaultMaxDepth` = 256 rules. `null` used to mean "no limit"; it now
    means the default, and there is no value that turns the limit off.
    Callers can lower it or raise it up to `maxDepthCeiling` = 1,024; values
    outside 1..1,024 are a `RangeError`. `GrammarParser.maxDepth` reports
    the limit in force.
  - **Measured.** On `main` before this change, `expr = LPAREN expr RPAREN
    | NUMBER` overflowed the Dart VM's default stack (Dart 3.12.2,
    linux_x64, JIT) at 1,282 open rules warmed up and 1,457 in a fresh
    process; 256 is five times below the lower one. Rule depth alone does
    not bound the stack, so the parser also counts its own frames, weighted
    by element kind, against `maxFrameDepth` = 2,048 units. With the limits
    lifted, the earliest overflow across 19 grammar shapes (every element
    kind 200 deep, a rule chain, left recursion, and five in-repo language
    grammars on nested brackets) was 9,480 units in a fresh
    process: 4.6 times the limit. A warmed-up process and an AOT binary go
    deeper. `test/grammar_parser_headroom_test.dart` re-measures this in
    fresh processes on every run and fails below four times.
  - **Fatal and sticky.** A refusal now throws `GrammarDepthExceededError`
    (a `GrammarParseError` with `depthExceeded`, `maxDepth` and `limit`)
    instead of returning an ordinary no-match. Before, the sticky flag was
    read only when the entry rule failed, so an enclosing alternative,
    optional, repetition or lookahead could backtrack past the refusal and
    the parse returned SUCCESS with a different tree (fail-open). The old
    furthest-failure marker `input within the supported nesting limit` is
    gone. A second `parse()` on a refused parser throws the same error.
  - **Tree height.** Every node records its height; a memo replay or a
    left-recursive growth step that would make the tree taller than
    `maxDepth` is refused. A left-recursive chain is therefore limited to
    `maxDepth - 1` terms (255 by default).
  - Node positions are now read from the children's stored positions
    instead of re-walking the subtree, which removes a recursion as deep as
    the tree (and its quadratic cost on left-recursive chains).
  - Element matching is split into one small method per element kind, so
    each nesting level costs less stack.

- Feature: `GrammarParserOptions.maxDepth` recursion guard, mirroring
  the reference opt-in cap. The check sits outside the memo lookup
  (memoized hits count too); refusal sets a sticky flag so `parse()`
  reports `input nests deeper than the supported limit (N)` instead
  of a generic syntax error. `null` (the default) leaves the parser
  uncapped, exactly like the reference.

## 0.1.0

- Initial release.
- Added grammar-driven parsing support with generic `ASTNode` helpers.
