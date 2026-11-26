// AUTO-GENERATED FILE - DO NOT EDIT
// Source: code/grammars/q/q.grammar
// Regenerate with: grammar-tools compile-grammar <source.grammar>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammar = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(
        name: "program",
        body: Repetition(element: RuleReference("line", isToken: false)),
        lineNumber: 150),
    GrammarRule(
        name: "line",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("statement", isToken: false),
            RuleReference("NEWLINE", isToken: true)
          ]),
          RuleReference("statement", isToken: false),
          RuleReference("NEWLINE", isToken: true)
        ]),
        lineNumber: 152),
    GrammarRule(
        name: "statement",
        body: RuleReference("assignment", isToken: false),
        lineNumber: 156),
    GrammarRule(
        name: "assignment",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("NAME", isToken: true),
            RuleReference("COLON", isToken: true),
            RuleReference("assignment", isToken: false)
          ]),
          RuleReference("noun_expr", isToken: false)
        ]),
        lineNumber: 165),
    GrammarRule(
        name: "noun_expr",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("term", isToken: false),
            Optional(
                element: Alternation(choices: [
              Sequence(elements: [
                RuleReference("verb_expr", isToken: false),
                RuleReference("noun_expr", isToken: false)
              ]),
              RuleReference("noun_expr", isToken: false)
            ]))
          ]),
          Sequence(elements: [
            RuleReference("verb_expr", isToken: false),
            RuleReference("noun_expr", isToken: false)
          ])
        ]),
        lineNumber: 179),
    GrammarRule(
        name: "term",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("NUMBER", isToken: true),
            Repetition(element: RuleReference("NUMBER", isToken: true))
          ]),
          RuleReference("NAME", isToken: true),
          RuleReference("function_literal", isToken: false),
          Sequence(elements: [
            RuleReference("LPAREN", isToken: true),
            RuleReference("noun_expr", isToken: false),
            RuleReference("RPAREN", isToken: true)
          ]),
          RuleReference("list_literal", isToken: false)
        ]),
        lineNumber: 190),
    GrammarRule(
        name: "list_literal",
        body: Sequence(elements: [
          RuleReference("LPAREN", isToken: true),
          RuleReference("noun_expr", isToken: false),
          RuleReference("SEMICOLON", isToken: true),
          RuleReference("noun_expr", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("SEMICOLON", isToken: true),
            RuleReference("noun_expr", isToken: false)
          ])),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 216),
    GrammarRule(
        name: "function_literal",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          Optional(
              element: Sequence(elements: [
            RuleReference("LBRACKET", isToken: true),
            RuleReference("param_list", isToken: false),
            RuleReference("RBRACKET", isToken: true)
          ])),
          RuleReference("stmt_seq", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 226),
    GrammarRule(
        name: "param_list",
        body: Sequence(elements: [
          RuleReference("NAME", isToken: true),
          Repetition(
              element: Sequence(elements: [
            RuleReference("SEMICOLON", isToken: true),
            RuleReference("NAME", isToken: true)
          ]))
        ]),
        lineNumber: 234),
    GrammarRule(
        name: "stmt_seq",
        body: Sequence(elements: [
          RuleReference("statement", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("SEMICOLON", isToken: true),
            RuleReference("statement", isToken: false)
          ]))
        ]),
        lineNumber: 243),
    GrammarRule(
        name: "verb_expr",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("verb_primitive", isToken: false),
            Optional(
                element: Alternation(choices: [
              RuleReference("EACH", isToken: true),
              RuleReference("REDUCE", isToken: true),
              RuleReference("SCAN", isToken: true)
            ]))
          ]),
          RuleReference("NAME", isToken: true),
          RuleReference("function_literal", isToken: false)
        ]),
        lineNumber: 257),
    GrammarRule(
        name: "verb_primitive",
        body: Alternation(choices: [
          RuleReference("PLUS", isToken: true),
          RuleReference("MINUS", isToken: true),
          RuleReference("STAR", isToken: true),
          RuleReference("PERCENT", isToken: true),
          RuleReference("BANG", isToken: true),
          RuleReference("COMMA", isToken: true),
          RuleReference("HASH", isToken: true),
          RuleReference("UNDERSCORE", isToken: true),
          RuleReference("AMP", isToken: true),
          RuleReference("PIPE", isToken: true),
          RuleReference("TILDE", isToken: true),
          RuleReference("EQ", isToken: true),
          RuleReference("LT", isToken: true),
          RuleReference("GT", isToken: true),
          RuleReference("LE", isToken: true),
          RuleReference("GE", isToken: true),
          RuleReference("NE", isToken: true)
        ]),
        lineNumber: 267),
  ],
);
