# coding_adventures_vhdl_parser

A pure Dart grammar-driven parser for VHDL (IEEE 1076) that parses design
files into recursive abstract syntax trees (`ASTNode`) using pre-compiled
edition grammars.

## Features

- **Five Editions**: 1987, 1993, 2002, 2008 (default) and 2019, each embedded
  from `code/grammars/vhdl/vhdl<year>.grammar` (SHA-256 pinned by the shared
  `language-frontends-v1` conformance manifest). Accepts `2008` and `vhdl2008`.
- **Lexer Integration**: Tokenizes with `coding_adventures_vhdl_lexer`, so
  keywords and identifiers arrive case-folded.
- **Resource & Call Stack Defense**: Restricts token counts
  (`maxTokenCount = 65536`) and one combined nesting depth
  (`maxNestingDepth = 17`) covering parentheses, block-opening keywords and
  prefix-operator chains before recursive parsing, with a typed backstop for any
  stack overflow that slips through. The ceiling was 64. It is temporarily
  reduced so that every admitted design fits the shared grammar parser's
  stack budget, which keeps four times headroom below the measured overflow
  (#22210). See [Nesting ceiling](#nesting-ceiling).
- **Standing Rule #20**: Every error id and message lives in
  `lib/src/messages.dart`; exceptions are sealed with closed constructors and
  never echo caller source.

## 5-Class VHDL Parser Security Resilience Showcase

| Class | Threat | Defense |
|---|---|---|
| **1: Edition Domain Isolation** | Unknown edition strings selecting the wrong grammar | Closed alias table; anything else throws `InvalidVhdlParserVersionException` without echoing the input. |
| **2: CWE-400 Token Volume DoS** | Memory exhaustion from massive token streams | `maxTokenCount = 65536` ceiling enforced in one linear pass before grammar parsing. |
| **3: CWE-674 Recursion Depth Exhaustion** | VHDL nests with no delimiters at all: `if a then if b then ...`, `not not not x`. Counting only parentheses (as the brace/paren frontends do) would be bypassable, like the Lattice `FUNCTION` token case. | One combined `maxNestingDepth = 17`: `(` and opener keywords (`if`, `case`, `loop`, `process`, `block`, `generate`) increment, `)` and `end <opener>` decrement (clamped at 0), `if ... generate` counts once, and a run of prefix operators (`not`, `abs`, `+`, `-`) adds its length. 17 is the deepest the costliest shape found fits the grammar parser's frame budget (see [Nesting ceiling](#nesting-ceiling)). If the grammar parser's own depth limit is reached first (for example, the caller chose a lower `maxDepth`), or a `StackOverflowError` escapes, the caller gets the same `VhdlParseException.nestingTooDeep()`. |
| **4: Syntax Error Confinement** | Unexpected tokens corrupting parser state | Re-throws `GrammarParseError` as typed `VhdlParseException.syntaxError` with 1-based line/column offsets. |
| **5: CWE-209 Payload-Blind Confidentiality** | Secret identifiers echoed in parse failure diagnostics | Static messages with position indicators only; caller source text is never reflected. |

## Nesting ceiling

The ceiling is temporarily 17 counted levels, down from 64.

- The shared grammar parser refuses any parse that would need more than a
  fixed frame budget. The budget keeps four times headroom below the
  smallest stack overflow measured on the Dart VM (#22210).
- A counted level costs 14 frame units for a nested `if` and 54 for a
  plain parenthesis. It costs 83 for a nested aggregate `(a, ...)`, and 108
  for the worst shape found: one operator per precedence level before each
  nested aggregate.
- On the old engine, 64 levels had only about 2.7 times headroom for plain
  parentheses, 1.75 for aggregates and 1.35 for that worst shape.
- The worst shape still parses at 17 levels in every edition, and the
  parser refuses it at 18, so 17 is the ceiling. The parser runs with
  `maxRuleDepth` (1,024, the parser's ceiling): its default of 256 rules
  would stop that shape at 16.
- The engine-slimming follow-up to #22210 is expected to bring back 64.

## Quick Start

```dart
import 'package:coding_adventures_vhdl_parser/coding_adventures_vhdl_parser.dart';

void main() {
  final ast = parseVhdl('entity e is end entity e;', version: '2008');
  print(ast.ruleName); // 'design_file'
}
```

## Development & Testing

```bash
sh BUILD   # Format, analyze, conformance test, and coverage (>= 95%)
```
