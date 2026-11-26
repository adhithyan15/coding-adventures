// AUTO-GENERATED FILE - DO NOT EDIT
// Source: code/grammars/jsdoc/jsdoc.grammar
// Regenerate with: grammar-tools compile-grammar <source.grammar>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammar = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(
        name: "document",
        body: Sequence(elements: [
          Optional(element: RuleReference("description_line", isToken: false)),
          Repetition(element: RuleReference("tag", isToken: false))
        ]),
        lineNumber: 20),
    GrammarRule(
        name: "description_line",
        body: Sequence(elements: [
          RuleReference("DESCRIPTION_TEXT", isToken: true),
          RuleReference("NEWLINE", isToken: true)
        ]),
        lineNumber: 25),
    GrammarRule(
        name: "tag",
        body: Alternation(choices: [
          RuleReference("type_tag", isToken: false),
          RuleReference("param_tag", isToken: false),
          RuleReference("returns_tag", isToken: false),
          RuleReference("unknown_tag", isToken: false)
        ]),
        lineNumber: 43),
    GrammarRule(
        name: "type_tag",
        body: Sequence(elements: [
          RuleReference("AT_TAG", isToken: true),
          RuleReference("type_expression", isToken: false),
          RuleReference("NEWLINE", isToken: true)
        ]),
        lineNumber: 51),
    GrammarRule(
        name: "param_tag",
        body: Sequence(elements: [
          RuleReference("AT_TAG", isToken: true),
          RuleReference("type_expression", isToken: false),
          RuleReference("name_path", isToken: false),
          Optional(
              element:
                  RuleReference("description_line_trailing", isToken: false)),
          RuleReference("NEWLINE", isToken: true)
        ]),
        lineNumber: 57),
    GrammarRule(
        name: "returns_tag",
        body: Sequence(elements: [
          RuleReference("AT_TAG", isToken: true),
          RuleReference("type_expression", isToken: false),
          Optional(
              element:
                  RuleReference("description_line_trailing", isToken: false)),
          RuleReference("NEWLINE", isToken: true)
        ]),
        lineNumber: 60),
    GrammarRule(
        name: "unknown_tag",
        body: Sequence(elements: [
          RuleReference("AT_TAG", isToken: true),
          Repetition(
              element: RuleReference("tag_payload_token", isToken: false)),
          RuleReference("NEWLINE", isToken: true)
        ]),
        lineNumber: 63),
    GrammarRule(
        name: "tag_payload_token",
        body: Alternation(choices: [
          RuleReference("LBRACE", isToken: true),
          RuleReference("RBRACE", isToken: true),
          RuleReference("LBRACKET", isToken: true),
          RuleReference("RBRACKET", isToken: true),
          RuleReference("LPAREN", isToken: true),
          RuleReference("RPAREN", isToken: true),
          RuleReference("ANGLE_OPEN", isToken: true),
          RuleReference("ANGLE_CLOSE", isToken: true),
          RuleReference("PIPE", isToken: true),
          RuleReference("AMP", isToken: true),
          RuleReference("COMMA", isToken: true),
          RuleReference("COLON", isToken: true),
          RuleReference("EQUALS", isToken: true),
          RuleReference("ELLIPSIS", isToken: true),
          RuleReference("QUESTION", isToken: true),
          RuleReference("BANG", isToken: true),
          RuleReference("STAR", isToken: true),
          RuleReference("ARROW", isToken: true),
          RuleReference("DOT", isToken: true),
          RuleReference("NAME", isToken: true),
          RuleReference("NUMBER", isToken: true),
          RuleReference("STRING", isToken: true),
          RuleReference("DESCRIPTION_TEXT", isToken: true)
        ]),
        lineNumber: 68),
    GrammarRule(
        name: "description_line_trailing",
        body: RuleReference("DESCRIPTION_TEXT", isToken: true),
        lineNumber: 94),
    GrammarRule(
        name: "type_expression",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          RuleReference("type", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 106),
    GrammarRule(
        name: "type",
        body: Alternation(choices: [
          RuleReference("nullable_type", isToken: false),
          RuleReference("non_nullable_type", isToken: false),
          RuleReference("variadic_type", isToken: false),
          RuleReference("optional_type", isToken: false),
          RuleReference("primary_type", isToken: false)
        ]),
        lineNumber: 111),
    GrammarRule(
        name: "nullable_type",
        body: Sequence(elements: [
          RuleReference("QUESTION", isToken: true),
          RuleReference("primary_type", isToken: false)
        ]),
        lineNumber: 118),
    GrammarRule(
        name: "non_nullable_type",
        body: Sequence(elements: [
          RuleReference("BANG", isToken: true),
          RuleReference("primary_type", isToken: false)
        ]),
        lineNumber: 121),
    GrammarRule(
        name: "variadic_type",
        body: Sequence(elements: [
          RuleReference("ELLIPSIS", isToken: true),
          RuleReference("primary_type", isToken: false)
        ]),
        lineNumber: 125),
    GrammarRule(
        name: "optional_type",
        body: Sequence(elements: [
          RuleReference("primary_type", isToken: false),
          RuleReference("EQUALS", isToken: true)
        ]),
        lineNumber: 128),
    GrammarRule(
        name: "primary_type",
        body: Alternation(choices: [
          RuleReference("array_type", isToken: false),
          RuleReference("nominal_type", isToken: false),
          RuleReference("parenthesized_type", isToken: false),
          RuleReference("wildcard_type", isToken: false)
        ]),
        lineNumber: 132),
    GrammarRule(
        name: "nominal_type",
        body: Sequence(elements: [
          RuleReference("NAME", isToken: true),
          Repetition(
              element: Sequence(elements: [
            RuleReference("DOT", isToken: true),
            RuleReference("NAME", isToken: true)
          ]))
        ]),
        lineNumber: 138),
    GrammarRule(
        name: "array_type",
        body: Sequence(elements: [
          RuleReference("nominal_type", isToken: false),
          RuleReference("LBRACKET", isToken: true),
          RuleReference("RBRACKET", isToken: true),
          Repetition(
              element: Sequence(elements: [
            RuleReference("LBRACKET", isToken: true),
            RuleReference("RBRACKET", isToken: true)
          ]))
        ]),
        lineNumber: 142),
    GrammarRule(
        name: "parenthesized_type",
        body: Sequence(elements: [
          RuleReference("LPAREN", isToken: true),
          RuleReference("type", isToken: false),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 146),
    GrammarRule(
        name: "wildcard_type",
        body: RuleReference("STAR", isToken: true),
        lineNumber: 149),
    GrammarRule(
        name: "name_path",
        body: Alternation(choices: [
          RuleReference("bracket_name", isToken: false),
          RuleReference("dotted_name", isToken: false)
        ]),
        lineNumber: 153),
    GrammarRule(
        name: "dotted_name",
        body: Sequence(elements: [
          RuleReference("NAME", isToken: true),
          Repetition(
              element: Sequence(elements: [
            RuleReference("DOT", isToken: true),
            RuleReference("NAME", isToken: true)
          ]))
        ]),
        lineNumber: 155),
    GrammarRule(
        name: "bracket_name",
        body: Sequence(elements: [
          RuleReference("LBRACKET", isToken: true),
          RuleReference("NAME", isToken: true),
          Optional(
              element: Sequence(elements: [
            RuleReference("EQUALS", isToken: true),
            RuleReference("default_expr", isToken: false)
          ])),
          RuleReference("RBRACKET", isToken: true)
        ]),
        lineNumber: 157),
    GrammarRule(
        name: "default_expr",
        body: Alternation(choices: [
          RuleReference("NAME", isToken: true),
          RuleReference("NUMBER", isToken: true),
          RuleReference("STRING", isToken: true)
        ]),
        lineNumber: 161),
  ],
);
