// AUTO-GENERATED FILE - DO NOT EDIT
// Source: code/grammars/brainfuck/brainfuck.grammar
// Regenerate with: grammar-tools compile-grammar <source.grammar>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammar = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(
        name: "program",
        body: Repetition(element: RuleReference("instruction", isToken: false)),
        lineNumber: 15),
    GrammarRule(
        name: "instruction",
        body: Alternation(choices: [
          RuleReference("loop", isToken: false),
          RuleReference("command", isToken: false)
        ]),
        lineNumber: 21),
    GrammarRule(
        name: "loop",
        body: Sequence(elements: [
          RuleReference("LOOP_START", isToken: true),
          Repetition(element: RuleReference("instruction", isToken: false)),
          RuleReference("LOOP_END", isToken: true)
        ]),
        lineNumber: 27),
    GrammarRule(
        name: "command",
        body: Alternation(choices: [
          RuleReference("RIGHT", isToken: true),
          RuleReference("LEFT", isToken: true),
          RuleReference("INC", isToken: true),
          RuleReference("DEC", isToken: true),
          RuleReference("OUTPUT", isToken: true),
          RuleReference("INPUT", isToken: true)
        ]),
        lineNumber: 32),
  ],
);
