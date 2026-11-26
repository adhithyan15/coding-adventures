// AUTO-GENERATED FILE - DO NOT EDIT
// Source: code/grammars/dartmouth_basic/dartmouth_basic.grammar
// Regenerate with: grammar-tools compile-grammar <source.grammar>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammar = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(
        name: "program",
        body: Repetition(element: RuleReference("line", isToken: false)),
        lineNumber: 70),
    GrammarRule(
        name: "line",
        body: Sequence(elements: [
          RuleReference("LINE_NUM", isToken: true),
          Optional(element: RuleReference("statement", isToken: false)),
          RuleReference("NEWLINE", isToken: true)
        ]),
        lineNumber: 81),
    GrammarRule(
        name: "statement",
        body: Alternation(choices: [
          RuleReference("let_stmt", isToken: false),
          RuleReference("print_stmt", isToken: false),
          RuleReference("input_stmt", isToken: false),
          RuleReference("if_stmt", isToken: false),
          RuleReference("goto_stmt", isToken: false),
          RuleReference("gosub_stmt", isToken: false),
          RuleReference("return_stmt", isToken: false),
          RuleReference("for_stmt", isToken: false),
          RuleReference("next_stmt", isToken: false),
          RuleReference("end_stmt", isToken: false),
          RuleReference("stop_stmt", isToken: false),
          RuleReference("rem_stmt", isToken: false),
          RuleReference("read_stmt", isToken: false),
          RuleReference("data_stmt", isToken: false),
          RuleReference("restore_stmt", isToken: false),
          RuleReference("dim_stmt", isToken: false),
          RuleReference("def_stmt", isToken: false)
        ]),
        lineNumber: 91),
    GrammarRule(
        name: "let_stmt",
        body: Sequence(elements: [
          Literal("LET"),
          RuleReference("variable", isToken: false),
          RuleReference("EQ", isToken: true),
          RuleReference("expr", isToken: false)
        ]),
        lineNumber: 121),
    GrammarRule(
        name: "print_stmt",
        body: Sequence(elements: [
          Literal("PRINT"),
          Optional(element: RuleReference("print_list", isToken: false))
        ]),
        lineNumber: 137),
    GrammarRule(
        name: "print_list",
        body: Sequence(elements: [
          RuleReference("print_item", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("print_sep", isToken: false),
            RuleReference("print_item", isToken: false)
          ])),
          Optional(element: RuleReference("print_sep", isToken: false))
        ]),
        lineNumber: 139),
    GrammarRule(
        name: "print_item",
        body: Alternation(choices: [
          RuleReference("STRING", isToken: true),
          RuleReference("expr", isToken: false)
        ]),
        lineNumber: 141),
    GrammarRule(
        name: "print_sep",
        body: Alternation(choices: [
          RuleReference("COMMA", isToken: true),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 143),
    GrammarRule(
        name: "input_stmt",
        body: Sequence(elements: [
          Literal("INPUT"),
          RuleReference("variable", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("variable", isToken: false)
          ]))
        ]),
        lineNumber: 155),
    GrammarRule(
        name: "if_stmt",
        body: Sequence(elements: [
          Literal("IF"),
          RuleReference("expr", isToken: false),
          RuleReference("relop", isToken: false),
          RuleReference("expr", isToken: false),
          Literal("THEN"),
          RuleReference("NUMBER", isToken: true)
        ]),
        lineNumber: 170),
    GrammarRule(
        name: "relop",
        body: Alternation(choices: [
          RuleReference("EQ", isToken: true),
          RuleReference("LT", isToken: true),
          RuleReference("GT", isToken: true),
          RuleReference("LE", isToken: true),
          RuleReference("GE", isToken: true),
          RuleReference("NE", isToken: true)
        ]),
        lineNumber: 172),
    GrammarRule(
        name: "goto_stmt",
        body: Sequence(elements: [
          Literal("GOTO"),
          RuleReference("NUMBER", isToken: true)
        ]),
        lineNumber: 183),
    GrammarRule(
        name: "gosub_stmt",
        body: Sequence(elements: [
          Literal("GOSUB"),
          RuleReference("NUMBER", isToken: true)
        ]),
        lineNumber: 198),
    GrammarRule(name: "return_stmt", body: Literal("RETURN"), lineNumber: 200),
    GrammarRule(
        name: "for_stmt",
        body: Sequence(elements: [
          Literal("FOR"),
          RuleReference("NAME", isToken: true),
          RuleReference("EQ", isToken: true),
          RuleReference("expr", isToken: false),
          Literal("TO"),
          RuleReference("expr", isToken: false),
          Optional(
              element: Sequence(elements: [
            Literal("STEP"),
            RuleReference("expr", isToken: false)
          ]))
        ]),
        lineNumber: 222),
    GrammarRule(
        name: "next_stmt",
        body: Sequence(
            elements: [Literal("NEXT"), RuleReference("NAME", isToken: true)]),
        lineNumber: 224),
    GrammarRule(name: "end_stmt", body: Literal("END"), lineNumber: 233),
    GrammarRule(name: "stop_stmt", body: Literal("STOP"), lineNumber: 234),
    GrammarRule(name: "rem_stmt", body: Literal("REM"), lineNumber: 247),
    GrammarRule(
        name: "read_stmt",
        body: Sequence(elements: [
          Literal("READ"),
          RuleReference("variable", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("variable", isToken: false)
          ]))
        ]),
        lineNumber: 264),
    GrammarRule(
        name: "data_stmt",
        body: Sequence(elements: [
          Literal("DATA"),
          Group(
              element: Alternation(choices: [
            RuleReference("NUMBER", isToken: true),
            RuleReference("STRING", isToken: true)
          ])),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            Group(
                element: Alternation(choices: [
              RuleReference("NUMBER", isToken: true),
              RuleReference("STRING", isToken: true)
            ]))
          ]))
        ]),
        lineNumber: 266),
    GrammarRule(
        name: "restore_stmt", body: Literal("RESTORE"), lineNumber: 268),
    GrammarRule(
        name: "dim_stmt",
        body: Sequence(elements: [
          Literal("DIM"),
          RuleReference("dim_decl", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("dim_decl", isToken: false)
          ]))
        ]),
        lineNumber: 281),
    GrammarRule(
        name: "dim_decl",
        body: Sequence(elements: [
          RuleReference("NAME", isToken: true),
          RuleReference("LPAREN", isToken: true),
          RuleReference("NUMBER", isToken: true),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("NUMBER", isToken: true)
          ])),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 283),
    GrammarRule(
        name: "def_stmt",
        body: Sequence(elements: [
          Literal("DEF"),
          RuleReference("USER_FN", isToken: true),
          RuleReference("LPAREN", isToken: true),
          RuleReference("NAME", isToken: true),
          RuleReference("RPAREN", isToken: true),
          RuleReference("EQ", isToken: true),
          RuleReference("expr", isToken: false)
        ]),
        lineNumber: 296),
    GrammarRule(
        name: "variable",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("NAME", isToken: true),
            RuleReference("LPAREN", isToken: true),
            RuleReference("expr", isToken: false),
            Repetition(
                element: Sequence(elements: [
              RuleReference("COMMA", isToken: true),
              RuleReference("expr", isToken: false)
            ])),
            RuleReference("RPAREN", isToken: true)
          ]),
          RuleReference("NAME", isToken: true)
        ]),
        lineNumber: 313),
    GrammarRule(
        name: "expr",
        body: Sequence(elements: [
          RuleReference("term", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("PLUS", isToken: true),
              RuleReference("MINUS", isToken: true)
            ])),
            RuleReference("term", isToken: false)
          ]))
        ]),
        lineNumber: 336),
    GrammarRule(
        name: "term",
        body: Sequence(elements: [
          RuleReference("power", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("STAR", isToken: true),
              RuleReference("SLASH", isToken: true)
            ])),
            RuleReference("power", isToken: false)
          ]))
        ]),
        lineNumber: 338),
    GrammarRule(
        name: "power",
        body: Sequence(elements: [
          RuleReference("unary", isToken: false),
          Optional(
              element: Sequence(elements: [
            RuleReference("CARET", isToken: true),
            RuleReference("power", isToken: false)
          ]))
        ]),
        lineNumber: 344),
    GrammarRule(
        name: "unary",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("MINUS", isToken: true),
            RuleReference("primary", isToken: false)
          ]),
          RuleReference("primary", isToken: false)
        ]),
        lineNumber: 349),
    GrammarRule(
        name: "primary",
        body: Alternation(choices: [
          RuleReference("NUMBER", isToken: true),
          RuleReference("STRING", isToken: true),
          Sequence(elements: [
            RuleReference("BUILTIN_FN", isToken: true),
            RuleReference("LPAREN", isToken: true),
            RuleReference("expr", isToken: false),
            RuleReference("RPAREN", isToken: true)
          ]),
          Sequence(elements: [
            RuleReference("USER_FN", isToken: true),
            RuleReference("LPAREN", isToken: true),
            RuleReference("expr", isToken: false),
            RuleReference("RPAREN", isToken: true)
          ]),
          RuleReference("variable", isToken: false),
          Sequence(elements: [
            RuleReference("LPAREN", isToken: true),
            RuleReference("expr", isToken: false),
            RuleReference("RPAREN", isToken: true)
          ])
        ]),
        lineNumber: 367),
  ],
);
