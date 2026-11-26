// AUTO-GENERATED FILE - DO NOT EDIT
// Source: code/grammars/wolfram/wolfram.grammar
// Regenerate with: grammar-tools compile-grammar <source.grammar>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammar = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(
        name: "program",
        body: Repetition(
            element: RuleReference("statement_line", isToken: false)),
        lineNumber: 51),
    GrammarRule(
        name: "statement_line",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("statement", isToken: false),
            Group(
                element: Alternation(choices: [
              RuleReference("NEWLINE", isToken: true),
              RuleReference("SEMI", isToken: true)
            ]))
          ]),
          RuleReference("statement", isToken: false),
          RuleReference("NEWLINE", isToken: true),
          RuleReference("SEMI", isToken: true)
        ]),
        lineNumber: 55),
    GrammarRule(
        name: "statement",
        body: RuleReference("expr", isToken: false),
        lineNumber: 60),
    GrammarRule(
        name: "expr",
        body: RuleReference("assignment", isToken: false),
        lineNumber: 62),
    GrammarRule(
        name: "assignment",
        body: Sequence(elements: [
          RuleReference("replaceall", isToken: false),
          Optional(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("SET", isToken: true),
              RuleReference("SETDELAYED", isToken: true)
            ])),
            RuleReference("assignment", isToken: false)
          ]))
        ]),
        lineNumber: 65),
    GrammarRule(
        name: "replaceall",
        body: Sequence(elements: [
          RuleReference("rule", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("REPLACEALL", isToken: true),
              RuleReference("REPLACEREPEATED", isToken: true)
            ])),
            RuleReference("rule", isToken: false)
          ]))
        ]),
        lineNumber: 73),
    GrammarRule(
        name: "rule",
        body: Sequence(elements: [
          RuleReference("condition", isToken: false),
          Optional(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("RULE", isToken: true),
              RuleReference("RULEDELAYED", isToken: true)
            ])),
            RuleReference("rule", isToken: false)
          ]))
        ]),
        lineNumber: 77),
    GrammarRule(
        name: "condition",
        body: Sequence(elements: [
          RuleReference("alternatives", isToken: false),
          Optional(
              element: Sequence(elements: [
            RuleReference("CONDITION", isToken: true),
            RuleReference("condition", isToken: false)
          ]))
        ]),
        lineNumber: 83),
    GrammarRule(
        name: "alternatives",
        body: Sequence(elements: [
          RuleReference("logical_or", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("ALTERNATIVES", isToken: true),
            RuleReference("logical_or", isToken: false)
          ]))
        ]),
        lineNumber: 88),
    GrammarRule(
        name: "logical_or",
        body: Sequence(elements: [
          RuleReference("logical_and", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("OR", isToken: true),
            RuleReference("logical_and", isToken: false)
          ]))
        ]),
        lineNumber: 90),
    GrammarRule(
        name: "logical_and",
        body: Sequence(elements: [
          RuleReference("logical_not", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("AND", isToken: true),
            RuleReference("logical_not", isToken: false)
          ]))
        ]),
        lineNumber: 91),
    GrammarRule(
        name: "logical_not",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("NOT", isToken: true),
            RuleReference("logical_not", isToken: false)
          ]),
          RuleReference("amp", isToken: false)
        ]),
        lineNumber: 92),
    GrammarRule(
        name: "amp",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("comparison", isToken: false),
            RuleReference("AMP", isToken: true),
            Repetition(element: RuleReference("AMP", isToken: true)),
            Repetition(element: RuleReference("amp_apply", isToken: false))
          ]),
          RuleReference("comparison", isToken: false)
        ]),
        lineNumber: 115),
    GrammarRule(
        name: "amp_apply",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("LBRACKET", isToken: true),
            Optional(element: RuleReference("arglist", isToken: false)),
            RuleReference("RBRACKET", isToken: true)
          ]),
          Sequence(elements: [
            RuleReference("LDBRACKET", isToken: true),
            RuleReference("arglist", isToken: false),
            RuleReference("RBRACKET", isToken: true),
            RuleReference("RBRACKET", isToken: true)
          ])
        ]),
        lineNumber: 120),
    GrammarRule(
        name: "comparison",
        body: Sequence(elements: [
          RuleReference("additive", isToken: false),
          Optional(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("EQUAL", isToken: true),
              RuleReference("UNEQUAL", isToken: true),
              RuleReference("LESS", isToken: true),
              RuleReference("GREATER", isToken: true),
              RuleReference("LE", isToken: true),
              RuleReference("GE", isToken: true)
            ])),
            RuleReference("additive", isToken: false)
          ]))
        ]),
        lineNumber: 124),
    GrammarRule(
        name: "additive",
        body: Sequence(elements: [
          RuleReference("multiplicative", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("PLUS", isToken: true),
              RuleReference("MINUS", isToken: true)
            ])),
            RuleReference("multiplicative", isToken: false)
          ]))
        ]),
        lineNumber: 126),
    GrammarRule(
        name: "multiplicative",
        body: Sequence(elements: [
          RuleReference("unary", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("TIMES", isToken: true),
              RuleReference("SLASH", isToken: true)
            ])),
            RuleReference("unary", isToken: false)
          ]))
        ]),
        lineNumber: 127),
    GrammarRule(
        name: "unary",
        body: Alternation(choices: [
          Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("MINUS", isToken: true),
              RuleReference("PLUS", isToken: true)
            ])),
            RuleReference("unary", isToken: false)
          ]),
          RuleReference("power", isToken: false)
        ]),
        lineNumber: 130),
    GrammarRule(
        name: "power",
        body: Sequence(elements: [
          RuleReference("mapapply", isToken: false),
          Optional(
              element: Sequence(elements: [
            RuleReference("POWER", isToken: true),
            RuleReference("unary", isToken: false)
          ]))
        ]),
        lineNumber: 133),
    GrammarRule(
        name: "mapapply",
        body: Sequence(elements: [
          RuleReference("patterntest", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("MAP", isToken: true),
              RuleReference("APPLY", isToken: true)
            ])),
            RuleReference("patterntest", isToken: false)
          ]))
        ]),
        lineNumber: 142),
    GrammarRule(
        name: "patterntest",
        body: Sequence(elements: [
          RuleReference("postfix", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("PATTERNTEST", isToken: true),
            RuleReference("postfix", isToken: false)
          ]))
        ]),
        lineNumber: 149),
    GrammarRule(
        name: "postfix",
        body: Sequence(elements: [
          RuleReference("atom", isToken: false),
          Repetition(
              element: Alternation(choices: [
            Sequence(elements: [
              RuleReference("LBRACKET", isToken: true),
              Optional(element: RuleReference("arglist", isToken: false)),
              RuleReference("RBRACKET", isToken: true)
            ]),
            Sequence(elements: [
              RuleReference("LDBRACKET", isToken: true),
              RuleReference("arglist", isToken: false),
              RuleReference("RBRACKET", isToken: true),
              RuleReference("RBRACKET", isToken: true)
            ])
          ]))
        ]),
        lineNumber: 163),
    GrammarRule(
        name: "arglist",
        body: Sequence(elements: [
          RuleReference("expr", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("expr", isToken: false)
          ]))
        ]),
        lineNumber: 165),
    GrammarRule(
        name: "atom",
        body: Alternation(choices: [
          RuleReference("slot", isToken: false),
          RuleReference("NUMBER", isToken: true),
          RuleReference("STRING", isToken: true),
          Sequence(elements: [
            RuleReference("NAME", isToken: true),
            Optional(
                element: Sequence(elements: [
              RuleReference("BLANK", isToken: true),
              Optional(element: RuleReference("NAME", isToken: true))
            ]))
          ]),
          Sequence(elements: [
            RuleReference("BLANK", isToken: true),
            Optional(element: RuleReference("NAME", isToken: true))
          ]),
          RuleReference("list", isToken: false),
          RuleReference("group", isToken: false)
        ]),
        lineNumber: 175),
    GrammarRule(
        name: "slot",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("HASH", isToken: true),
            Optional(element: RuleReference("NUMBER", isToken: true))
          ]),
          RuleReference("SLOTSEQ", isToken: true)
        ]),
        lineNumber: 191),
    GrammarRule(
        name: "list",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          Optional(element: RuleReference("arglist", isToken: false)),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 193),
    GrammarRule(
        name: "group",
        body: Sequence(elements: [
          RuleReference("LPAREN", isToken: true),
          RuleReference("expr", isToken: false),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 194),
  ],
);
