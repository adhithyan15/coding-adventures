// AUTO-GENERATED FILE - DO NOT EDIT
// Source: code/grammars/xml/xml.grammar
// Regenerate with: grammar-tools compile-grammar <source.grammar>
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

final parserGrammar = ParserGrammar(
  version: 1,
  rules: [
    GrammarRule(
        name: "document",
        body: Sequence(elements: [
          Repetition(element: RuleReference("misc", isToken: false)),
          RuleReference("element", isToken: false),
          Repetition(element: RuleReference("misc", isToken: false))
        ]),
        lineNumber: 45),
    GrammarRule(
        name: "misc",
        body: Alternation(choices: [
          RuleReference("pi", isToken: false),
          RuleReference("comment", isToken: false)
        ]),
        lineNumber: 50),
    GrammarRule(
        name: "element",
        body: Alternation(choices: [
          RuleReference("empty_element", isToken: false),
          RuleReference("container_element", isToken: false)
        ]),
        lineNumber: 60),
    GrammarRule(
        name: "empty_element",
        body: Sequence(elements: [
          RuleReference("OPEN_TAG_START", isToken: true),
          RuleReference("TAG_NAME", isToken: true),
          Repetition(element: RuleReference("attribute", isToken: false)),
          RuleReference("SELF_CLOSE", isToken: true)
        ]),
        lineNumber: 62),
    GrammarRule(
        name: "container_element",
        body: Sequence(elements: [
          RuleReference("OPEN_TAG_START", isToken: true),
          RuleReference("TAG_NAME", isToken: true),
          Repetition(element: RuleReference("attribute", isToken: false)),
          RuleReference("TAG_CLOSE", isToken: true),
          Repetition(element: RuleReference("content", isToken: false)),
          RuleReference("CLOSE_TAG_START", isToken: true),
          RuleReference("TAG_NAME", isToken: true),
          RuleReference("TAG_CLOSE", isToken: true)
        ]),
        lineNumber: 64),
    GrammarRule(
        name: "attribute",
        body: Sequence(elements: [
          RuleReference("TAG_NAME", isToken: true),
          RuleReference("ATTR_EQUALS", isToken: true),
          RuleReference("ATTR_VALUE", isToken: true)
        ]),
        lineNumber: 72),
    GrammarRule(
        name: "content",
        body: Alternation(choices: [
          RuleReference("element", isToken: false),
          RuleReference("comment", isToken: false),
          RuleReference("cdata", isToken: false),
          RuleReference("pi", isToken: false),
          RuleReference("CHAR_REF", isToken: true),
          RuleReference("ENTITY_REF", isToken: true),
          RuleReference("TEXT", isToken: true)
        ]),
        lineNumber: 87),
    GrammarRule(
        name: "comment",
        body: Sequence(elements: [
          RuleReference("COMMENT_START", isToken: true),
          Repetition(element: RuleReference("COMMENT_TEXT", isToken: true)),
          RuleReference("COMMENT_END", isToken: true)
        ]),
        lineNumber: 94),
    GrammarRule(
        name: "cdata",
        body: Sequence(elements: [
          RuleReference("CDATA_START", isToken: true),
          Repetition(element: RuleReference("CDATA_TEXT", isToken: true)),
          RuleReference("CDATA_END", isToken: true)
        ]),
        lineNumber: 100),
    GrammarRule(
        name: "pi",
        body: Sequence(elements: [
          RuleReference("PI_START", isToken: true),
          RuleReference("PI_TARGET", isToken: true),
          Repetition(element: RuleReference("PI_TEXT", isToken: true)),
          RuleReference("PI_END", isToken: true)
        ]),
        lineNumber: 107),
  ],
);
