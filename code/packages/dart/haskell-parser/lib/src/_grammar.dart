// AUTO-GENERATED FILE - DO NOT EDIT
// Sources: code/grammars/haskell/haskell*.grammar (one grammar per supported Haskell version)
// Regenerate with: grammar-tools compile-grammar <source.grammar> (per version)
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammarV1_0 = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(name: "file", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 10),
    GrammarRule(name: "declaration", body: Alternation(choices: [RuleReference("module_decl", isToken: false), RuleReference("let_decl", isToken: false), RuleReference("do_decl", isToken: false), RuleReference("expr_decl", isToken: false)]), lineNumber: 11),
    GrammarRule(name: "layout_open", body: Alternation(choices: [RuleReference("VIRTUAL_LBRACE", isToken: true), RuleReference("LBRACE", isToken: true), Literal("{")]), lineNumber: 18),
    GrammarRule(name: "layout_close", body: Alternation(choices: [RuleReference("VIRTUAL_RBRACE", isToken: true), RuleReference("RBRACE", isToken: true), Literal("}")]), lineNumber: 19),
    GrammarRule(name: "layout_sep", body: Alternation(choices: [RuleReference("VIRTUAL_SEMICOLON", isToken: true), RuleReference("SEMICOLON", isToken: true), RuleReference("NEWLINE", isToken: true)]), lineNumber: 20),
    GrammarRule(name: "module_decl", body: Sequence(elements: [Literal("module"), RuleReference("module_name", isToken: false), Literal("where"), RuleReference("layout_open", isToken: false), RuleReference("module_body", isToken: false), RuleReference("layout_close", isToken: false)]), lineNumber: 22),
    GrammarRule(name: "module_name", body: Sequence(elements: [RuleReference("NAME", isToken: true), Repetition(element: Sequence(elements: [RuleReference("DOT", isToken: true), RuleReference("NAME", isToken: true)]))]), lineNumber: 23),
    GrammarRule(name: "module_body", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 24),
    GrammarRule(name: "let_decl", body: Sequence(elements: [Literal("let"), RuleReference("layout_open", isToken: false), RuleReference("let_bindings", isToken: false), RuleReference("layout_close", isToken: false), Literal("in"), RuleReference("expr_decl", isToken: false)]), lineNumber: 26),
    GrammarRule(name: "let_bindings", body: Repetition(element: Sequence(elements: [RuleReference("binding", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 27),
    GrammarRule(name: "binding", body: Sequence(elements: [RuleReference("NAME", isToken: true), RuleReference("EQUALS", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 28),
    GrammarRule(name: "do_decl", body: Sequence(elements: [Literal("do"), RuleReference("layout_open", isToken: false), Repetition(element: Sequence(elements: [RuleReference("expr_decl", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), RuleReference("layout_close", isToken: false)]), lineNumber: 30),
    GrammarRule(name: "expr_decl", body: Alternation(choices: [RuleReference("lambda_expr", isToken: false), RuleReference("app_expr", isToken: false), RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true)]), lineNumber: 32),
    GrammarRule(name: "lambda_expr", body: Sequence(elements: [RuleReference("LAMBDA", isToken: true), Repetition(element: RuleReference("NAME", isToken: true)), RuleReference("RARROW", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 34),
    GrammarRule(name: "app_expr", body: Sequence(elements: [RuleReference("atom_expr", isToken: false), Repetition(element: RuleReference("atom_expr", isToken: false))]), lineNumber: 35),
    GrammarRule(name: "atom_expr", body: Alternation(choices: [RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_decl", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_list", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LBRACKET", isToken: true), Optional(element: RuleReference("expr_list", isToken: false)), RuleReference("RBRACKET", isToken: true)])]), lineNumber: 36),
    GrammarRule(name: "expr_list", body: Sequence(elements: [RuleReference("expr_decl", isToken: false), Repetition(element: Sequence(elements: [RuleReference("COMMA", isToken: true), RuleReference("expr_decl", isToken: false)]))]), lineNumber: 45),
  ],
);

final parserGrammarV1_1 = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(name: "file", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 10),
    GrammarRule(name: "declaration", body: Alternation(choices: [RuleReference("module_decl", isToken: false), RuleReference("let_decl", isToken: false), RuleReference("do_decl", isToken: false), RuleReference("expr_decl", isToken: false)]), lineNumber: 11),
    GrammarRule(name: "layout_open", body: Alternation(choices: [RuleReference("VIRTUAL_LBRACE", isToken: true), RuleReference("LBRACE", isToken: true), Literal("{")]), lineNumber: 18),
    GrammarRule(name: "layout_close", body: Alternation(choices: [RuleReference("VIRTUAL_RBRACE", isToken: true), RuleReference("RBRACE", isToken: true), Literal("}")]), lineNumber: 19),
    GrammarRule(name: "layout_sep", body: Alternation(choices: [RuleReference("VIRTUAL_SEMICOLON", isToken: true), RuleReference("SEMICOLON", isToken: true), RuleReference("NEWLINE", isToken: true)]), lineNumber: 20),
    GrammarRule(name: "module_decl", body: Sequence(elements: [Literal("module"), RuleReference("module_name", isToken: false), Literal("where"), RuleReference("layout_open", isToken: false), RuleReference("module_body", isToken: false), RuleReference("layout_close", isToken: false)]), lineNumber: 22),
    GrammarRule(name: "module_name", body: Sequence(elements: [RuleReference("NAME", isToken: true), Repetition(element: Sequence(elements: [RuleReference("DOT", isToken: true), RuleReference("NAME", isToken: true)]))]), lineNumber: 23),
    GrammarRule(name: "module_body", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 24),
    GrammarRule(name: "let_decl", body: Sequence(elements: [Literal("let"), RuleReference("layout_open", isToken: false), RuleReference("let_bindings", isToken: false), RuleReference("layout_close", isToken: false), Literal("in"), RuleReference("expr_decl", isToken: false)]), lineNumber: 26),
    GrammarRule(name: "let_bindings", body: Repetition(element: Sequence(elements: [RuleReference("binding", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 27),
    GrammarRule(name: "binding", body: Sequence(elements: [RuleReference("NAME", isToken: true), RuleReference("EQUALS", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 28),
    GrammarRule(name: "do_decl", body: Sequence(elements: [Literal("do"), RuleReference("layout_open", isToken: false), Repetition(element: Sequence(elements: [RuleReference("expr_decl", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), RuleReference("layout_close", isToken: false)]), lineNumber: 30),
    GrammarRule(name: "expr_decl", body: Alternation(choices: [RuleReference("lambda_expr", isToken: false), RuleReference("app_expr", isToken: false), RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true)]), lineNumber: 32),
    GrammarRule(name: "lambda_expr", body: Sequence(elements: [RuleReference("LAMBDA", isToken: true), Repetition(element: RuleReference("NAME", isToken: true)), RuleReference("RARROW", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 34),
    GrammarRule(name: "app_expr", body: Sequence(elements: [RuleReference("atom_expr", isToken: false), Repetition(element: RuleReference("atom_expr", isToken: false))]), lineNumber: 35),
    GrammarRule(name: "atom_expr", body: Alternation(choices: [RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_decl", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_list", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LBRACKET", isToken: true), Optional(element: RuleReference("expr_list", isToken: false)), RuleReference("RBRACKET", isToken: true)])]), lineNumber: 36),
    GrammarRule(name: "expr_list", body: Sequence(elements: [RuleReference("expr_decl", isToken: false), Repetition(element: Sequence(elements: [RuleReference("COMMA", isToken: true), RuleReference("expr_decl", isToken: false)]))]), lineNumber: 45),
  ],
);

final parserGrammarV1_2 = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(name: "file", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 10),
    GrammarRule(name: "declaration", body: Alternation(choices: [RuleReference("module_decl", isToken: false), RuleReference("let_decl", isToken: false), RuleReference("do_decl", isToken: false), RuleReference("expr_decl", isToken: false)]), lineNumber: 11),
    GrammarRule(name: "layout_open", body: Alternation(choices: [RuleReference("VIRTUAL_LBRACE", isToken: true), RuleReference("LBRACE", isToken: true), Literal("{")]), lineNumber: 18),
    GrammarRule(name: "layout_close", body: Alternation(choices: [RuleReference("VIRTUAL_RBRACE", isToken: true), RuleReference("RBRACE", isToken: true), Literal("}")]), lineNumber: 19),
    GrammarRule(name: "layout_sep", body: Alternation(choices: [RuleReference("VIRTUAL_SEMICOLON", isToken: true), RuleReference("SEMICOLON", isToken: true), RuleReference("NEWLINE", isToken: true)]), lineNumber: 20),
    GrammarRule(name: "module_decl", body: Sequence(elements: [Literal("module"), RuleReference("module_name", isToken: false), Literal("where"), RuleReference("layout_open", isToken: false), RuleReference("module_body", isToken: false), RuleReference("layout_close", isToken: false)]), lineNumber: 22),
    GrammarRule(name: "module_name", body: Sequence(elements: [RuleReference("NAME", isToken: true), Repetition(element: Sequence(elements: [RuleReference("DOT", isToken: true), RuleReference("NAME", isToken: true)]))]), lineNumber: 23),
    GrammarRule(name: "module_body", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 24),
    GrammarRule(name: "let_decl", body: Sequence(elements: [Literal("let"), RuleReference("layout_open", isToken: false), RuleReference("let_bindings", isToken: false), RuleReference("layout_close", isToken: false), Literal("in"), RuleReference("expr_decl", isToken: false)]), lineNumber: 26),
    GrammarRule(name: "let_bindings", body: Repetition(element: Sequence(elements: [RuleReference("binding", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 27),
    GrammarRule(name: "binding", body: Sequence(elements: [RuleReference("NAME", isToken: true), RuleReference("EQUALS", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 28),
    GrammarRule(name: "do_decl", body: Sequence(elements: [Literal("do"), RuleReference("layout_open", isToken: false), Repetition(element: Sequence(elements: [RuleReference("expr_decl", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), RuleReference("layout_close", isToken: false)]), lineNumber: 30),
    GrammarRule(name: "expr_decl", body: Alternation(choices: [RuleReference("lambda_expr", isToken: false), RuleReference("app_expr", isToken: false), RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true)]), lineNumber: 32),
    GrammarRule(name: "lambda_expr", body: Sequence(elements: [RuleReference("LAMBDA", isToken: true), Repetition(element: RuleReference("NAME", isToken: true)), RuleReference("RARROW", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 34),
    GrammarRule(name: "app_expr", body: Sequence(elements: [RuleReference("atom_expr", isToken: false), Repetition(element: RuleReference("atom_expr", isToken: false))]), lineNumber: 35),
    GrammarRule(name: "atom_expr", body: Alternation(choices: [RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_decl", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_list", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LBRACKET", isToken: true), Optional(element: RuleReference("expr_list", isToken: false)), RuleReference("RBRACKET", isToken: true)])]), lineNumber: 36),
    GrammarRule(name: "expr_list", body: Sequence(elements: [RuleReference("expr_decl", isToken: false), Repetition(element: Sequence(elements: [RuleReference("COMMA", isToken: true), RuleReference("expr_decl", isToken: false)]))]), lineNumber: 45),
  ],
);

final parserGrammarV1_3 = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(name: "file", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 10),
    GrammarRule(name: "declaration", body: Alternation(choices: [RuleReference("module_decl", isToken: false), RuleReference("let_decl", isToken: false), RuleReference("do_decl", isToken: false), RuleReference("expr_decl", isToken: false)]), lineNumber: 11),
    GrammarRule(name: "layout_open", body: Alternation(choices: [RuleReference("VIRTUAL_LBRACE", isToken: true), RuleReference("LBRACE", isToken: true), Literal("{")]), lineNumber: 18),
    GrammarRule(name: "layout_close", body: Alternation(choices: [RuleReference("VIRTUAL_RBRACE", isToken: true), RuleReference("RBRACE", isToken: true), Literal("}")]), lineNumber: 19),
    GrammarRule(name: "layout_sep", body: Alternation(choices: [RuleReference("VIRTUAL_SEMICOLON", isToken: true), RuleReference("SEMICOLON", isToken: true), RuleReference("NEWLINE", isToken: true)]), lineNumber: 20),
    GrammarRule(name: "module_decl", body: Sequence(elements: [Literal("module"), RuleReference("module_name", isToken: false), Literal("where"), RuleReference("layout_open", isToken: false), RuleReference("module_body", isToken: false), RuleReference("layout_close", isToken: false)]), lineNumber: 22),
    GrammarRule(name: "module_name", body: Sequence(elements: [RuleReference("NAME", isToken: true), Repetition(element: Sequence(elements: [RuleReference("DOT", isToken: true), RuleReference("NAME", isToken: true)]))]), lineNumber: 23),
    GrammarRule(name: "module_body", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 24),
    GrammarRule(name: "let_decl", body: Sequence(elements: [Literal("let"), RuleReference("layout_open", isToken: false), RuleReference("let_bindings", isToken: false), RuleReference("layout_close", isToken: false), Literal("in"), RuleReference("expr_decl", isToken: false)]), lineNumber: 26),
    GrammarRule(name: "let_bindings", body: Repetition(element: Sequence(elements: [RuleReference("binding", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 27),
    GrammarRule(name: "binding", body: Sequence(elements: [RuleReference("NAME", isToken: true), RuleReference("EQUALS", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 28),
    GrammarRule(name: "do_decl", body: Sequence(elements: [Literal("do"), RuleReference("layout_open", isToken: false), Repetition(element: Sequence(elements: [RuleReference("expr_decl", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), RuleReference("layout_close", isToken: false)]), lineNumber: 30),
    GrammarRule(name: "expr_decl", body: Alternation(choices: [RuleReference("lambda_expr", isToken: false), RuleReference("app_expr", isToken: false), RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true)]), lineNumber: 32),
    GrammarRule(name: "lambda_expr", body: Sequence(elements: [RuleReference("LAMBDA", isToken: true), Repetition(element: RuleReference("NAME", isToken: true)), RuleReference("RARROW", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 34),
    GrammarRule(name: "app_expr", body: Sequence(elements: [RuleReference("atom_expr", isToken: false), Repetition(element: RuleReference("atom_expr", isToken: false))]), lineNumber: 35),
    GrammarRule(name: "atom_expr", body: Alternation(choices: [RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_decl", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_list", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LBRACKET", isToken: true), Optional(element: RuleReference("expr_list", isToken: false)), RuleReference("RBRACKET", isToken: true)])]), lineNumber: 36),
    GrammarRule(name: "expr_list", body: Sequence(elements: [RuleReference("expr_decl", isToken: false), Repetition(element: Sequence(elements: [RuleReference("COMMA", isToken: true), RuleReference("expr_decl", isToken: false)]))]), lineNumber: 45),
  ],
);

final parserGrammarV1_4 = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(name: "file", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 10),
    GrammarRule(name: "declaration", body: Alternation(choices: [RuleReference("module_decl", isToken: false), RuleReference("let_decl", isToken: false), RuleReference("do_decl", isToken: false), RuleReference("expr_decl", isToken: false)]), lineNumber: 11),
    GrammarRule(name: "layout_open", body: Alternation(choices: [RuleReference("VIRTUAL_LBRACE", isToken: true), RuleReference("LBRACE", isToken: true), Literal("{")]), lineNumber: 18),
    GrammarRule(name: "layout_close", body: Alternation(choices: [RuleReference("VIRTUAL_RBRACE", isToken: true), RuleReference("RBRACE", isToken: true), Literal("}")]), lineNumber: 19),
    GrammarRule(name: "layout_sep", body: Alternation(choices: [RuleReference("VIRTUAL_SEMICOLON", isToken: true), RuleReference("SEMICOLON", isToken: true), RuleReference("NEWLINE", isToken: true)]), lineNumber: 20),
    GrammarRule(name: "module_decl", body: Sequence(elements: [Literal("module"), RuleReference("module_name", isToken: false), Literal("where"), RuleReference("layout_open", isToken: false), RuleReference("module_body", isToken: false), RuleReference("layout_close", isToken: false)]), lineNumber: 22),
    GrammarRule(name: "module_name", body: Sequence(elements: [RuleReference("NAME", isToken: true), Repetition(element: Sequence(elements: [RuleReference("DOT", isToken: true), RuleReference("NAME", isToken: true)]))]), lineNumber: 23),
    GrammarRule(name: "module_body", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 24),
    GrammarRule(name: "let_decl", body: Sequence(elements: [Literal("let"), RuleReference("layout_open", isToken: false), RuleReference("let_bindings", isToken: false), RuleReference("layout_close", isToken: false), Literal("in"), RuleReference("expr_decl", isToken: false)]), lineNumber: 26),
    GrammarRule(name: "let_bindings", body: Repetition(element: Sequence(elements: [RuleReference("binding", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 27),
    GrammarRule(name: "binding", body: Sequence(elements: [RuleReference("NAME", isToken: true), RuleReference("EQUALS", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 28),
    GrammarRule(name: "do_decl", body: Sequence(elements: [Literal("do"), RuleReference("layout_open", isToken: false), Repetition(element: Sequence(elements: [RuleReference("expr_decl", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), RuleReference("layout_close", isToken: false)]), lineNumber: 30),
    GrammarRule(name: "expr_decl", body: Alternation(choices: [RuleReference("lambda_expr", isToken: false), RuleReference("app_expr", isToken: false), RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true)]), lineNumber: 32),
    GrammarRule(name: "lambda_expr", body: Sequence(elements: [RuleReference("LAMBDA", isToken: true), Repetition(element: RuleReference("NAME", isToken: true)), RuleReference("RARROW", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 34),
    GrammarRule(name: "app_expr", body: Sequence(elements: [RuleReference("atom_expr", isToken: false), Repetition(element: RuleReference("atom_expr", isToken: false))]), lineNumber: 35),
    GrammarRule(name: "atom_expr", body: Alternation(choices: [RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_decl", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_list", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LBRACKET", isToken: true), Optional(element: RuleReference("expr_list", isToken: false)), RuleReference("RBRACKET", isToken: true)])]), lineNumber: 36),
    GrammarRule(name: "expr_list", body: Sequence(elements: [RuleReference("expr_decl", isToken: false), Repetition(element: Sequence(elements: [RuleReference("COMMA", isToken: true), RuleReference("expr_decl", isToken: false)]))]), lineNumber: 45),
  ],
);

final parserGrammarV98 = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(name: "file", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 10),
    GrammarRule(name: "declaration", body: Alternation(choices: [RuleReference("module_decl", isToken: false), RuleReference("let_decl", isToken: false), RuleReference("do_decl", isToken: false), RuleReference("expr_decl", isToken: false)]), lineNumber: 11),
    GrammarRule(name: "layout_open", body: Alternation(choices: [RuleReference("VIRTUAL_LBRACE", isToken: true), RuleReference("LBRACE", isToken: true), Literal("{")]), lineNumber: 18),
    GrammarRule(name: "layout_close", body: Alternation(choices: [RuleReference("VIRTUAL_RBRACE", isToken: true), RuleReference("RBRACE", isToken: true), Literal("}")]), lineNumber: 19),
    GrammarRule(name: "layout_sep", body: Alternation(choices: [RuleReference("VIRTUAL_SEMICOLON", isToken: true), RuleReference("SEMICOLON", isToken: true), RuleReference("NEWLINE", isToken: true)]), lineNumber: 20),
    GrammarRule(name: "module_decl", body: Sequence(elements: [Literal("module"), RuleReference("module_name", isToken: false), Literal("where"), RuleReference("layout_open", isToken: false), RuleReference("module_body", isToken: false), RuleReference("layout_close", isToken: false)]), lineNumber: 22),
    GrammarRule(name: "module_name", body: Sequence(elements: [RuleReference("NAME", isToken: true), Repetition(element: Sequence(elements: [RuleReference("DOT", isToken: true), RuleReference("NAME", isToken: true)]))]), lineNumber: 23),
    GrammarRule(name: "module_body", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 24),
    GrammarRule(name: "let_decl", body: Sequence(elements: [Literal("let"), RuleReference("layout_open", isToken: false), RuleReference("let_bindings", isToken: false), RuleReference("layout_close", isToken: false), Literal("in"), RuleReference("expr_decl", isToken: false)]), lineNumber: 26),
    GrammarRule(name: "let_bindings", body: Repetition(element: Sequence(elements: [RuleReference("binding", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 27),
    GrammarRule(name: "binding", body: Sequence(elements: [RuleReference("NAME", isToken: true), RuleReference("EQUALS", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 28),
    GrammarRule(name: "do_decl", body: Sequence(elements: [Literal("do"), RuleReference("layout_open", isToken: false), Repetition(element: Sequence(elements: [RuleReference("expr_decl", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), RuleReference("layout_close", isToken: false)]), lineNumber: 30),
    GrammarRule(name: "expr_decl", body: Alternation(choices: [RuleReference("lambda_expr", isToken: false), RuleReference("app_expr", isToken: false), RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true)]), lineNumber: 32),
    GrammarRule(name: "lambda_expr", body: Sequence(elements: [RuleReference("LAMBDA", isToken: true), Repetition(element: RuleReference("NAME", isToken: true)), RuleReference("RARROW", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 34),
    GrammarRule(name: "app_expr", body: Sequence(elements: [RuleReference("atom_expr", isToken: false), Repetition(element: RuleReference("atom_expr", isToken: false))]), lineNumber: 35),
    GrammarRule(name: "atom_expr", body: Alternation(choices: [RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_decl", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_list", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LBRACKET", isToken: true), Optional(element: RuleReference("expr_list", isToken: false)), RuleReference("RBRACKET", isToken: true)])]), lineNumber: 36),
    GrammarRule(name: "expr_list", body: Sequence(elements: [RuleReference("expr_decl", isToken: false), Repetition(element: Sequence(elements: [RuleReference("COMMA", isToken: true), RuleReference("expr_decl", isToken: false)]))]), lineNumber: 45),
  ],
);

final parserGrammarV2010 = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(name: "file", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 10),
    GrammarRule(name: "declaration", body: Alternation(choices: [RuleReference("module_decl", isToken: false), RuleReference("let_decl", isToken: false), RuleReference("do_decl", isToken: false), RuleReference("expr_decl", isToken: false)]), lineNumber: 11),
    GrammarRule(name: "layout_open", body: Alternation(choices: [RuleReference("VIRTUAL_LBRACE", isToken: true), RuleReference("LBRACE", isToken: true), Literal("{")]), lineNumber: 18),
    GrammarRule(name: "layout_close", body: Alternation(choices: [RuleReference("VIRTUAL_RBRACE", isToken: true), RuleReference("RBRACE", isToken: true), Literal("}")]), lineNumber: 19),
    GrammarRule(name: "layout_sep", body: Alternation(choices: [RuleReference("VIRTUAL_SEMICOLON", isToken: true), RuleReference("SEMICOLON", isToken: true), RuleReference("NEWLINE", isToken: true)]), lineNumber: 20),
    GrammarRule(name: "module_decl", body: Sequence(elements: [Literal("module"), RuleReference("module_name", isToken: false), Literal("where"), RuleReference("layout_open", isToken: false), RuleReference("module_body", isToken: false), RuleReference("layout_close", isToken: false)]), lineNumber: 22),
    GrammarRule(name: "module_name", body: Sequence(elements: [RuleReference("NAME", isToken: true), Repetition(element: Sequence(elements: [RuleReference("DOT", isToken: true), RuleReference("NAME", isToken: true)]))]), lineNumber: 23),
    GrammarRule(name: "module_body", body: Repetition(element: Sequence(elements: [RuleReference("declaration", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 24),
    GrammarRule(name: "let_decl", body: Sequence(elements: [Literal("let"), RuleReference("layout_open", isToken: false), RuleReference("let_bindings", isToken: false), RuleReference("layout_close", isToken: false), Literal("in"), RuleReference("expr_decl", isToken: false)]), lineNumber: 26),
    GrammarRule(name: "let_bindings", body: Repetition(element: Sequence(elements: [RuleReference("binding", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), lineNumber: 27),
    GrammarRule(name: "binding", body: Sequence(elements: [RuleReference("NAME", isToken: true), RuleReference("EQUALS", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 28),
    GrammarRule(name: "do_decl", body: Sequence(elements: [Literal("do"), RuleReference("layout_open", isToken: false), Repetition(element: Sequence(elements: [RuleReference("expr_decl", isToken: false), Optional(element: RuleReference("layout_sep", isToken: false))])), RuleReference("layout_close", isToken: false)]), lineNumber: 30),
    GrammarRule(name: "expr_decl", body: Alternation(choices: [RuleReference("lambda_expr", isToken: false), RuleReference("app_expr", isToken: false), RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true)]), lineNumber: 32),
    GrammarRule(name: "lambda_expr", body: Sequence(elements: [RuleReference("LAMBDA", isToken: true), Repetition(element: RuleReference("NAME", isToken: true)), RuleReference("RARROW", isToken: true), RuleReference("expr_decl", isToken: false)]), lineNumber: 34),
    GrammarRule(name: "app_expr", body: Sequence(elements: [RuleReference("atom_expr", isToken: false), Repetition(element: RuleReference("atom_expr", isToken: false))]), lineNumber: 35),
    GrammarRule(name: "atom_expr", body: Alternation(choices: [RuleReference("NAME", isToken: true), RuleReference("INTEGER", isToken: true), RuleReference("FLOAT", isToken: true), RuleReference("STRING", isToken: true), RuleReference("CHARACTER", isToken: true), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_decl", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LPAREN", isToken: true), RuleReference("expr_list", isToken: false), RuleReference("RPAREN", isToken: true)]), Sequence(elements: [RuleReference("LBRACKET", isToken: true), Optional(element: RuleReference("expr_list", isToken: false)), RuleReference("RBRACKET", isToken: true)])]), lineNumber: 36),
    GrammarRule(name: "expr_list", body: Sequence(elements: [RuleReference("expr_decl", isToken: false), Repetition(element: Sequence(elements: [RuleReference("COMMA", isToken: true), RuleReference("expr_decl", isToken: false)]))]), lineNumber: 45),
  ],
);

/// The Haskell versions this lane can parse, in reference order.
const List<String> supportedHaskellParserVersions = [
  '1.0',
  '1.1',
  '1.2',
  '1.3',
  '1.4',
  '98',
  '2010',
];

/// The compiled parser grammar for a supported version.
/// Callers must resolve [version] through [resolveHaskellParserVersion].
ParserGrammar parserGrammarForVersion(String version) {
  switch (version) {
    case '1.0':
      return parserGrammarV1_0;
    case '1.1':
      return parserGrammarV1_1;
    case '1.2':
      return parserGrammarV1_2;
    case '1.3':
      return parserGrammarV1_3;
    case '1.4':
      return parserGrammarV1_4;
    case '98':
      return parserGrammarV98;
    case '2010':
      return parserGrammarV2010;
    default:
      throw ArgumentError('unsupported Haskell version: $version');
  }
}

