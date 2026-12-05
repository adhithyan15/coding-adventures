// AUTO-GENERATED FILE - DO NOT EDIT
// Source: iso.grammar
// Regenerate with: grammar-tools compile-grammar <source.grammar>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammar = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(
        name: "program",
        body: Repetition(element: RuleReference("statement", isToken: false)),
        lineNumber: 16),
    GrammarRule(
        name: "statement",
        body: Alternation(choices: [
          RuleReference("query_statement", isToken: false),
          RuleReference("dcg_statement", isToken: false),
          RuleReference("probabilistic_rule_statement", isToken: false),
          RuleReference("probabilistic_fact_statement", isToken: false),
          RuleReference("rule_statement", isToken: false),
          RuleReference("fact_statement", isToken: false)
        ]),
        lineNumber: 18),
    GrammarRule(
        name: "query_statement",
        body: Sequence(elements: [
          RuleReference("QUERY", isToken: true),
          RuleReference("goal", isToken: false),
          RuleReference("DOT", isToken: true)
        ]),
        lineNumber: 21),
    GrammarRule(
        name: "dcg_statement",
        body: Sequence(elements: [
          RuleReference("callable_term", isToken: false),
          RuleReference("DCG", isToken: true),
          RuleReference("dcg_body", isToken: false),
          RuleReference("DOT", isToken: true)
        ]),
        lineNumber: 22),
    GrammarRule(
        name: "rule_statement",
        body: Sequence(elements: [
          RuleReference("callable_term", isToken: false),
          RuleReference("RULE", isToken: true),
          RuleReference("goal", isToken: false),
          RuleReference("DOT", isToken: true)
        ]),
        lineNumber: 23),
    GrammarRule(
        name: "fact_statement",
        body: Sequence(elements: [
          RuleReference("callable_term", isToken: false),
          RuleReference("DOT", isToken: true)
        ]),
        lineNumber: 24),
    GrammarRule(
        name: "probabilistic_fact_statement",
        body: Sequence(elements: [
          RuleReference("probability", isToken: false),
          RuleReference("PROB_SEP", isToken: true),
          RuleReference("callable_term", isToken: false),
          RuleReference("DOT", isToken: true)
        ]),
        lineNumber: 31),
    GrammarRule(
        name: "probabilistic_rule_statement",
        body: Sequence(elements: [
          RuleReference("probability", isToken: false),
          RuleReference("PROB_SEP", isToken: true),
          RuleReference("callable_term", isToken: false),
          RuleReference("RULE", isToken: true),
          RuleReference("goal", isToken: false),
          RuleReference("DOT", isToken: true)
        ]),
        lineNumber: 32),
    GrammarRule(
        name: "probability",
        body: Alternation(choices: [
          RuleReference("FLOAT", isToken: true),
          RuleReference("INTEGER", isToken: true)
        ]),
        lineNumber: 33),
    GrammarRule(
        name: "goal",
        body: RuleReference("disjunction", isToken: false),
        lineNumber: 35),
    GrammarRule(
        name: "disjunction",
        body: Sequence(elements: [
          RuleReference("conjunction", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("SEMICOLON", isToken: true),
            RuleReference("conjunction", isToken: false)
          ]))
        ]),
        lineNumber: 36),
    GrammarRule(
        name: "conjunction",
        body: Sequence(elements: [
          RuleReference("goal_primary", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("goal_primary", isToken: false)
          ]))
        ]),
        lineNumber: 37),
    GrammarRule(
        name: "goal_primary",
        body: Alternation(choices: [
          RuleReference("CUT", isToken: true),
          RuleReference("grouped_goal", isToken: false),
          RuleReference("naf_goal", isToken: false),
          RuleReference("equality_goal", isToken: false),
          RuleReference("callable_goal", isToken: false)
        ]),
        lineNumber: 38),
    GrammarRule(
        name: "grouped_goal",
        body: Sequence(elements: [
          RuleReference("LPAREN", isToken: true),
          RuleReference("goal", isToken: false),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 39),
    GrammarRule(
        name: "naf_goal",
        body: Sequence(elements: [
          RuleReference("NAF", isToken: true),
          RuleReference("goal_primary", isToken: false)
        ]),
        lineNumber: 40),
    GrammarRule(
        name: "equality_goal",
        body: Sequence(elements: [
          RuleReference("term", isToken: false),
          RuleReference("equality_operator", isToken: false),
          RuleReference("term", isToken: false)
        ]),
        lineNumber: 41),
    GrammarRule(
        name: "callable_goal",
        body: RuleReference("callable_term", isToken: false),
        lineNumber: 42),
    GrammarRule(
        name: "dcg_body",
        body: RuleReference("dcg_disjunction", isToken: false),
        lineNumber: 44),
    GrammarRule(
        name: "dcg_disjunction",
        body: Sequence(elements: [
          RuleReference("dcg_conjunction", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("SEMICOLON", isToken: true),
            RuleReference("dcg_conjunction", isToken: false)
          ]))
        ]),
        lineNumber: 45),
    GrammarRule(
        name: "dcg_conjunction",
        body: Sequence(elements: [
          RuleReference("dcg_primary", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("dcg_primary", isToken: false)
          ]))
        ]),
        lineNumber: 46),
    GrammarRule(
        name: "dcg_primary",
        body: Alternation(choices: [
          RuleReference("CUT", isToken: true),
          RuleReference("grouped_dcg_body", isToken: false),
          RuleReference("braced_goal", isToken: false),
          RuleReference("equality_goal", isToken: false),
          RuleReference("list_term", isToken: false),
          RuleReference("callable_goal", isToken: false)
        ]),
        lineNumber: 47),
    GrammarRule(
        name: "grouped_dcg_body",
        body: Sequence(elements: [
          RuleReference("LPAREN", isToken: true),
          RuleReference("dcg_body", isToken: false),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 49),
    GrammarRule(
        name: "braced_goal",
        body: Sequence(elements: [
          RuleReference("LCURLY", isToken: true),
          RuleReference("goal", isToken: false),
          RuleReference("RCURLY", isToken: true)
        ]),
        lineNumber: 50),
    GrammarRule(
        name: "equality_operator",
        body: Alternation(choices: [Literal("="), Literal("\\=")]),
        lineNumber: 52),
    GrammarRule(
        name: "callable_term",
        body: Alternation(choices: [
          RuleReference("compound_term", isToken: false),
          RuleReference("atom_term", isToken: false)
        ]),
        lineNumber: 54),
    GrammarRule(
        name: "term",
        body: Alternation(choices: [
          RuleReference("list_term", isToken: false),
          RuleReference("compound_term", isToken: false),
          RuleReference("atom_term", isToken: false),
          RuleReference("variable_term", isToken: false),
          RuleReference("anonymous_term", isToken: false),
          RuleReference("number_term", isToken: false),
          RuleReference("string_term", isToken: false)
        ]),
        lineNumber: 55),
    GrammarRule(
        name: "compound_term",
        body: Sequence(elements: [
          RuleReference("atom_token", isToken: false),
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("term_arguments", isToken: false)),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 58),
    GrammarRule(
        name: "term_arguments",
        body: Sequence(elements: [
          RuleReference("term", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("term", isToken: false)
          ]))
        ]),
        lineNumber: 59),
    GrammarRule(
        name: "list_term",
        body: Sequence(elements: [
          RuleReference("LBRACKET", isToken: true),
          Optional(element: RuleReference("list_body", isToken: false)),
          RuleReference("RBRACKET", isToken: true)
        ]),
        lineNumber: 61),
    GrammarRule(
        name: "list_body",
        body: Sequence(elements: [
          RuleReference("term", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("term", isToken: false)
          ])),
          Optional(
              element: Sequence(elements: [
            RuleReference("BAR", isToken: true),
            RuleReference("term", isToken: false)
          ]))
        ]),
        lineNumber: 62),
    GrammarRule(
        name: "atom_term",
        body: RuleReference("atom_token", isToken: false),
        lineNumber: 64),
    GrammarRule(
        name: "atom_token",
        body: RuleReference("ATOM", isToken: true),
        lineNumber: 65),
    GrammarRule(
        name: "variable_term",
        body: RuleReference("VARIABLE", isToken: true),
        lineNumber: 66),
    GrammarRule(
        name: "anonymous_term",
        body: RuleReference("ANON_VAR", isToken: true),
        lineNumber: 67),
    GrammarRule(
        name: "number_term",
        body: Alternation(choices: [
          RuleReference("FLOAT", isToken: true),
          RuleReference("INTEGER", isToken: true)
        ]),
        lineNumber: 68),
    GrammarRule(
        name: "string_term",
        body: RuleReference("STRING", isToken: true),
        lineNumber: 69),
  ],
);
