// AUTO-GENERATED FILE - DO NOT EDIT
// Source: code/grammars/flow_matic/flow_matic.grammar
// Regenerate with: grammar-tools compile-grammar <source.grammar>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammar = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(
        name: "program",
        body: Sequence(elements: [
          Repetition(element: RuleReference("statement", isToken: false)),
          Optional(element: RuleReference("program_end", isToken: false))
        ]),
        lineNumber: 46),
    GrammarRule(
        name: "program_end",
        body: Sequence(elements: [
          RuleReference("LPAREN", isToken: true),
          Literal("END"),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 47),
    GrammarRule(
        name: "statement",
        body: Sequence(elements: [
          RuleReference("LPAREN", isToken: true),
          RuleReference("NUMBER", isToken: true),
          RuleReference("RPAREN", isToken: true),
          RuleReference("clause", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("SEMICOLON", isToken: true),
            RuleReference("clause", isToken: false)
          ])),
          RuleReference("PERIOD", isToken: true)
        ]),
        lineNumber: 54),
    GrammarRule(
        name: "clause",
        body: Alternation(choices: [
          RuleReference("input_clause", isToken: false),
          RuleReference("output_clause", isToken: false),
          RuleReference("hsp_clause", isToken: false),
          RuleReference("compare_clause", isToken: false),
          RuleReference("if_clause", isToken: false),
          RuleReference("otherwise_clause", isToken: false),
          RuleReference("transfer_clause", isToken: false),
          RuleReference("move_clause", isToken: false),
          RuleReference("jump_clause", isToken: false),
          RuleReference("read_item_clause", isToken: false),
          RuleReference("write_item_clause", isToken: false),
          RuleReference("test_clause", isToken: false),
          RuleReference("rewind_clause", isToken: false),
          RuleReference("closeout_clause", isToken: false),
          RuleReference("stop_clause", isToken: false)
        ]),
        lineNumber: 63),
    GrammarRule(
        name: "input_clause",
        body: Sequence(elements: [
          Literal("INPUT"),
          RuleReference("file_pair", isToken: false),
          Repetition(element: RuleReference("file_pair", isToken: false))
        ]),
        lineNumber: 74),
    GrammarRule(
        name: "output_clause",
        body: Sequence(elements: [
          Literal("OUTPUT"),
          RuleReference("file_pair", isToken: false),
          Repetition(element: RuleReference("file_pair", isToken: false))
        ]),
        lineNumber: 75),
    GrammarRule(
        name: "file_pair",
        body: Sequence(elements: [
          RuleReference("NAME", isToken: true),
          RuleReference("NAME", isToken: true)
        ]),
        lineNumber: 76),
    GrammarRule(
        name: "hsp_clause",
        body: Sequence(
            elements: [Literal("HSP"), RuleReference("NAME", isToken: true)]),
        lineNumber: 77),
    GrammarRule(
        name: "compare_clause",
        body: Sequence(elements: [
          Literal("COMPARE"),
          RuleReference("field", isToken: false),
          Literal("WITH"),
          RuleReference("field", isToken: false)
        ]),
        lineNumber: 83),
    GrammarRule(
        name: "field",
        body: Sequence(elements: [
          RuleReference("NAME", isToken: true),
          RuleReference("LPAREN", isToken: true),
          RuleReference("NAME", isToken: true),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 84),
    GrammarRule(
        name: "if_clause",
        body: Sequence(elements: [
          Literal("IF"),
          RuleReference("condition", isToken: false),
          Literal("GO"),
          Literal("TO"),
          RuleReference("target", isToken: false)
        ]),
        lineNumber: 88),
    GrammarRule(
        name: "otherwise_clause",
        body: Sequence(elements: [
          Literal("OTHERWISE"),
          Literal("GO"),
          Literal("TO"),
          RuleReference("target", isToken: false)
        ]),
        lineNumber: 89),
    GrammarRule(
        name: "condition",
        body: Alternation(choices: [
          Literal("GREATER"),
          Literal("EQUAL"),
          Literal("LESS"),
          Group(
              element: Sequence(
                  elements: [Literal("END"), Literal("OF"), Literal("DATA")]))
        ]),
        lineNumber: 90),
    GrammarRule(
        name: "target",
        body: Sequence(elements: [
          Literal("OPERATION"),
          RuleReference("NUMBER", isToken: true)
        ]),
        lineNumber: 91),
    GrammarRule(
        name: "transfer_clause",
        body: Sequence(elements: [
          Literal("TRANSFER"),
          RuleReference("NAME", isToken: true),
          Literal("TO"),
          RuleReference("NAME", isToken: true)
        ]),
        lineNumber: 94),
    GrammarRule(
        name: "move_clause",
        body: Sequence(elements: [
          Literal("MOVE"),
          RuleReference("field", isToken: false),
          Literal("TO"),
          RuleReference("field", isToken: false)
        ]),
        lineNumber: 95),
    GrammarRule(
        name: "jump_clause",
        body: Sequence(elements: [
          Literal("JUMP"),
          Literal("TO"),
          RuleReference("target", isToken: false)
        ]),
        lineNumber: 96),
    GrammarRule(
        name: "read_item_clause",
        body: Sequence(elements: [
          Literal("READ-ITEM"),
          RuleReference("NAME", isToken: true)
        ]),
        lineNumber: 99),
    GrammarRule(
        name: "write_item_clause",
        body: Sequence(elements: [
          Literal("WRITE-ITEM"),
          RuleReference("NAME", isToken: true)
        ]),
        lineNumber: 100),
    GrammarRule(
        name: "test_clause",
        body: Sequence(elements: [
          Literal("TEST"),
          RuleReference("field", isToken: false),
          Literal("AGAINST"),
          Group(
              element: Alternation(choices: [
            RuleReference("NAME", isToken: true),
            RuleReference("NUMBER", isToken: true)
          ]))
        ]),
        lineNumber: 106),
    GrammarRule(
        name: "rewind_clause",
        body: Sequence(elements: [
          Literal("REWIND"),
          RuleReference("NAME", isToken: true)
        ]),
        lineNumber: 107),
    GrammarRule(
        name: "closeout_clause",
        body: Sequence(elements: [
          Literal("CLOSE-OUT"),
          Literal("FILES"),
          RuleReference("NAME", isToken: true),
          Repetition(
              element: Sequence(elements: [
            RuleReference("SEMICOLON", isToken: true),
            RuleReference("NAME", isToken: true)
          ]))
        ]),
        lineNumber: 113),
    GrammarRule(
        name: "stop_clause",
        body: Sequence(elements: [
          Literal("STOP"),
          Optional(
              element: Sequence(elements: [
            RuleReference("LPAREN", isToken: true),
            Literal("END"),
            RuleReference("RPAREN", isToken: true)
          ]))
        ]),
        lineNumber: 116),
  ],
);
