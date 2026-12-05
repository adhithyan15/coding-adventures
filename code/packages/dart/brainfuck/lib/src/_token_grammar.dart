// AUTO-GENERATED FILE - DO NOT EDIT
// Source: code/grammars/brainfuck/brainfuck.tokens
// Regenerate with: grammar-tools compile-tokens <source.tokens>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final tokenGrammar = TokenGrammar(
  version: 1,
  caseInsensitive: false,
  definitions: [
    TokenDefinition(
        name: "RIGHT",
        pattern: ">",
        isRegex: false,
        lineNumber: 23,
        alias: null),
    TokenDefinition(
        name: "LEFT",
        pattern: "<",
        isRegex: false,
        lineNumber: 24,
        alias: null),
    TokenDefinition(
        name: "INC", pattern: "+", isRegex: false, lineNumber: 29, alias: null),
    TokenDefinition(
        name: "DEC", pattern: "-", isRegex: false, lineNumber: 30, alias: null),
    TokenDefinition(
        name: "OUTPUT",
        pattern: ".",
        isRegex: false,
        lineNumber: 35,
        alias: null),
    TokenDefinition(
        name: "INPUT",
        pattern: ",",
        isRegex: false,
        lineNumber: 36,
        alias: null),
    TokenDefinition(
        name: "LOOP_START",
        pattern: "[",
        isRegex: false,
        lineNumber: 41,
        alias: null),
    TokenDefinition(
        name: "LOOP_END",
        pattern: "]",
        isRegex: false,
        lineNumber: 42,
        alias: null),
  ],
  keywords: const [],
  mode: null,
  skipDefinitions: [
    TokenDefinition(
        name: "WHITESPACE",
        pattern: "[ \\t\\r\\n]+",
        isRegex: true,
        lineNumber: 65,
        alias: null),
    TokenDefinition(
        name: "COMMENT",
        pattern: "[^><+\\x2D.,\\[\\] \\t\\r\\n]+",
        isRegex: true,
        lineNumber: 66,
        alias: null),
  ],
  reservedKeywords: const [],
  escapeMode: null,
  errorDefinitions: const [],
  groups: const {},
  caseSensitive: true,
  layoutKeywords: const [],
  contextKeywords: const [],
  softKeywords: const [],
  startMode: null,
  transitions: const [],
);
