// AUTO-GENERATED FILE - DO NOT EDIT
// Source: code/grammars/ecmascript/es2025.grammar
// Regenerate with: grammar-tools compile-grammar <source.grammar>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammar = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(
        name: "program",
        body: Sequence(elements: [
          Optional(element: RuleReference("HASHBANG", isToken: true)),
          Repetition(element: RuleReference("source_element", isToken: false))
        ]),
        lineNumber: 77),
    GrammarRule(
        name: "source_element",
        body: Alternation(choices: [
          RuleReference("import_declaration", isToken: false),
          RuleReference("export_declaration", isToken: false),
          RuleReference("function_declaration", isToken: false),
          RuleReference("generator_declaration", isToken: false),
          RuleReference("async_function_declaration", isToken: false),
          RuleReference("async_generator_declaration", isToken: false),
          RuleReference("decorated_class_declaration", isToken: false),
          RuleReference("class_declaration", isToken: false),
          RuleReference("lexical_declaration", isToken: false),
          RuleReference("statement", isToken: false)
        ]),
        lineNumber: 79),
    GrammarRule(
        name: "function_declaration",
        body: Sequence(elements: [
          Literal("function"),
          RuleReference("NAME", isToken: true),
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("formal_parameters", isToken: false)),
          RuleReference("RPAREN", isToken: true),
          RuleReference("LBRACE", isToken: true),
          RuleReference("function_body", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 94),
    GrammarRule(
        name: "formal_parameters",
        body: Sequence(elements: [
          RuleReference("formal_parameter", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("formal_parameter", isToken: false)
          ])),
          Optional(element: RuleReference("COMMA", isToken: true))
        ]),
        lineNumber: 97),
    GrammarRule(
        name: "formal_parameter",
        body: Alternation(choices: [
          Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("NAME", isToken: true),
              RuleReference("binding_pattern", isToken: false)
            ])),
            Optional(
                element: Sequence(elements: [
              RuleReference("EQUALS", isToken: true),
              RuleReference("assignment_expression", isToken: false)
            ]))
          ]),
          Sequence(elements: [
            RuleReference("ELLIPSIS", isToken: true),
            Group(
                element: Alternation(choices: [
              RuleReference("NAME", isToken: true),
              RuleReference("binding_pattern", isToken: false)
            ]))
          ])
        ]),
        lineNumber: 99),
    GrammarRule(
        name: "function_body",
        body: Repetition(
            element: RuleReference("source_element", isToken: false)),
        lineNumber: 102),
    GrammarRule(
        name: "generator_declaration",
        body: Sequence(elements: [
          Literal("function"),
          RuleReference("STAR", isToken: true),
          RuleReference("NAME", isToken: true),
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("formal_parameters", isToken: false)),
          RuleReference("RPAREN", isToken: true),
          RuleReference("LBRACE", isToken: true),
          RuleReference("function_body", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 104),
    GrammarRule(
        name: "generator_expression",
        body: Sequence(elements: [
          Literal("function"),
          RuleReference("STAR", isToken: true),
          Optional(element: RuleReference("NAME", isToken: true)),
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("formal_parameters", isToken: false)),
          RuleReference("RPAREN", isToken: true),
          RuleReference("LBRACE", isToken: true),
          RuleReference("function_body", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 107),
    GrammarRule(
        name: "yield_expression",
        body: Alternation(choices: [
          Sequence(elements: [
            Literal("yield"),
            RuleReference("STAR", isToken: true),
            RuleReference("assignment_expression", isToken: false)
          ]),
          Sequence(elements: [
            Literal("yield"),
            Optional(
                element: RuleReference("assignment_expression", isToken: false))
          ])
        ]),
        lineNumber: 110),
    GrammarRule(
        name: "async_function_declaration",
        body: Sequence(elements: [
          Literal("async"),
          Literal("function"),
          RuleReference("NAME", isToken: true),
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("formal_parameters", isToken: false)),
          RuleReference("RPAREN", isToken: true),
          RuleReference("LBRACE", isToken: true),
          RuleReference("function_body", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 112),
    GrammarRule(
        name: "async_function_expression",
        body: Sequence(elements: [
          Literal("async"),
          Literal("function"),
          Optional(element: RuleReference("NAME", isToken: true)),
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("formal_parameters", isToken: false)),
          RuleReference("RPAREN", isToken: true),
          RuleReference("LBRACE", isToken: true),
          RuleReference("function_body", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 115),
    GrammarRule(
        name: "async_arrow_function",
        body: Sequence(elements: [
          Literal("async"),
          RuleReference("arrow_parameters", isToken: false),
          RuleReference("ARROW", isToken: true),
          RuleReference("concise_body", isToken: false)
        ]),
        lineNumber: 118),
    GrammarRule(
        name: "async_method",
        body: Sequence(elements: [
          Literal("async"),
          Optional(element: RuleReference("STAR", isToken: true)),
          RuleReference("property_name", isToken: false),
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("formal_parameters", isToken: false)),
          RuleReference("RPAREN", isToken: true),
          RuleReference("LBRACE", isToken: true),
          RuleReference("function_body", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 120),
    GrammarRule(
        name: "await_expression",
        body: Sequence(elements: [
          Literal("await"),
          RuleReference("unary_expression", isToken: false)
        ]),
        lineNumber: 123),
    GrammarRule(
        name: "async_generator_declaration",
        body: Sequence(elements: [
          Literal("async"),
          Literal("function"),
          RuleReference("STAR", isToken: true),
          RuleReference("NAME", isToken: true),
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("formal_parameters", isToken: false)),
          RuleReference("RPAREN", isToken: true),
          RuleReference("LBRACE", isToken: true),
          RuleReference("function_body", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 125),
    GrammarRule(
        name: "async_generator_expression",
        body: Sequence(elements: [
          Literal("async"),
          Literal("function"),
          RuleReference("STAR", isToken: true),
          Optional(element: RuleReference("NAME", isToken: true)),
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("formal_parameters", isToken: false)),
          RuleReference("RPAREN", isToken: true),
          RuleReference("LBRACE", isToken: true),
          RuleReference("function_body", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 129),
    GrammarRule(
        name: "lexical_declaration",
        body: Sequence(elements: [
          Group(
              element:
                  Alternation(choices: [Literal("let"), Literal("const")])),
          RuleReference("binding_list", isToken: false),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 133),
    GrammarRule(
        name: "binding_list",
        body: Sequence(elements: [
          RuleReference("lexical_binding", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("lexical_binding", isToken: false)
          ]))
        ]),
        lineNumber: 135),
    GrammarRule(
        name: "lexical_binding",
        body: Sequence(elements: [
          Group(
              element: Alternation(choices: [
            RuleReference("NAME", isToken: true),
            RuleReference("binding_pattern", isToken: false)
          ])),
          Optional(
              element: Sequence(elements: [
            RuleReference("EQUALS", isToken: true),
            RuleReference("assignment_expression", isToken: false)
          ]))
        ]),
        lineNumber: 137),
    GrammarRule(
        name: "using_declaration",
        body: Sequence(elements: [
          Literal("using"),
          RuleReference("binding_list", isToken: false),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 159),
    GrammarRule(
        name: "await_using_declaration",
        body: Sequence(elements: [
          Literal("await"),
          Literal("using"),
          RuleReference("binding_list", isToken: false),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 161),
    GrammarRule(
        name: "decorator",
        body: Sequence(elements: [
          RuleReference("AT", isToken: true),
          RuleReference("left_hand_side_expression", isToken: false)
        ]),
        lineNumber: 179),
    GrammarRule(
        name: "decorated_class_declaration",
        body: Sequence(elements: [
          Repetition(element: RuleReference("decorator", isToken: false)),
          RuleReference("class_declaration", isToken: false)
        ]),
        lineNumber: 189),
    GrammarRule(
        name: "class_declaration",
        body: Sequence(elements: [
          Literal("class"),
          RuleReference("NAME", isToken: true),
          Optional(element: RuleReference("class_heritage", isToken: false)),
          RuleReference("class_body", isToken: false)
        ]),
        lineNumber: 193),
    GrammarRule(
        name: "class_expression",
        body: Sequence(elements: [
          Literal("class"),
          Optional(element: RuleReference("NAME", isToken: true)),
          Optional(element: RuleReference("class_heritage", isToken: false)),
          RuleReference("class_body", isToken: false)
        ]),
        lineNumber: 195),
    GrammarRule(
        name: "class_heritage",
        body: Sequence(elements: [
          Literal("extends"),
          RuleReference("left_hand_side_expression", isToken: false)
        ]),
        lineNumber: 197),
    GrammarRule(
        name: "class_body",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          Repetition(element: RuleReference("class_element", isToken: false)),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 199),
    GrammarRule(
        name: "class_element",
        body: Alternation(choices: [
          Sequence(elements: [
            Repetition(element: RuleReference("decorator", isToken: false)),
            Optional(element: Literal("static")),
            RuleReference("method_definition", isToken: false)
          ]),
          Sequence(elements: [
            Repetition(element: RuleReference("decorator", isToken: false)),
            Optional(element: Literal("static")),
            RuleReference("async_method", isToken: false)
          ]),
          Sequence(elements: [
            Repetition(element: RuleReference("decorator", isToken: false)),
            RuleReference("class_field_declaration", isToken: false)
          ]),
          Sequence(elements: [
            Repetition(element: RuleReference("decorator", isToken: false)),
            RuleReference("private_method_definition", isToken: false)
          ]),
          RuleReference("static_block", isToken: false),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 217),
    GrammarRule(
        name: "class_field_declaration",
        body: Sequence(elements: [
          Optional(element: Literal("static")),
          Group(
              element: Alternation(choices: [
            RuleReference("property_name", isToken: false),
            RuleReference("PRIVATE_NAME", isToken: true)
          ])),
          Optional(
              element: Sequence(elements: [
            RuleReference("EQUALS", isToken: true),
            RuleReference("assignment_expression", isToken: false)
          ])),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 224),
    GrammarRule(
        name: "private_method_definition",
        body: Alternation(choices: [
          Sequence(elements: [
            Optional(element: Literal("static")),
            RuleReference("PRIVATE_NAME", isToken: true),
            RuleReference("LPAREN", isToken: true),
            Optional(
                element: RuleReference("formal_parameters", isToken: false)),
            RuleReference("RPAREN", isToken: true),
            RuleReference("LBRACE", isToken: true),
            RuleReference("function_body", isToken: false),
            RuleReference("RBRACE", isToken: true)
          ]),
          Sequence(elements: [
            Optional(element: Literal("static")),
            Literal("get"),
            RuleReference("PRIVATE_NAME", isToken: true),
            RuleReference("LPAREN", isToken: true),
            RuleReference("RPAREN", isToken: true),
            RuleReference("LBRACE", isToken: true),
            RuleReference("function_body", isToken: false),
            RuleReference("RBRACE", isToken: true)
          ]),
          Sequence(elements: [
            Optional(element: Literal("static")),
            Literal("set"),
            RuleReference("PRIVATE_NAME", isToken: true),
            RuleReference("LPAREN", isToken: true),
            RuleReference("formal_parameter", isToken: false),
            RuleReference("RPAREN", isToken: true),
            RuleReference("LBRACE", isToken: true),
            RuleReference("function_body", isToken: false),
            RuleReference("RBRACE", isToken: true)
          ]),
          Sequence(elements: [
            Optional(element: Literal("static")),
            RuleReference("STAR", isToken: true),
            RuleReference("PRIVATE_NAME", isToken: true),
            RuleReference("LPAREN", isToken: true),
            Optional(
                element: RuleReference("formal_parameters", isToken: false)),
            RuleReference("RPAREN", isToken: true),
            RuleReference("LBRACE", isToken: true),
            RuleReference("function_body", isToken: false),
            RuleReference("RBRACE", isToken: true)
          ]),
          Sequence(elements: [
            Optional(element: Literal("static")),
            Literal("async"),
            Optional(element: RuleReference("STAR", isToken: true)),
            RuleReference("PRIVATE_NAME", isToken: true),
            RuleReference("LPAREN", isToken: true),
            Optional(
                element: RuleReference("formal_parameters", isToken: false)),
            RuleReference("RPAREN", isToken: true),
            RuleReference("LBRACE", isToken: true),
            RuleReference("function_body", isToken: false),
            RuleReference("RBRACE", isToken: true)
          ])
        ]),
        lineNumber: 227),
    GrammarRule(
        name: "static_block",
        body: Sequence(elements: [
          Literal("static"),
          RuleReference("LBRACE", isToken: true),
          Repetition(
              element: Group(
                  element: Alternation(choices: [
            RuleReference("function_declaration", isToken: false),
            RuleReference("generator_declaration", isToken: false),
            RuleReference("async_function_declaration", isToken: false),
            RuleReference("async_generator_declaration", isToken: false),
            RuleReference("decorated_class_declaration", isToken: false),
            RuleReference("class_declaration", isToken: false),
            RuleReference("lexical_declaration", isToken: false),
            RuleReference("statement", isToken: false)
          ]))),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 242),
    GrammarRule(
        name: "method_definition",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("property_name", isToken: false),
            RuleReference("LPAREN", isToken: true),
            Optional(
                element: RuleReference("formal_parameters", isToken: false)),
            RuleReference("RPAREN", isToken: true),
            RuleReference("LBRACE", isToken: true),
            RuleReference("function_body", isToken: false),
            RuleReference("RBRACE", isToken: true)
          ]),
          Sequence(elements: [
            Literal("get"),
            RuleReference("property_name", isToken: false),
            RuleReference("LPAREN", isToken: true),
            RuleReference("RPAREN", isToken: true),
            RuleReference("LBRACE", isToken: true),
            RuleReference("function_body", isToken: false),
            RuleReference("RBRACE", isToken: true)
          ]),
          Sequence(elements: [
            Literal("set"),
            RuleReference("property_name", isToken: false),
            RuleReference("LPAREN", isToken: true),
            RuleReference("formal_parameter", isToken: false),
            RuleReference("RPAREN", isToken: true),
            RuleReference("LBRACE", isToken: true),
            RuleReference("function_body", isToken: false),
            RuleReference("RBRACE", isToken: true)
          ]),
          Sequence(elements: [
            RuleReference("STAR", isToken: true),
            RuleReference("property_name", isToken: false),
            RuleReference("LPAREN", isToken: true),
            Optional(
                element: RuleReference("formal_parameters", isToken: false)),
            RuleReference("RPAREN", isToken: true),
            RuleReference("LBRACE", isToken: true),
            RuleReference("function_body", isToken: false),
            RuleReference("RBRACE", isToken: true)
          ])
        ]),
        lineNumber: 244),
    GrammarRule(
        name: "import_declaration",
        body: Alternation(choices: [
          Sequence(elements: [
            Literal("import"),
            RuleReference("import_clause", isToken: false),
            RuleReference("from_clause", isToken: false),
            Optional(
                element: RuleReference("import_attributes", isToken: false)),
            RuleReference("SEMICOLON", isToken: true)
          ]),
          Sequence(elements: [
            Literal("import"),
            RuleReference("module_specifier", isToken: false),
            Optional(
                element: RuleReference("import_attributes", isToken: false)),
            RuleReference("SEMICOLON", isToken: true)
          ])
        ]),
        lineNumber: 266),
    GrammarRule(
        name: "import_clause",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("default_import", isToken: false),
            Optional(
                element: Sequence(elements: [
              RuleReference("COMMA", isToken: true),
              RuleReference("named_imports", isToken: false)
            ]))
          ]),
          Sequence(elements: [
            RuleReference("default_import", isToken: false),
            Optional(
                element: Sequence(elements: [
              RuleReference("COMMA", isToken: true),
              RuleReference("namespace_import", isToken: false)
            ]))
          ]),
          RuleReference("named_imports", isToken: false),
          RuleReference("namespace_import", isToken: false)
        ]),
        lineNumber: 269),
    GrammarRule(
        name: "default_import",
        body: RuleReference("NAME", isToken: true),
        lineNumber: 274),
    GrammarRule(
        name: "named_imports",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          Optional(
              element: Sequence(elements: [
            RuleReference("import_specifier", isToken: false),
            Repetition(
                element: Sequence(elements: [
              RuleReference("COMMA", isToken: true),
              RuleReference("import_specifier", isToken: false)
            ])),
            Optional(element: RuleReference("COMMA", isToken: true))
          ])),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 276),
    GrammarRule(
        name: "import_specifier",
        body: Sequence(elements: [
          RuleReference("NAME", isToken: true),
          Optional(
              element: Sequence(elements: [
            Literal("as"),
            RuleReference("NAME", isToken: true)
          ]))
        ]),
        lineNumber: 278),
    GrammarRule(
        name: "namespace_import",
        body: Sequence(elements: [
          RuleReference("STAR", isToken: true),
          Literal("as"),
          RuleReference("NAME", isToken: true)
        ]),
        lineNumber: 280),
    GrammarRule(
        name: "from_clause",
        body: Sequence(elements: [
          Literal("from"),
          RuleReference("STRING", isToken: true)
        ]),
        lineNumber: 282),
    GrammarRule(
        name: "module_specifier",
        body: RuleReference("STRING", isToken: true),
        lineNumber: 284),
    GrammarRule(
        name: "import_attributes",
        body: Sequence(elements: [
          Literal("with"),
          RuleReference("LBRACE", isToken: true),
          RuleReference("attribute_list", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 296),
    GrammarRule(
        name: "attribute_list",
        body: Sequence(elements: [
          RuleReference("import_attribute", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("import_attribute", isToken: false)
          ])),
          Optional(element: RuleReference("COMMA", isToken: true))
        ]),
        lineNumber: 298),
    GrammarRule(
        name: "import_attribute",
        body: Sequence(elements: [
          Group(
              element: Alternation(choices: [
            RuleReference("NAME", isToken: true),
            RuleReference("STRING", isToken: true)
          ])),
          RuleReference("COLON", isToken: true),
          RuleReference("STRING", isToken: true)
        ]),
        lineNumber: 300),
    GrammarRule(
        name: "export_declaration",
        body: Alternation(choices: [
          Sequence(elements: [
            Literal("export"),
            Literal("default"),
            Group(
                element: Alternation(choices: [
              RuleReference("function_declaration", isToken: false),
              RuleReference("generator_declaration", isToken: false),
              RuleReference("async_function_declaration", isToken: false),
              RuleReference("async_generator_declaration", isToken: false),
              RuleReference("decorated_class_declaration", isToken: false),
              RuleReference("class_declaration", isToken: false),
              Sequence(elements: [
                RuleReference("assignment_expression", isToken: false),
                RuleReference("SEMICOLON", isToken: true)
              ])
            ]))
          ]),
          Sequence(elements: [
            Literal("export"),
            Group(
                element: Alternation(choices: [
              RuleReference("function_declaration", isToken: false),
              RuleReference("generator_declaration", isToken: false),
              RuleReference("async_function_declaration", isToken: false),
              RuleReference("async_generator_declaration", isToken: false),
              RuleReference("decorated_class_declaration", isToken: false),
              RuleReference("class_declaration", isToken: false),
              RuleReference("lexical_declaration", isToken: false),
              RuleReference("variable_statement", isToken: false)
            ]))
          ]),
          Sequence(elements: [
            Literal("export"),
            RuleReference("named_exports", isToken: false),
            Optional(
                element: Sequence(elements: [
              RuleReference("from_clause", isToken: false),
              Optional(
                  element: RuleReference("import_attributes", isToken: false))
            ])),
            RuleReference("SEMICOLON", isToken: true)
          ]),
          Sequence(elements: [
            Literal("export"),
            RuleReference("STAR", isToken: true),
            RuleReference("from_clause", isToken: false),
            Optional(
                element: RuleReference("import_attributes", isToken: false)),
            RuleReference("SEMICOLON", isToken: true)
          ])
        ]),
        lineNumber: 304),
    GrammarRule(
        name: "named_exports",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          Optional(
              element: Sequence(elements: [
            RuleReference("export_specifier", isToken: false),
            Repetition(
                element: Sequence(elements: [
              RuleReference("COMMA", isToken: true),
              RuleReference("export_specifier", isToken: false)
            ])),
            Optional(element: RuleReference("COMMA", isToken: true))
          ])),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 319),
    GrammarRule(
        name: "export_specifier",
        body: Sequence(elements: [
          RuleReference("NAME", isToken: true),
          Optional(
              element: Sequence(elements: [
            Literal("as"),
            RuleReference("NAME", isToken: true)
          ]))
        ]),
        lineNumber: 321),
    GrammarRule(
        name: "binding_pattern",
        body: Alternation(choices: [
          RuleReference("object_binding_pattern", isToken: false),
          RuleReference("array_binding_pattern", isToken: false)
        ]),
        lineNumber: 327),
    GrammarRule(
        name: "object_binding_pattern",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          Optional(
              element: Sequence(elements: [
            RuleReference("binding_property", isToken: false),
            Repetition(
                element: Sequence(elements: [
              RuleReference("COMMA", isToken: true),
              RuleReference("binding_property", isToken: false)
            ])),
            Optional(element: RuleReference("COMMA", isToken: true))
          ])),
          Optional(
              element: RuleReference("object_rest_property", isToken: false)),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 330),
    GrammarRule(
        name: "object_rest_property",
        body: Sequence(elements: [
          RuleReference("ELLIPSIS", isToken: true),
          RuleReference("NAME", isToken: true)
        ]),
        lineNumber: 333),
    GrammarRule(
        name: "array_binding_pattern",
        body: Sequence(elements: [
          RuleReference("LBRACKET", isToken: true),
          Optional(
              element: Sequence(elements: [
            RuleReference("binding_element", isToken: false),
            Repetition(
                element: Sequence(elements: [
              RuleReference("COMMA", isToken: true),
              RuleReference("binding_element", isToken: false)
            ])),
            Optional(element: RuleReference("COMMA", isToken: true))
          ])),
          RuleReference("RBRACKET", isToken: true)
        ]),
        lineNumber: 335),
    GrammarRule(
        name: "binding_property",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("property_name", isToken: false),
            RuleReference("COLON", isToken: true),
            RuleReference("binding_element", isToken: false)
          ]),
          Sequence(elements: [
            RuleReference("NAME", isToken: true),
            Optional(
                element: Sequence(elements: [
              RuleReference("EQUALS", isToken: true),
              RuleReference("assignment_expression", isToken: false)
            ]))
          ])
        ]),
        lineNumber: 337),
    GrammarRule(
        name: "binding_element",
        body: Alternation(choices: [
          Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("NAME", isToken: true),
              RuleReference("binding_pattern", isToken: false)
            ])),
            Optional(
                element: Sequence(elements: [
              RuleReference("EQUALS", isToken: true),
              RuleReference("assignment_expression", isToken: false)
            ]))
          ]),
          Sequence(elements: [
            RuleReference("ELLIPSIS", isToken: true),
            RuleReference("NAME", isToken: true)
          ])
        ]),
        lineNumber: 340),
    GrammarRule(
        name: "statement",
        body: Alternation(choices: [
          RuleReference("block", isToken: false),
          RuleReference("variable_statement", isToken: false),
          RuleReference("empty_statement", isToken: false),
          RuleReference("if_statement", isToken: false),
          RuleReference("while_statement", isToken: false),
          RuleReference("do_while_statement", isToken: false),
          RuleReference("for_statement", isToken: false),
          RuleReference("for_in_statement", isToken: false),
          RuleReference("for_of_statement", isToken: false),
          RuleReference("for_await_of_statement", isToken: false),
          RuleReference("continue_statement", isToken: false),
          RuleReference("break_statement", isToken: false),
          RuleReference("return_statement", isToken: false),
          RuleReference("with_statement", isToken: false),
          RuleReference("switch_statement", isToken: false),
          RuleReference("labelled_statement", isToken: false),
          RuleReference("try_statement", isToken: false),
          RuleReference("throw_statement", isToken: false),
          RuleReference("debugger_statement", isToken: false),
          RuleReference("using_declaration", isToken: false),
          RuleReference("await_using_declaration", isToken: false),
          RuleReference("expression_statement", isToken: false)
        ]),
        lineNumber: 349),
    GrammarRule(
        name: "block",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          Repetition(
              element: Group(
                  element: Alternation(choices: [
            RuleReference("function_declaration", isToken: false),
            RuleReference("generator_declaration", isToken: false),
            RuleReference("async_function_declaration", isToken: false),
            RuleReference("async_generator_declaration", isToken: false),
            RuleReference("decorated_class_declaration", isToken: false),
            RuleReference("class_declaration", isToken: false),
            RuleReference("lexical_declaration", isToken: false),
            RuleReference("statement", isToken: false)
          ]))),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 377),
    GrammarRule(
        name: "variable_statement",
        body: Sequence(elements: [
          Literal("var"),
          RuleReference("variable_declaration_list", isToken: false),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 379),
    GrammarRule(
        name: "variable_declaration_list",
        body: Sequence(elements: [
          RuleReference("variable_declaration", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("variable_declaration", isToken: false)
          ]))
        ]),
        lineNumber: 381),
    GrammarRule(
        name: "variable_declaration",
        body: Sequence(elements: [
          Group(
              element: Alternation(choices: [
            RuleReference("NAME", isToken: true),
            RuleReference("binding_pattern", isToken: false)
          ])),
          Optional(
              element: Sequence(elements: [
            RuleReference("EQUALS", isToken: true),
            RuleReference("assignment_expression", isToken: false)
          ]))
        ]),
        lineNumber: 383),
    GrammarRule(
        name: "empty_statement",
        body: RuleReference("SEMICOLON", isToken: true),
        lineNumber: 385),
    GrammarRule(
        name: "expression_statement",
        body: Sequence(elements: [
          NegativeLookahead(
              element: Group(
                  element: Alternation(choices: [
            RuleReference("LBRACE", isToken: true),
            Literal("function"),
            Literal("class"),
            Sequence(elements: [
              Literal("let"),
              RuleReference("LBRACKET", isToken: true)
            ]),
            Sequence(elements: [Literal("async"), Literal("function")])
          ]))),
          RuleReference("expression", isToken: false),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 387),
    GrammarRule(
        name: "if_statement",
        body: Sequence(elements: [
          Literal("if"),
          RuleReference("LPAREN", isToken: true),
          RuleReference("expression", isToken: false),
          RuleReference("RPAREN", isToken: true),
          RuleReference("statement", isToken: false),
          Optional(
              element: Sequence(elements: [
            Literal("else"),
            RuleReference("statement", isToken: false)
          ]))
        ]),
        lineNumber: 389),
    GrammarRule(
        name: "while_statement",
        body: Sequence(elements: [
          Literal("while"),
          RuleReference("LPAREN", isToken: true),
          RuleReference("expression", isToken: false),
          RuleReference("RPAREN", isToken: true),
          RuleReference("statement", isToken: false)
        ]),
        lineNumber: 391),
    GrammarRule(
        name: "do_while_statement",
        body: Sequence(elements: [
          Literal("do"),
          RuleReference("statement", isToken: false),
          Literal("while"),
          RuleReference("LPAREN", isToken: true),
          RuleReference("expression", isToken: false),
          RuleReference("RPAREN", isToken: true),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 393),
    GrammarRule(
        name: "for_statement",
        body: Sequence(elements: [
          Literal("for"),
          RuleReference("LPAREN", isToken: true),
          Group(
              element: Alternation(choices: [
            Sequence(elements: [
              Literal("var"),
              RuleReference("variable_declaration_list", isToken: false)
            ]),
            Sequence(elements: [
              Literal("let"),
              RuleReference("binding_list", isToken: false)
            ]),
            Sequence(elements: [
              Literal("const"),
              RuleReference("binding_list", isToken: false)
            ]),
            Optional(element: RuleReference("expression", isToken: false))
          ])),
          RuleReference("SEMICOLON", isToken: true),
          Optional(element: RuleReference("expression", isToken: false)),
          RuleReference("SEMICOLON", isToken: true),
          Optional(element: RuleReference("expression", isToken: false)),
          RuleReference("RPAREN", isToken: true),
          RuleReference("statement", isToken: false)
        ]),
        lineNumber: 395),
    GrammarRule(
        name: "for_in_statement",
        body: Sequence(elements: [
          Literal("for"),
          RuleReference("LPAREN", isToken: true),
          Group(
              element: Alternation(choices: [
            Sequence(elements: [
              Literal("var"),
              RuleReference("variable_declaration", isToken: false)
            ]),
            Sequence(elements: [
              Literal("let"),
              RuleReference("binding_element", isToken: false)
            ]),
            Sequence(elements: [
              Literal("const"),
              RuleReference("binding_element", isToken: false)
            ]),
            RuleReference("left_hand_side_expression", isToken: false)
          ])),
          Literal("in"),
          RuleReference("expression", isToken: false),
          RuleReference("RPAREN", isToken: true),
          RuleReference("statement", isToken: false)
        ]),
        lineNumber: 404),
    GrammarRule(
        name: "for_of_statement",
        body: Sequence(elements: [
          Literal("for"),
          RuleReference("LPAREN", isToken: true),
          Group(
              element: Alternation(choices: [
            Sequence(elements: [
              Literal("var"),
              RuleReference("variable_declaration", isToken: false)
            ]),
            Sequence(elements: [
              Literal("let"),
              RuleReference("binding_element", isToken: false)
            ]),
            Sequence(elements: [
              Literal("const"),
              RuleReference("binding_element", isToken: false)
            ]),
            Sequence(elements: [
              Literal("using"),
              RuleReference("binding_element", isToken: false)
            ]),
            RuleReference("left_hand_side_expression", isToken: false)
          ])),
          Literal("of"),
          RuleReference("assignment_expression", isToken: false),
          RuleReference("RPAREN", isToken: true),
          RuleReference("statement", isToken: false)
        ]),
        lineNumber: 421),
    GrammarRule(
        name: "for_await_of_statement",
        body: Sequence(elements: [
          Literal("for"),
          Literal("await"),
          RuleReference("LPAREN", isToken: true),
          Group(
              element: Alternation(choices: [
            Sequence(elements: [
              Literal("var"),
              RuleReference("variable_declaration", isToken: false)
            ]),
            Sequence(elements: [
              Literal("let"),
              RuleReference("binding_element", isToken: false)
            ]),
            Sequence(elements: [
              Literal("const"),
              RuleReference("binding_element", isToken: false)
            ]),
            Sequence(elements: [
              Literal("using"),
              RuleReference("binding_element", isToken: false)
            ]),
            Sequence(elements: [
              Literal("await"),
              Literal("using"),
              RuleReference("binding_element", isToken: false)
            ]),
            RuleReference("left_hand_side_expression", isToken: false)
          ])),
          Literal("of"),
          RuleReference("assignment_expression", isToken: false),
          RuleReference("RPAREN", isToken: true),
          RuleReference("statement", isToken: false)
        ]),
        lineNumber: 429),
    GrammarRule(
        name: "continue_statement",
        body: Sequence(elements: [
          Literal("continue"),
          Optional(element: RuleReference("NAME", isToken: true)),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 438),
    GrammarRule(
        name: "break_statement",
        body: Sequence(elements: [
          Literal("break"),
          Optional(element: RuleReference("NAME", isToken: true)),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 440),
    GrammarRule(
        name: "return_statement",
        body: Sequence(elements: [
          Literal("return"),
          Optional(element: RuleReference("expression", isToken: false)),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 442),
    GrammarRule(
        name: "with_statement",
        body: Sequence(elements: [
          Literal("with"),
          RuleReference("LPAREN", isToken: true),
          RuleReference("expression", isToken: false),
          RuleReference("RPAREN", isToken: true),
          RuleReference("statement", isToken: false)
        ]),
        lineNumber: 444),
    GrammarRule(
        name: "switch_statement",
        body: Sequence(elements: [
          Literal("switch"),
          RuleReference("LPAREN", isToken: true),
          RuleReference("expression", isToken: false),
          RuleReference("RPAREN", isToken: true),
          RuleReference("LBRACE", isToken: true),
          Repetition(element: RuleReference("case_clause", isToken: false)),
          Optional(
              element: Sequence(elements: [
            RuleReference("default_clause", isToken: false),
            Repetition(element: RuleReference("case_clause", isToken: false))
          ])),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 446),
    GrammarRule(
        name: "case_clause",
        body: Sequence(elements: [
          Literal("case"),
          RuleReference("expression", isToken: false),
          RuleReference("COLON", isToken: true),
          Repetition(
              element: Group(
                  element: Alternation(choices: [
            RuleReference("function_declaration", isToken: false),
            RuleReference("generator_declaration", isToken: false),
            RuleReference("async_function_declaration", isToken: false),
            RuleReference("async_generator_declaration", isToken: false),
            RuleReference("decorated_class_declaration", isToken: false),
            RuleReference("class_declaration", isToken: false),
            RuleReference("lexical_declaration", isToken: false),
            RuleReference("statement", isToken: false)
          ])))
        ]),
        lineNumber: 449),
    GrammarRule(
        name: "default_clause",
        body: Sequence(elements: [
          Literal("default"),
          RuleReference("COLON", isToken: true),
          Repetition(
              element: Group(
                  element: Alternation(choices: [
            RuleReference("function_declaration", isToken: false),
            RuleReference("generator_declaration", isToken: false),
            RuleReference("async_function_declaration", isToken: false),
            RuleReference("async_generator_declaration", isToken: false),
            RuleReference("decorated_class_declaration", isToken: false),
            RuleReference("class_declaration", isToken: false),
            RuleReference("lexical_declaration", isToken: false),
            RuleReference("statement", isToken: false)
          ])))
        ]),
        lineNumber: 451),
    GrammarRule(
        name: "labelled_statement",
        body: Sequence(elements: [
          RuleReference("NAME", isToken: true),
          RuleReference("COLON", isToken: true),
          RuleReference("statement", isToken: false)
        ]),
        lineNumber: 453),
    GrammarRule(
        name: "try_statement",
        body: Sequence(elements: [
          Literal("try"),
          RuleReference("block", isToken: false),
          Group(
              element: Alternation(choices: [
            Sequence(elements: [
              RuleReference("catch_clause", isToken: false),
              Optional(element: RuleReference("finally_clause", isToken: false))
            ]),
            RuleReference("finally_clause", isToken: false)
          ]))
        ]),
        lineNumber: 455),
    GrammarRule(
        name: "catch_clause",
        body: Sequence(elements: [
          Literal("catch"),
          Optional(
              element: Sequence(elements: [
            RuleReference("LPAREN", isToken: true),
            RuleReference("NAME", isToken: true),
            RuleReference("RPAREN", isToken: true)
          ])),
          RuleReference("block", isToken: false)
        ]),
        lineNumber: 457),
    GrammarRule(
        name: "finally_clause",
        body: Sequence(elements: [
          Literal("finally"),
          RuleReference("block", isToken: false)
        ]),
        lineNumber: 459),
    GrammarRule(
        name: "throw_statement",
        body: Sequence(elements: [
          Literal("throw"),
          RuleReference("expression", isToken: false),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 461),
    GrammarRule(
        name: "debugger_statement",
        body: Sequence(elements: [
          Literal("debugger"),
          RuleReference("SEMICOLON", isToken: true)
        ]),
        lineNumber: 463),
    GrammarRule(
        name: "expression",
        body: Sequence(elements: [
          RuleReference("assignment_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            RuleReference("assignment_expression", isToken: false)
          ]))
        ]),
        lineNumber: 469),
    GrammarRule(
        name: "assignment_expression",
        body: Alternation(choices: [
          RuleReference("arrow_function", isToken: false),
          RuleReference("async_arrow_function", isToken: false),
          RuleReference("yield_expression", isToken: false),
          Sequence(elements: [
            RuleReference("left_hand_side_expression", isToken: false),
            RuleReference("assignment_operator", isToken: false),
            RuleReference("assignment_expression", isToken: false)
          ]),
          RuleReference("conditional_expression", isToken: false)
        ]),
        lineNumber: 471),
    GrammarRule(
        name: "assignment_operator",
        body: Alternation(choices: [
          RuleReference("EQUALS", isToken: true),
          RuleReference("PLUS_EQUALS", isToken: true),
          RuleReference("MINUS_EQUALS", isToken: true),
          RuleReference("STAR_STAR_EQUALS", isToken: true),
          RuleReference("STAR_EQUALS", isToken: true),
          RuleReference("SLASH_EQUALS", isToken: true),
          RuleReference("PERCENT_EQUALS", isToken: true),
          RuleReference("AMPERSAND_EQUALS", isToken: true),
          RuleReference("PIPE_EQUALS", isToken: true),
          RuleReference("CARET_EQUALS", isToken: true),
          RuleReference("LEFT_SHIFT_EQUALS", isToken: true),
          RuleReference("RIGHT_SHIFT_EQUALS", isToken: true),
          RuleReference("UNSIGNED_RIGHT_SHIFT_EQUALS", isToken: true),
          RuleReference("OR_OR_EQUALS", isToken: true),
          RuleReference("AND_AND_EQUALS", isToken: true),
          RuleReference("NULLISH_COALESCE_EQUALS", isToken: true)
        ]),
        lineNumber: 477),
    GrammarRule(
        name: "conditional_expression",
        body: Sequence(elements: [
          RuleReference("nullish_coalescing_expression", isToken: false),
          Optional(
              element: Sequence(elements: [
            RuleReference("QUESTION", isToken: true),
            RuleReference("assignment_expression", isToken: false),
            RuleReference("COLON", isToken: true),
            RuleReference("assignment_expression", isToken: false)
          ]))
        ]),
        lineNumber: 484),
    GrammarRule(
        name: "nullish_coalescing_expression",
        body: Sequence(elements: [
          RuleReference("logical_or_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("NULLISH_COALESCE", isToken: true),
            RuleReference("logical_or_expression", isToken: false)
          ]))
        ]),
        lineNumber: 487),
    GrammarRule(
        name: "logical_or_expression",
        body: Sequence(elements: [
          RuleReference("logical_and_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("OR_OR", isToken: true),
            RuleReference("logical_and_expression", isToken: false)
          ]))
        ]),
        lineNumber: 490),
    GrammarRule(
        name: "logical_and_expression",
        body: Sequence(elements: [
          RuleReference("bitwise_or_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("AND_AND", isToken: true),
            RuleReference("bitwise_or_expression", isToken: false)
          ]))
        ]),
        lineNumber: 492),
    GrammarRule(
        name: "bitwise_or_expression",
        body: Sequence(elements: [
          RuleReference("bitwise_xor_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("PIPE", isToken: true),
            RuleReference("bitwise_xor_expression", isToken: false)
          ]))
        ]),
        lineNumber: 494),
    GrammarRule(
        name: "bitwise_xor_expression",
        body: Sequence(elements: [
          RuleReference("bitwise_and_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("CARET", isToken: true),
            RuleReference("bitwise_and_expression", isToken: false)
          ]))
        ]),
        lineNumber: 496),
    GrammarRule(
        name: "bitwise_and_expression",
        body: Sequence(elements: [
          RuleReference("equality_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            RuleReference("AMPERSAND", isToken: true),
            RuleReference("equality_expression", isToken: false)
          ]))
        ]),
        lineNumber: 498),
    GrammarRule(
        name: "equality_expression",
        body: Sequence(elements: [
          RuleReference("relational_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("STRICT_EQUALS", isToken: true),
              RuleReference("STRICT_NOT_EQUALS", isToken: true),
              RuleReference("EQUALS_EQUALS", isToken: true),
              RuleReference("NOT_EQUALS", isToken: true)
            ])),
            RuleReference("relational_expression", isToken: false)
          ]))
        ]),
        lineNumber: 500),
    GrammarRule(
        name: "relational_expression",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("shift_expression", isToken: false),
            Repetition(
                element: Sequence(elements: [
              Group(
                  element: Alternation(choices: [
                RuleReference("LESS_THAN", isToken: true),
                RuleReference("GREATER_THAN", isToken: true),
                RuleReference("LESS_EQUALS", isToken: true),
                RuleReference("GREATER_EQUALS", isToken: true),
                Literal("instanceof"),
                Literal("in")
              ])),
              RuleReference("shift_expression", isToken: false)
            ]))
          ]),
          Sequence(elements: [
            RuleReference("PRIVATE_NAME", isToken: true),
            Literal("in"),
            RuleReference("shift_expression", isToken: false)
          ])
        ]),
        lineNumber: 504),
    GrammarRule(
        name: "shift_expression",
        body: Sequence(elements: [
          RuleReference("additive_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("LEFT_SHIFT", isToken: true),
              RuleReference("RIGHT_SHIFT", isToken: true),
              RuleReference("UNSIGNED_RIGHT_SHIFT", isToken: true)
            ])),
            RuleReference("additive_expression", isToken: false)
          ]))
        ]),
        lineNumber: 509),
    GrammarRule(
        name: "additive_expression",
        body: Sequence(elements: [
          RuleReference("multiplicative_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("PLUS", isToken: true),
              RuleReference("MINUS", isToken: true)
            ])),
            RuleReference("multiplicative_expression", isToken: false)
          ]))
        ]),
        lineNumber: 512),
    GrammarRule(
        name: "multiplicative_expression",
        body: Sequence(elements: [
          RuleReference("exponentiation_expression", isToken: false),
          Repetition(
              element: Sequence(elements: [
            Group(
                element: Alternation(choices: [
              RuleReference("STAR", isToken: true),
              RuleReference("SLASH", isToken: true),
              RuleReference("PERCENT", isToken: true)
            ])),
            RuleReference("exponentiation_expression", isToken: false)
          ]))
        ]),
        lineNumber: 515),
    GrammarRule(
        name: "exponentiation_expression",
        body: Sequence(elements: [
          RuleReference("unary_expression", isToken: false),
          Optional(
              element: Sequence(elements: [
            RuleReference("STAR_STAR", isToken: true),
            RuleReference("exponentiation_expression", isToken: false)
          ]))
        ]),
        lineNumber: 518),
    GrammarRule(
        name: "unary_expression",
        body: Alternation(choices: [
          RuleReference("postfix_expression", isToken: false),
          RuleReference("await_expression", isToken: false),
          Sequence(elements: [
            Literal("delete"),
            RuleReference("unary_expression", isToken: false)
          ]),
          Sequence(elements: [
            Literal("void"),
            RuleReference("unary_expression", isToken: false)
          ]),
          Sequence(elements: [
            Literal("typeof"),
            RuleReference("unary_expression", isToken: false)
          ]),
          Sequence(elements: [
            RuleReference("PLUS_PLUS", isToken: true),
            RuleReference("unary_expression", isToken: false)
          ]),
          Sequence(elements: [
            RuleReference("MINUS_MINUS", isToken: true),
            RuleReference("unary_expression", isToken: false)
          ]),
          Sequence(elements: [
            RuleReference("PLUS", isToken: true),
            RuleReference("unary_expression", isToken: false)
          ]),
          Sequence(elements: [
            RuleReference("MINUS", isToken: true),
            RuleReference("unary_expression", isToken: false)
          ]),
          Sequence(elements: [
            RuleReference("TILDE", isToken: true),
            RuleReference("unary_expression", isToken: false)
          ]),
          Sequence(elements: [
            RuleReference("BANG", isToken: true),
            RuleReference("unary_expression", isToken: false)
          ])
        ]),
        lineNumber: 520),
    GrammarRule(
        name: "postfix_expression",
        body: Sequence(elements: [
          RuleReference("left_hand_side_expression", isToken: false),
          Optional(
              element: Alternation(choices: [
            RuleReference("PLUS_PLUS", isToken: true),
            RuleReference("MINUS_MINUS", isToken: true)
          ]))
        ]),
        lineNumber: 532),
    GrammarRule(
        name: "left_hand_side_expression",
        body: Alternation(choices: [
          RuleReference("call_expression", isToken: false),
          RuleReference("optional_chain_expression", isToken: false),
          RuleReference("new_expression", isToken: false)
        ]),
        lineNumber: 534),
    GrammarRule(
        name: "call_expression",
        body: Sequence(elements: [
          RuleReference("member_expression", isToken: false),
          RuleReference("arguments", isToken: false),
          Repetition(
              element: Alternation(choices: [
            RuleReference("arguments", isToken: false),
            Sequence(elements: [
              RuleReference("DOT", isToken: true),
              RuleReference("NAME", isToken: true)
            ]),
            Sequence(elements: [
              RuleReference("DOT", isToken: true),
              RuleReference("reserved_word", isToken: false)
            ]),
            Sequence(elements: [
              RuleReference("DOT", isToken: true),
              RuleReference("PRIVATE_NAME", isToken: true)
            ]),
            Sequence(elements: [
              RuleReference("LBRACKET", isToken: true),
              RuleReference("expression", isToken: false),
              RuleReference("RBRACKET", isToken: true)
            ]),
            RuleReference("template_literal", isToken: false)
          ]))
        ]),
        lineNumber: 538),
    GrammarRule(
        name: "optional_chain_expression",
        body: Sequence(elements: [
          RuleReference("member_expression", isToken: false),
          Repetition(
              element: Alternation(choices: [
            Sequence(elements: [
              RuleReference("OPTIONAL_CHAIN", isToken: true),
              RuleReference("NAME", isToken: true)
            ]),
            Sequence(elements: [
              RuleReference("OPTIONAL_CHAIN", isToken: true),
              RuleReference("reserved_word", isToken: false)
            ]),
            Sequence(elements: [
              RuleReference("OPTIONAL_CHAIN", isToken: true),
              RuleReference("PRIVATE_NAME", isToken: true)
            ]),
            Sequence(elements: [
              RuleReference("OPTIONAL_CHAIN", isToken: true),
              RuleReference("LBRACKET", isToken: true),
              RuleReference("expression", isToken: false),
              RuleReference("RBRACKET", isToken: true)
            ]),
            Sequence(elements: [
              RuleReference("OPTIONAL_CHAIN", isToken: true),
              RuleReference("arguments", isToken: false)
            ]),
            Sequence(elements: [
              RuleReference("DOT", isToken: true),
              RuleReference("NAME", isToken: true)
            ]),
            Sequence(elements: [
              RuleReference("DOT", isToken: true),
              RuleReference("reserved_word", isToken: false)
            ]),
            Sequence(elements: [
              RuleReference("DOT", isToken: true),
              RuleReference("PRIVATE_NAME", isToken: true)
            ]),
            Sequence(elements: [
              RuleReference("LBRACKET", isToken: true),
              RuleReference("expression", isToken: false),
              RuleReference("RBRACKET", isToken: true)
            ]),
            RuleReference("arguments", isToken: false),
            RuleReference("template_literal", isToken: false)
          ]))
        ]),
        lineNumber: 542),
    GrammarRule(
        name: "new_expression",
        body: Alternation(choices: [
          RuleReference("member_expression", isToken: false),
          Sequence(elements: [
            Literal("new"),
            RuleReference("new_expression", isToken: false)
          ])
        ]),
        lineNumber: 553),
    GrammarRule(
        name: "member_expression",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("primary_expression", isToken: false),
            Repetition(
                element: Alternation(choices: [
              Sequence(elements: [
                RuleReference("DOT", isToken: true),
                RuleReference("NAME", isToken: true)
              ]),
              Sequence(elements: [
                RuleReference("DOT", isToken: true),
                RuleReference("reserved_word", isToken: false)
              ]),
              Sequence(elements: [
                RuleReference("DOT", isToken: true),
                RuleReference("PRIVATE_NAME", isToken: true)
              ]),
              Sequence(elements: [
                RuleReference("LBRACKET", isToken: true),
                RuleReference("expression", isToken: false),
                RuleReference("RBRACKET", isToken: true)
              ]),
              RuleReference("template_literal", isToken: false)
            ]))
          ]),
          Sequence(elements: [
            Literal("new"),
            RuleReference("member_expression", isToken: false),
            RuleReference("arguments", isToken: false)
          ]),
          Sequence(elements: [
            Literal("super"),
            RuleReference("DOT", isToken: true),
            RuleReference("NAME", isToken: true)
          ]),
          Sequence(elements: [
            RuleReference("DOT", isToken: true),
            RuleReference("reserved_word", isToken: false)
          ]),
          Sequence(elements: [
            Literal("super"),
            RuleReference("LBRACKET", isToken: true),
            RuleReference("expression", isToken: false),
            RuleReference("RBRACKET", isToken: true)
          ]),
          Sequence(elements: [
            Literal("new"),
            RuleReference("DOT", isToken: true),
            Literal("target")
          ])
        ]),
        lineNumber: 556),
    GrammarRule(
        name: "arguments",
        body: Sequence(elements: [
          RuleReference("LPAREN", isToken: true),
          Optional(
              element: Sequence(elements: [
            RuleReference("argument_list", isToken: false),
            Optional(element: RuleReference("COMMA", isToken: true))
          ])),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 564),
    GrammarRule(
        name: "argument_list",
        body: Sequence(elements: [
          Group(
              element: Alternation(choices: [
            RuleReference("spread_element", isToken: false),
            RuleReference("assignment_expression", isToken: false)
          ])),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            Group(
                element: Alternation(choices: [
              RuleReference("spread_element", isToken: false),
              RuleReference("assignment_expression", isToken: false)
            ]))
          ]))
        ]),
        lineNumber: 566),
    GrammarRule(
        name: "spread_element",
        body: Sequence(elements: [
          RuleReference("ELLIPSIS", isToken: true),
          RuleReference("assignment_expression", isToken: false)
        ]),
        lineNumber: 569),
    GrammarRule(
        name: "arrow_function",
        body: Sequence(elements: [
          RuleReference("arrow_parameters", isToken: false),
          RuleReference("ARROW", isToken: true),
          RuleReference("concise_body", isToken: false)
        ]),
        lineNumber: 571),
    GrammarRule(
        name: "arrow_parameters",
        body: Alternation(choices: [
          RuleReference("NAME", isToken: true),
          Sequence(elements: [
            RuleReference("LPAREN", isToken: true),
            Optional(
                element: RuleReference("formal_parameters", isToken: false)),
            RuleReference("RPAREN", isToken: true)
          ])
        ]),
        lineNumber: 573),
    GrammarRule(
        name: "concise_body",
        body: Alternation(choices: [
          RuleReference("assignment_expression", isToken: false),
          Sequence(elements: [
            RuleReference("LBRACE", isToken: true),
            RuleReference("function_body", isToken: false),
            RuleReference("RBRACE", isToken: true)
          ])
        ]),
        lineNumber: 576),
    GrammarRule(
        name: "primary_expression",
        body: Alternation(choices: [
          Literal("this"),
          RuleReference("async_function_expression", isToken: false),
          RuleReference("async_generator_expression", isToken: false),
          RuleReference("NAME", isToken: true),
          RuleReference("NUMBER", isToken: true),
          RuleReference("BIGINT", isToken: true),
          RuleReference("STRING", isToken: true),
          RuleReference("REGEX", isToken: true),
          Literal("true"),
          Literal("false"),
          Literal("null"),
          RuleReference("array_literal", isToken: false),
          RuleReference("object_literal", isToken: false),
          RuleReference("function_expression", isToken: false),
          RuleReference("generator_expression", isToken: false),
          RuleReference("class_expression", isToken: false),
          RuleReference("template_literal", isToken: false),
          RuleReference("dynamic_import", isToken: false),
          RuleReference("import_meta", isToken: false),
          Sequence(elements: [
            RuleReference("LPAREN", isToken: true),
            RuleReference("expression", isToken: false),
            RuleReference("RPAREN", isToken: true)
          ])
        ]),
        lineNumber: 579),
    GrammarRule(
        name: "dynamic_import",
        body: Sequence(elements: [
          Literal("import"),
          RuleReference("LPAREN", isToken: true),
          RuleReference("assignment_expression", isToken: false),
          RuleReference("RPAREN", isToken: true)
        ]),
        lineNumber: 600),
    GrammarRule(
        name: "import_meta",
        body: Sequence(elements: [
          Literal("import"),
          RuleReference("DOT", isToken: true),
          Literal("meta")
        ]),
        lineNumber: 602),
    GrammarRule(
        name: "array_literal",
        body: Sequence(elements: [
          RuleReference("LBRACKET", isToken: true),
          Optional(element: RuleReference("element_list", isToken: false)),
          RuleReference("RBRACKET", isToken: true)
        ]),
        lineNumber: 604),
    GrammarRule(
        name: "element_list",
        body: Sequence(elements: [
          Optional(
              element: Alternation(choices: [
            RuleReference("spread_element", isToken: false),
            RuleReference("assignment_expression", isToken: false)
          ])),
          Repetition(
              element: Sequence(elements: [
            RuleReference("COMMA", isToken: true),
            Optional(
                element: Alternation(choices: [
              RuleReference("spread_element", isToken: false),
              RuleReference("assignment_expression", isToken: false)
            ]))
          ]))
        ]),
        lineNumber: 606),
    GrammarRule(
        name: "object_literal",
        body: Sequence(elements: [
          RuleReference("LBRACE", isToken: true),
          Optional(
              element: Sequence(elements: [
            RuleReference("property_definition", isToken: false),
            Repetition(
                element: Sequence(elements: [
              RuleReference("COMMA", isToken: true),
              RuleReference("property_definition", isToken: false)
            ])),
            Optional(element: RuleReference("COMMA", isToken: true))
          ])),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 609),
    GrammarRule(
        name: "property_definition",
        body: Alternation(choices: [
          Sequence(elements: [
            RuleReference("property_name", isToken: false),
            RuleReference("COLON", isToken: true),
            RuleReference("assignment_expression", isToken: false)
          ]),
          RuleReference("method_definition", isToken: false),
          RuleReference("async_method", isToken: false),
          RuleReference("NAME", isToken: true),
          RuleReference("object_spread_property", isToken: false)
        ]),
        lineNumber: 611),
    GrammarRule(
        name: "object_spread_property",
        body: Sequence(elements: [
          RuleReference("ELLIPSIS", isToken: true),
          RuleReference("assignment_expression", isToken: false)
        ]),
        lineNumber: 617),
    GrammarRule(
        name: "reserved_word",
        body: Alternation(choices: [
          Literal("await"),
          Literal("break"),
          Literal("case"),
          Literal("catch"),
          Literal("class"),
          Literal("const"),
          Literal("continue"),
          Literal("debugger"),
          Literal("default"),
          Literal("delete"),
          Literal("do"),
          Literal("else"),
          Literal("enum"),
          Literal("export"),
          Literal("extends"),
          Literal("false"),
          Literal("finally"),
          Literal("for"),
          Literal("function"),
          Literal("if"),
          Literal("import"),
          Literal("in"),
          Literal("instanceof"),
          Literal("let"),
          Literal("new"),
          Literal("null"),
          Literal("return"),
          Literal("super"),
          Literal("switch"),
          Literal("this"),
          Literal("throw"),
          Literal("true"),
          Literal("try"),
          Literal("typeof"),
          Literal("var"),
          Literal("void"),
          Literal("while"),
          Literal("with"),
          Literal("yield")
        ]),
        lineNumber: 619),
    GrammarRule(
        name: "property_name",
        body: Alternation(choices: [
          RuleReference("NAME", isToken: true),
          RuleReference("reserved_word", isToken: false),
          RuleReference("STRING", isToken: true),
          RuleReference("NUMBER", isToken: true),
          Sequence(elements: [
            RuleReference("LBRACKET", isToken: true),
            RuleReference("assignment_expression", isToken: false),
            RuleReference("RBRACKET", isToken: true)
          ])
        ]),
        lineNumber: 659),
    GrammarRule(
        name: "function_expression",
        body: Sequence(elements: [
          Literal("function"),
          Optional(element: RuleReference("NAME", isToken: true)),
          RuleReference("LPAREN", isToken: true),
          Optional(element: RuleReference("formal_parameters", isToken: false)),
          RuleReference("RPAREN", isToken: true),
          RuleReference("LBRACE", isToken: true),
          RuleReference("function_body", isToken: false),
          RuleReference("RBRACE", isToken: true)
        ]),
        lineNumber: 665),
    GrammarRule(
        name: "template_literal",
        body: Alternation(choices: [
          RuleReference("TEMPLATE_NO_SUB", isToken: true),
          Sequence(elements: [
            RuleReference("TEMPLATE_HEAD", isToken: true),
            Repetition(
                element: Sequence(elements: [
              RuleReference("expression", isToken: false),
              RuleReference("TEMPLATE_MIDDLE", isToken: true)
            ])),
            RuleReference("expression", isToken: false),
            RuleReference("TEMPLATE_TAIL", isToken: true)
          ])
        ]),
        lineNumber: 668),
  ],
);
