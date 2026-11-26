// AUTO-GENERATED FILE - DO NOT EDIT
// Source: code/grammars/scilab/scilab.grammar
// Regenerate with: grammar-tools compile-grammar <source.grammar>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammar = ParserGrammar(
  version: 0,
  rules: [
    GrammarRule(
        name: "program",
        body: Repetition(
            element: RuleReference("statement_line", isToken: false)),
        lineNumber: 95),
    GrammarRule(
        name: "statement_line",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("statement", isToken: false),
            RuleReference("stmt_term", isToken: false)
          ]),
          RuleReference("statement", isToken: false),
          RuleReference("stmt_term", isToken: false)
        ]),
        lineNumber: 100),
    GrammarRule(
        name: "stmt_term",
        body: Alternation(choices: [
          RuleReference("NEWLINE", isToken: true),
          RuleReference("SEMICOLON", isToken: true),
          RuleReference("COMMA", isToken: true)
        ]),
        lineNumber: 104),
    GrammarRule(
        name: "statement",
        body: Alternation(choices: [
          RuleReference("func_def", isToken: false),
          RuleReference("if_stmt", isToken: false),
          RuleReference("select_stmt", isToken: false),
          RuleReference("for_stmt", isToken: false),
          RuleReference("while_stmt", isToken: false),
          RuleReference("break_stmt", isToken: false),
          RuleReference("continue_stmt", isToken: false),
          RuleReference("expr", isToken: false)
        ]),
        lineNumber: 106),
    GrammarRule(
        name: "block_body",
        body: Repetition(
            element: RuleReference("statement_line", isToken: false)),
        lineNumber: 118),
    GrammarRule(
        name: "stmt_sep",
        body: Alternation(choices: [
          Literal("then"),
          Literal("do"),
          RuleReference("COMMA", isToken: true),
          RuleReference("NEWLINE", isToken: true)
        ]),
        lineNumber: 149),
    GrammarRule(
        name: "if_stmt",
        body: Sequence(elements: [
          Literal("if"),
          RuleReference("expr", isToken: false),
          RuleReference("stmt_sep", isToken: false),
          RuleReference("block_body", isToken: false),
          Repetition(element: RuleReference("elseif_clause", isToken: false)),
          Optional(element: RuleReference("else_clause", isToken: false)),
          Literal("end")
        ]),
        lineNumber: 168),
    GrammarRule(
        name: "elseif_clause",
        body: Sequence(elements: [
          Literal("elseif"),
          RuleReference("expr", isToken: false),
          RuleReference("stmt_sep", isToken: false),
          RuleReference("block_body", isToken: false)
        ]),
        lineNumber: 169),
    GrammarRule(
        name: "else_clause",
        body: Sequence(elements: [
          Literal("else"),
          RuleReference("block_body", isToken: false)
        ]),
        lineNumber: 174),
    GrammarRule(
        name: "select_stmt",
        body: Sequence(elements: [
          Literal("select"),
          RuleReference("expr", isToken: false),
          RuleReference("stmt_sep", isToken: false),
          Repetition(element: RuleReference("case_clause", isToken: false)),
          Optional(element: RuleReference("else_clause", isToken: false)),
          Literal("end")
        ]),
        lineNumber: 184),
    GrammarRule(
        name: "case_clause",
        body: Sequence(elements: [
          Literal("case"),
          RuleReference("expr", isToken: false),
          RuleReference("stmt_sep", isToken: false),
          RuleReference("block_body", isToken: false)
        ]),
        lineNumber: 185),
    GrammarRule(
        name: "while_stmt",
        body: Sequence(elements: [
          Literal("while"),
          RuleReference("expr", isToken: false),
          RuleReference("stmt_sep", isToken: false),
          RuleReference("block_body", isToken: false),
          Literal("end")
        ]),
        lineNumber: 187),
    GrammarRule(
        name: "for_stmt",
        body: Sequence(elements: [
          Literal("for"),
          RuleReference("NAME", isToken: true),
          RuleReference("EQ", isToken: true),
          RuleReference("expr", isToken: false),
          RuleReference("stmt_sep", isToken: false),
          RuleReference("block_body", isToken: false),
          Literal("end")
        ]),
        lineNumber: 189),
    GrammarRule(name: "break_stmt", body: Literal("break"), lineNumber: 191),
    GrammarRule(
        name: "continue_stmt", body: Literal("continue"), lineNumber: 192),
    GrammarRule(
        name: "func_def",
        body: Sequence(elements: [
          Literal("function"),
          Optional(element: RuleReference("func_returns", isToken: false)),
          RuleReference("NAME", isToken: true),
          Optional(
              element: Sequence(elements: [
            RuleReference("LPAREN", isToken: true),
            Optional(element: RuleReference("name_list", isToken: false)),
            RuleReference("RPAREN", isToken: true)
          ])),
          RuleReference("block_body", isToken: false),
          Literal("endfunction")
        ]),
        lineNumber: 213),
    GrammarRule(
        name: "func_returns",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("NAME", isToken: true),
            RuleReference("EQ", isToken: true)
          ]),
          Sequence(elements: [
            RuleReference("LBRACKET", isToken: true),
            Optional(element: RuleReference("name_list", isToken: false)),
            RuleReference("RBRACKET", isToken: true),
            RuleReference("EQ", isToken: true)
          ])
        ]),
        lineNumber: 214),
    GrammarRule(
        name: "name_list",
        body: Sequence(elements: [
          RuleReference("NAME", isToken: true),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("NAME", isToken: true)
          ]))
        ]),
        lineNumber: 216),
    GrammarRule(
        name: "expr",
        body: RuleReference("assignment", isToken: false),
        lineNumber: 222),
    GrammarRule(
        name: "assignment",
        body: Sequence(elements: [
          RuleReference("logical_or", isToken: false),
          Optional(
              element: Sequence(elements: [
            RuleReference("EQ", isToken: true),
            RuleReference("assignment", isToken: false)
          ]))
        ]),
        lineNumber: 226),
    GrammarRule(
        name: "logical_or",
        body: Sequence(elements: [
          RuleReference("logical_and", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("OR_OR", isToken: true),
            RuleReference("logical_and", isToken: false)
          ]))
        ]),
        lineNumber: 228),
    GrammarRule(
        name: "logical_and",
        body: Sequence(elements: [
          RuleReference("bit_or", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("AND_AND", isToken: true),
            RuleReference("bit_or", isToken: false)
          ]))
        ]),
        lineNumber: 229),
    GrammarRule(
        name: "bit_or",
        body: Sequence(elements: [
          RuleReference("bit_and", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("PIPE", isToken: true),
            RuleReference("bit_and", isToken: false)
          ]))
        ]),
        lineNumber: 230),
    GrammarRule(
        name: "bit_and",
        body: Sequence(elements: [
          RuleReference("comparison", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("AMP", isToken: true),
            RuleReference("comparison", isToken: false)
          ]))
        ]),
        lineNumber: 231),
    GrammarRule(
        name: "comparison",
        body: Sequence(elements: [
          RuleReference("colon_expr", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("EQ_EQ", isToken: true),
              RuleReference("NE", isToken: true),
              RuleReference("NE_ALT", isToken: true),
              RuleReference("LE", isToken: true),
              RuleReference("GE", isToken: true),
              RuleReference("LT", isToken: true),
              RuleReference("GT", isToken: true)
            ])),
            RuleReference("colon_expr", isToken: false)
          ]))
        ]),
        lineNumber: 241),
    GrammarRule(
        name: "colon_expr",
        body: Sequence(elements: [
          RuleReference("additive", isToken: false),
          Optional(
              element: Sequence(elements: [
            RuleReference("COLON", isToken: true),
            RuleReference("additive", isToken: false),
            Optional(
                element: Sequence(elements: [
              RuleReference("COLON", isToken: true),
              RuleReference("additive", isToken: false)
            ]))
          ]))
        ]),
        lineNumber: 246),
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
        lineNumber: 248),
    GrammarRule(
        name: "multiplicative",
        body: Sequence(elements: [
          RuleReference("unary", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("STAR", isToken: true),
              RuleReference("SLASH", isToken: true),
              RuleReference("BACKSLASH", isToken: true),
              RuleReference("ELEM_MUL", isToken: true),
              RuleReference("ELEM_RDIV", isToken: true),
              RuleReference("ELEM_LDIV", isToken: true)
            ])),
            RuleReference("unary", isToken: false)
          ]))
        ]),
        lineNumber: 254),
    GrammarRule(
        name: "unary",
        body: Alternation(choices: [
          Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("PLUS", isToken: true),
              RuleReference("MINUS", isToken: true),
              RuleReference("TILDE", isToken: true)
            ])),
            RuleReference("unary", isToken: false)
          ]),
          RuleReference("power", isToken: false)
        ]),
        lineNumber: 259),
    GrammarRule(
        name: "power",
        body: Sequence(elements: [
          RuleReference("postfix", isToken: false),
          Optional(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("CARET", isToken: true),
              RuleReference("ELEM_POW", isToken: true)
            ])),
            RuleReference("unary", isToken: false)
          ]))
        ]),
        lineNumber: 267),
    GrammarRule(
        name: "postfix",
        body: Sequence(elements: [
          RuleReference("primary", isToken: false),
          Repetition(
              element: Alternation(choices: [
            RuleReference("transpose_suffix", isToken: false),
            RuleReference("call_suffix", isToken: false),
            RuleReference("cell_suffix", isToken: false),
            RuleReference("field_suffix", isToken: false)
          ]))
        ]),
        lineNumber: 273),
    GrammarRule(
        name: "transpose_suffix",
        body: Alternation(choices: [
          RuleReference("TRANSPOSE", isToken: true),
          RuleReference("ELEM_TRANSPOSE", isToken: true)
        ]),
        lineNumber: 275),
    GrammarRule(
        name: "call_suffix",
        body: Sequence(elements: [
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("arg_list", isToken: false)),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 276),
    GrammarRule(
        name: "cell_suffix",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          Optional(element: RuleReference("arg_list", isToken: false)),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 277),
    GrammarRule(
        name: "field_suffix",
        body: Sequence(elements: [
          RuleReference("DOT", isToken: true),
          RuleReference("NAME", isToken: true)
        ]),
        lineNumber: 278),
    GrammarRule(
        name: "arg_list",
        body: Sequence(elements: [
          RuleReference("arg", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("arg", isToken: false)
          ]))
        ]),
        lineNumber: 285),
    GrammarRule(
        name: "arg",
        body: Alternation(choices: [
          RuleReference("COLON", isToken: true),
          RuleReference("expr", isToken: false)
        ]),
        lineNumber: 286),
    GrammarRule(
        name: "primary",
        body: Alternation(choices: [
          RuleReference("NUMBER", isToken: true),
          RuleReference("STRING", isToken: true),
          RuleReference("PERCENT_CONST", isToken: true),
          RuleReference("DOLLAR", isToken: true),
          RuleReference("matrix_literal", isToken: false),
          RuleReference("cell_literal", isToken: false),
          RuleReference("group", isToken: false),
          RuleReference("NAME", isToken: true)
        ]),
        lineNumber: 317),
    GrammarRule(
        name: "group",
        body: Sequence(elements: [
          RuleReference("LPAREN", isToken: true),
          RuleReference("expr", isToken: false),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 326),
    GrammarRule(
        name: "matrix_literal",
        body: Sequence(elements: [
          RuleReference("LBRACKET", isToken: true),
          Optional(element: RuleReference("matrix_rows", isToken: false)),
          RuleReference("RBRACKET", isToken: true)
        ]),
        lineNumber: 349),
    GrammarRule(
        name: "cell_literal",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          Optional(element: RuleReference("matrix_rows", isToken: false)),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 350),
    GrammarRule(
        name: "matrix_rows",
        body: Sequence(elements: [
          RuleReference("matrix_row", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("row_sep", isToken: false),
            RuleReference("matrix_row", isToken: false)
          ])),
          Optional(element: RuleReference("row_sep", isToken: false))
        ]),
        lineNumber: 352),
    GrammarRule(
        name: "row_sep",
        body: Alternation(choices: [
          RuleReference("SEMICOLON", isToken: true),
          RuleReference("NEWLINE", isToken: true)
        ]),
        lineNumber: 353),
    GrammarRule(
        name: "matrix_row",
        body: Sequence(elements: [
          RuleReference("expr", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Optional(element: RuleReference("COMMA", isToken: true)),
            RuleReference("expr", isToken: false)
          ]))
        ]),
        lineNumber: 354),
  ],
);
