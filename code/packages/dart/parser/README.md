# coding_adventures_parser

Recursive-descent parser package for Dart.

This package now includes:

- A handwritten `Parser` that builds typed expression AST nodes.
- A reusable `GrammarParser` that interprets shared `.grammar` definitions and
  produces generic `ASTNode` trees.

## Depth limits

`GrammarParser` is recursive descent with packrat memoization, so how deep it
recurses is chosen by the input: `((((((1))))))` re-enters the expression
rule once per parenthesis. Without a limit, a few kilobytes of hostile input
overflow the Dart VM's stack. The parser therefore always enforces three
limits, and refuses with a `GrammarDepthExceededError` (a `GrammarParseError`)
long before the stack runs out:

| Limit | Default | What it bounds |
|---|---|---|
| rule depth (`maxDepth`) | `defaultMaxDepth` = 256 | grammar rules open at once |
| frame depth | `maxFrameDepth` = 2,048 units | the parser's own stack frames, weighted by element kind |
| tree height | `maxDepth` | the height of the returned tree, including left-recursive growth and memo replays |

The numbers are measured against the VM's default stack with at least four
times headroom; the doc comments on `defaultMaxDepth` and `maxFrameDepth`
show the measurements, and `test/grammar_parser_headroom_test.dart` repeats
them in fresh processes on every run.

A refusal is **fatal and sticky**. It is thrown, never returned as an
ordinary "no match", so no alternative, optional, repetition, lookahead or
memo entry can backtrack past it and turn a too-deep input into a success
with a different tree. Calling `parse()` again on the same parser throws the
same error.

```dart
import 'package:coding_adventures_parser/parser.dart';

try {
  final ast = GrammarParser(tokens, grammar).parse();
  // ... a tree at most 256 nodes tall
} on GrammarDepthExceededError catch (e) {
  // e.message == 'input nests deeper than the supported limit (256)'
  // e.limit says which limit refused (ruleDepth, frameDepth, treeHeight).
} on GrammarParseError catch (e) {
  // An ordinary syntax error (e.depthExceeded is false).
}
```

Callers can lower or raise the rule-depth limit:

```dart
GrammarParser(
  tokens,
  grammar,
  options: const GrammarParserOptions(maxDepth: 64),
);
```

`maxDepth` must be from 1 to `maxDepthCeiling` (1,024); anything else is a
`RangeError`. There is no value that turns the limit off, and `null` means the
default. Raising `maxDepth` never raises the frame limit, so grammars that
spend a lot of stack per rule stop at `maxFrameDepth` first; what raising it
buys is deeper nesting in lean grammars and longer left-recursive chains
(`sum = sum PLUS NUMBER | NUMBER` builds one level per `+`).
