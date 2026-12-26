"""Tests for the TypeScript Parser.

These tests verify that the grammar-driven parser, when loaded with the
``typescript.grammar`` file, correctly parses TypeScript source code into ASTs.
"""

from __future__ import annotations

import dataclasses
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from grammar_tools import (
    Alternation,
    ParserGrammar,
    RuleReference,
    parse_parser_grammar,
)
from lang_parser import ASTNode, GrammarParseError, GrammarParser
from lexer import Token, TokenType
from typescript_lexer import tokenize_typescript

from typescript_parser import create_typescript_parser, parse_typescript
from typescript_parser.parser import _resolve_grammar_path

# ============================================================================
# Helpers
# ============================================================================


def find_nodes(node: ASTNode, rule_name: str) -> list[ASTNode]:
    """Recursively find all descendant nodes with the given rule name."""
    results: list[ASTNode] = []
    if node.rule_name == rule_name:
        results.append(node)
    for child in node.children:
        if isinstance(child, ASTNode):
            results.extend(find_nodes(child, rule_name))
    return results


def find_tokens(node: ASTNode) -> list[Token]:
    """Recursively collect all Token leaves from an AST."""
    tokens: list[Token] = []
    for child in node.children:
        if isinstance(child, Token):
            tokens.append(child)
        elif isinstance(child, ASTNode):
            tokens.extend(find_tokens(child))
    return tokens


# ============================================================================
# Test: Variable Declarations
# ============================================================================


class TestVarDeclarations:
    """Test parsing of TypeScript variable declarations."""

    def test_let_declaration(self) -> None:
        """Parse ``let x = 1 + 2;`` — a let variable declaration."""
        ast = parse_typescript("let x = 1 + 2;")
        assert ast.rule_name == "program"

        var_decls = find_nodes(ast, "var_declaration")
        assert len(var_decls) == 1

        tokens = find_tokens(var_decls[0])
        keywords = [t for t in tokens if t.type == TokenType.KEYWORD]
        assert keywords[0].value == "let"

        names = [t for t in tokens if t.type == TokenType.NAME]
        assert names[0].value == "x"

    def test_const_declaration(self) -> None:
        """Parse ``const y = 42;`` — a const variable declaration."""
        ast = parse_typescript("const y = 42;")

        var_decls = find_nodes(ast, "var_declaration")
        assert len(var_decls) == 1

        tokens = find_tokens(var_decls[0])
        keywords = [t for t in tokens if t.type == TokenType.KEYWORD]
        assert keywords[0].value == "const"


# ============================================================================
# Test: Assignments
# ============================================================================


class TestAssignments:
    """Test parsing of TypeScript assignment statements."""

    def test_simple_assignment(self) -> None:
        """Parse ``x = 5;`` — a simple assignment."""
        ast = parse_typescript("x = 5;")

        assignments = find_nodes(ast, "assignment")
        assert len(assignments) == 1


# ============================================================================
# Test: Expression Statements
# ============================================================================


class TestExpressionStatements:
    """Test parsing of bare expression statements."""

    def test_expression_statement(self) -> None:
        """Parse ``1 + 2;`` — an expression statement."""
        ast = parse_typescript("1 + 2;")

        expr_stmts = find_nodes(ast, "expression_stmt")
        assert len(expr_stmts) == 1


# ============================================================================
# Test: Operator Precedence
# ============================================================================


class TestOperatorPrecedence:
    """Test that the parser correctly handles operator precedence."""

    def test_multiplication_before_addition(self) -> None:
        """Parse ``1 + 2 * 3;`` — multiplication has higher precedence."""
        ast = parse_typescript("1 + 2 * 3;")

        terms = find_nodes(ast, "term")
        star_terms = [
            t for t in terms
            if any(
                isinstance(c, Token) and c.value == "*"
                for c in t.children
            )
        ]
        assert len(star_terms) == 1


# ============================================================================
# Test: Multiple Statements
# ============================================================================


class TestMultipleStatements:
    """Test parsing of programs with multiple statements."""

    def test_two_var_declarations(self) -> None:
        """Parse two variable declarations."""
        ast = parse_typescript("let x = 1;let y = 2;")

        var_decls = find_nodes(ast, "var_declaration")
        assert len(var_decls) == 2


# ============================================================================
# Test: Factory Function
# ============================================================================


class TestCreateTypescriptParser:
    """Test the ``create_typescript_parser()`` factory function."""

    def test_creates_parser(self) -> None:
        """The factory should return a GrammarParser with a parse method."""
        parser = create_typescript_parser("let x = 1;")
        assert hasattr(parser, "parse")

    def test_factory_produces_same_result(self) -> None:
        """The factory should produce the same AST as parse_typescript()."""
        source = "let x = 1 + 2;"
        ast_direct = parse_typescript(source)
        ast_factory = create_typescript_parser(source).parse()

        assert ast_direct.rule_name == ast_factory.rule_name
        assert len(ast_direct.children) == len(ast_factory.children)


# ============================================================================
# Test: Version Parameter
# ============================================================================


class TestVersionParameter:
    """Test that the ``version`` parameter loads the correct versioned grammar.

    Each TypeScript version corresponds to both a ``.tokens`` file and a
    ``.grammar`` file under ``code/grammars/typescript/``.  The version-aware
    parser must:

    1. Accept all six valid version strings without raising errors.
    2. Still produce a valid AST — core constructs like ``var_declaration``
       exist in all versioned grammars.
    3. Raise ``ValueError`` for unknown version strings.
    4. Treat ``None`` and ``""`` as "use the generic grammar".
    """

    def test_no_version_uses_generic_grammar(self) -> None:
        """Omitting ``version`` (``None``) loads the generic typescript.grammar."""
        ast = parse_typescript("let x = 1 + 2;")
        assert ast.rule_name == "program"

    def test_empty_string_uses_generic_grammar(self) -> None:
        """An empty string version also loads the generic typescript.grammar."""
        ast = parse_typescript("let x = 1;", "")
        assert ast.rule_name == "program"

    def test_ts10_version(self) -> None:
        """``ts1.0`` grammar parses TypeScript 1.0 source correctly."""
        ast = parse_typescript("var x = 1;", "ts1.0")
        assert ast.rule_name == "program"

    def test_ts20_version(self) -> None:
        """``ts2.0`` grammar parses TypeScript 2.0 source correctly."""
        ast = parse_typescript("let x = 1;", "ts2.0")
        assert ast.rule_name == "program"

    def test_ts30_version(self) -> None:
        """``ts3.0`` grammar parses TypeScript 3.0 source correctly."""
        ast = parse_typescript("const y = 2;", "ts3.0")
        assert ast.rule_name == "program"

    def test_ts40_version(self) -> None:
        """``ts4.0`` grammar parses TypeScript 4.0 source correctly."""
        ast = parse_typescript("let x = 1;", "ts4.0")
        assert ast.rule_name == "program"

    def test_ts50_version(self) -> None:
        """``ts5.0`` grammar parses TypeScript 5.0 source correctly."""
        ast = parse_typescript("const x = 42;", "ts5.0")
        assert ast.rule_name == "program"

    def test_ts58_version(self) -> None:
        """``ts5.8`` grammar parses TypeScript 5.8 source correctly."""
        ast = parse_typescript("let x = 1 + 2;", "ts5.8")
        assert ast.rule_name == "program"

    def test_unknown_version_raises_value_error(self) -> None:
        """An unrecognized version string must raise ``ValueError``."""
        with _raises(ValueError, match="Unknown TypeScript version"):
            parse_typescript("let x = 1;", "ts99.0")

    def test_version_propagates_to_factory(self) -> None:
        """``create_typescript_parser`` with a version should produce a valid AST."""
        # TypeScript 1.0 is ES5-based; ``var`` is the canonical declaration
        # keyword (``let``/``const`` are context keywords, not hard keywords).
        parser = create_typescript_parser("var x = 1;", "ts1.0")
        ast = parser.parse()
        assert ast.rule_name == "program"


class TestTs58TemplateLiterals:
    """Test ts5.8 template literals with and without substitutions.

    The ts5.8 lexer uses lexer modes to split a template literal at each
    ``${ ... }`` substitution::

        source           tokens
        ---------------  ----------------------------------------------------
        `plain`          TEMPLATE_NO_SUB
        `a${b}c`         TEMPLATE_HEAD  b  TEMPLATE_TAIL
        `a${b}c${d}e`    TEMPLATE_HEAD  b  TEMPLATE_MIDDLE  d  TEMPLATE_TAIL
        `${a}${b}`       TEMPLATE_HEAD  a  TEMPLATE_MIDDLE  b  TEMPLATE_TAIL

    Every substitution is followed by MIDDLE or TAIL, so the grammar has to
    read one more expression before the closing TEMPLATE_TAIL::

        template_literal = TEMPLATE_NO_SUB
                         | TEMPLATE_HEAD { expression TEMPLATE_MIDDLE }
                           expression TEMPLATE_TAIL ;

    The old rule (``TEMPLATE_HEAD { template_span } TEMPLATE_TAIL``, with
    ``template_span = expression TEMPLATE_MIDDLE``) dropped that last
    expression, so every template with a substitution failed to parse.
    """

    @staticmethod
    def _template_token_types(source: str) -> list[str]:
        """Parse ``source`` with ts5.8 and return its template's token types."""
        ast = parse_typescript(source, "ts5.8")
        assert ast.rule_name == "program"
        templates = find_nodes(ast, "template_literal")
        assert len(templates) == 1, f"expected 1 template_literal, got {len(templates)}"
        return [_type_name(t) for t in find_tokens(templates[0])]

    def test_one_substitution(self) -> None:
        """``let x = `a${b}c`;`` — HEAD, one expression, TAIL."""
        types = self._template_token_types("let x = `a${b}c`;")
        assert types == ["TEMPLATE_HEAD", "NAME", "TEMPLATE_TAIL"]

    def test_two_substitutions(self) -> None:
        """``let y = `a${b}c${d}e`;`` — a MIDDLE between the two expressions."""
        types = self._template_token_types("let y = `a${b}c${d}e`;")
        assert types == [
            "TEMPLATE_HEAD",
            "NAME",
            "TEMPLATE_MIDDLE",
            "NAME",
            "TEMPLATE_TAIL",
        ]

    def test_no_substitution(self) -> None:
        """``let z = `plain`;`` — a single TEMPLATE_NO_SUB token."""
        types = self._template_token_types("let z = `plain`;")
        assert types == ["TEMPLATE_NO_SUB"]

    def test_only_substitutions(self) -> None:
        """``let w = `${a}${b}`;`` — no literal text around the expressions."""
        types = self._template_token_types("let w = `${a}${b}`;")
        assert types == [
            "TEMPLATE_HEAD",
            "NAME",
            "TEMPLATE_MIDDLE",
            "NAME",
            "TEMPLATE_TAIL",
        ]


class TestAssignmentOrder:
    """``assignment_expression`` alternatives in PEG order, per version (#22207).

    The parser is an ordered-choice packrat PEG: an alternation commits to
    the first alternative that matches and never revisits that choice when
    a later token fails. ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8 listed
    ``conditional_expression`` first, so ``x = 5;`` matched ``x`` and then
    failed at ``=``. The conditional also matches a prefix of ``(a) => a``
    and ``x as T``, so those were dead in ts3.0-ts5.8 (ts4.0 included).

    The grammars now list the assignment form first and the conditional
    last. Which form each version has::

        form                      versions
        ------------------------  ----------------
        x = 5;  a.b = c;  ...     all six
        x ??= y;                  ts5.0, ts5.8
        (a) => a                  ts2.0 and later
        async arrow, as,          ts3.0 and later
        satisfies

    The negative control moves the conditional back to the front and
    checks that ``x = 5;`` fails again.
    """

    VERSIONS = ("ts1.0", "ts2.0", "ts3.0", "ts4.0", "ts5.0", "ts5.8")
    ASSIGNMENTS = ("x = 5;", "a.b = c;", "a[i] += 1;", "x = y = z;")
    TS3_PLUS = ("ts3.0", "ts4.0", "ts5.0", "ts5.8")

    @staticmethod
    def _assignments(ast: ASTNode) -> list[ASTNode]:
        """Every ``assignment_expression`` built by the assignment form."""
        return [
            node
            for node in find_nodes(ast, "assignment_expression")
            if isinstance(node.children[0], ASTNode)
            and node.children[0].rule_name == "left_hand_side_expression"
        ]

    def _assert_assignment(self, source: str, version: str) -> None:
        nodes = self._assignments(parse_typescript(source, version))
        assert nodes, f"{version}: {source!r} should parse as an assignment"
        operator = nodes[0].children[1]
        assert isinstance(operator, ASTNode)
        assert operator.rule_name == "assignment_operator"

    def test_assignments_parse_under_every_version(self) -> None:
        for version in self.VERSIONS:
            for source in self.ASSIGNMENTS:
                self._assert_assignment(source, version)

    def test_logical_assignment_where_supported(self) -> None:
        for version in ("ts5.0", "ts5.8"):
            self._assert_assignment("x ??= y;", version)

    def test_chained_assignment_nests_right(self) -> None:
        for version in self.VERSIONS:
            nodes = self._assignments(parse_typescript("x = y = z;", version))
            assert len(nodes) == 2, version
            assert nodes[1] is nodes[0].children[2], version

    def test_conditional_still_parses(self) -> None:
        for version in self.VERSIONS:
            ast = parse_typescript("a ? b : c;", version)
            assert find_nodes(ast, "conditional_expression"), version
            assert not self._assignments(ast), version

    def test_arrow_functions_parse(self) -> None:
        for version in self.VERSIONS[1:]:
            for source in ("(a) => a;", "a => a;", "x = (a) => a;"):
                ast = parse_typescript(source, version)
                assert find_nodes(ast, "arrow_function"), f"{version}: {source!r}"

    def test_async_arrow_yield_as_satisfies_parse(self) -> None:
        cases = (
            ("async (a) => a;", "async_arrow_function"),
            ("function* g() { yield x; }", "yield_expression"),
            ("x as T;", "ts_as_expression"),
            ("x satisfies T;", "ts_satisfies_expression"),
            ("x = y as T;", "ts_as_expression"),
        )
        for version in self.TS3_PLUS:
            for source, rule in cases:
                ast = parse_typescript(source, version)
                assert find_nodes(ast, rule), f"{version}: {source!r}"

    @staticmethod
    def _conditional_first(grammar: ParserGrammar) -> ParserGrammar:
        """Move ``conditional_expression`` back to the front, as before #22207."""
        rules = []
        for rule in grammar.rules:
            if rule.name == "assignment_expression":
                assert isinstance(rule.body, Alternation)
                choices = list(rule.body.choices)
                conditional = next(
                    c
                    for c in choices
                    if isinstance(c, RuleReference)
                    and c.name == "conditional_expression"
                )
                choices.remove(conditional)
                rule = dataclasses.replace(
                    rule, body=Alternation(choices=[conditional, *choices])
                )
            rules.append(rule)
        return ParserGrammar(version=grammar.version, rules=rules)

    def test_negative_control_conditional_first_fails(self) -> None:
        for version in self.VERSIONS:
            grammar = parse_parser_grammar(
                _resolve_grammar_path(version).read_text(encoding="utf-8")
            )
            legacy = self._conditional_first(grammar)
            with _raises(GrammarParseError):
                GrammarParser(tokenize_typescript("x = 5;", version), legacy).parse()
            # The rebuilt grammar is otherwise intact.
            tokens = tokenize_typescript("a ? b : c;", version)
            ast = GrammarParser(tokens, legacy).parse()
            assert ast.rule_name == "program"


class TestTs58GrammarGaps:
    """ts5.8 forms the grammar used to reject (#21879).

    The parser is an ordered-choice packrat PEG: an alternation commits to
    the first alternative that matches and never comes back when a later
    token fails. Contextual words such as ``keyof``, ``readonly``,
    ``infer``, ``type`` and ``as`` lex as NAME, so a rule that accepts a
    bare NAME matches a prefix of the form that starts with the word.
    ts5.8.grammar, which this package reads at run time, had six gaps of
    that kind or of plain omission::

        rule                  source that did not parse
        --------------------  ----------------------------------
        primary_type          keyof T, readonly T[], infer U
        conditional_type      T extends U ? X : Y
        import/export spec.   { type X }, { type X as Y }
        typed_parameter_list  f(a, b,)
        call_expression       super(1)
        ts_as_expression      x as const, x as unknown as T

    The ``kept`` tests check the forms the new ordering must keep:
    ``{ type }`` and ``{ type as t }`` still import a binding NAMED
    ``type``, a rest parameter still follows a comma, and generic array
    types and unions still parse.

    Slice B1 added five more forms::

        rule                     source that did not parse
        -----------------------  ---------------------------------------
        call / member_expression f<T>(x), new Set<string>()
        type_member              { a: string; b: number }, { a, b }
        union / intersection     type X = | A | B
        property_name, member    { default: 1 }, x.new, { new: number }
        array_type               (typeof X)[number], T["k"], T[K][]

    ``a < b > (c)`` is read as tsc reads it, a call with type argument
    ``b``; ``a < b > c`` and ``a < b && c > (d)`` stay comparisons.
    """

    @staticmethod
    def _parse(source: str) -> ASTNode:
        return parse_typescript(source, "ts5.8")

    @staticmethod
    def _tokens(node: ASTNode) -> str:
        """The values of ``node``'s direct token children, space-joined."""
        return " ".join(c.value for c in node.children if isinstance(c, Token))

    def _all_tokens(self, ast: ASTNode, rule_name: str) -> list[str]:
        return [self._tokens(node) for node in find_nodes(ast, rule_name)]

    @staticmethod
    def _starts_with(ast: ASTNode, rule_name: str, first: str) -> bool:
        """True if some ``rule_name`` node's first child is token ``first``."""
        return any(
            isinstance(node.children[0], Token) and node.children[0].value == first
            for node in find_nodes(ast, rule_name)
        )

    # -- new forms ---------------------------------------------------------

    def test_type_operators(self) -> None:
        ast = self._parse("let k: keyof T;")
        assert self._starts_with(ast, "primary_type", "keyof")
        ast = self._parse("let m: readonly number[];")
        assert self._starts_with(ast, "primary_type", "readonly")

    def test_conditional_type_with_infer(self) -> None:
        ast = self._parse("type A<T> = T extends Array<infer U> ? U : never;")
        assert "extends ? :" in self._all_tokens(ast, "conditional_type")
        assert "infer U" in self._all_tokens(ast, "primary_type")

    def test_type_only_specifiers(self) -> None:
        ast = self._parse('import { type X, y } from "z";')
        assert self._all_tokens(ast, "import_specifier") == ["type X", "y"]
        ast = self._parse('import { type X as Y } from "z";')
        assert self._all_tokens(ast, "import_specifier") == ["type X as Y"]
        ast = self._parse("export { type X, y };")
        assert self._all_tokens(ast, "export_specifier") == ["type X", "y"]

    def test_trailing_comma_in_typed_parameters(self) -> None:
        ast = self._parse("function f(a: number, b: string,) {}")
        lists = find_nodes(ast, "typed_parameter_list")
        assert len(lists) == 1
        assert len(find_nodes(lists[0], "typed_parameter")) == 2
        last = lists[0].children[-1]
        assert isinstance(last, Token)
        assert last.value == ","

    def test_super_call(self) -> None:
        ast = self._parse("class A extends B { constructor() { super(1); } }")
        assert self._starts_with(ast, "call_expression", "super")

    def test_as_const_and_chain(self) -> None:
        ast = self._parse("const a = [1, 2] as const;")
        assert self._all_tokens(ast, "ts_as_expression") == ["as const"]
        ast = self._parse("const a = b as unknown as C;")
        nodes = find_nodes(ast, "ts_as_expression")
        assert len(nodes) == 1
        assert self._tokens(nodes[0]) == "as as"
        types = [
            c
            for c in nodes[0].children
            if isinstance(c, ASTNode) and c.rule_name == "type_expression"
        ]
        assert len(types) == 2

    # -- new forms, slice B1 ----------------------------------------------

    @staticmethod
    def _child_rules(node: ASTNode) -> list[str]:
        """The rule names of ``node``'s direct child nodes, in order."""
        return [c.rule_name for c in node.children if isinstance(c, ASTNode)]

    def _reserved_words(self, source: str) -> list[str]:
        return self._all_tokens(self._parse(source), "reserved_word")

    def test_type_arguments_on_new(self) -> None:
        ast = self._parse("new Set<string>();")
        news = [
            node
            for node in find_nodes(ast, "member_expression")
            if self._starts_with(node, "member_expression", "new")
        ]
        assert any("type_arguments" in self._child_rules(n) for n in news)
        ast = self._parse("new Map<number, number>();")
        assert len(find_nodes(ast, "type_arguments")) == 1
        assert self._all_tokens(ast, "type_argument_list") == [","]

    def test_type_arguments_on_call(self) -> None:
        calls = find_nodes(self._parse("f<T>(x);"), "call_expression")
        assert len(calls) == 1
        rules = self._child_rules(calls[0])
        assert rules[-2:] == ["type_arguments", "arguments"]

    def test_ambiguous_call_reads_as_tsc_does(self) -> None:
        ast = self._parse("a < b > (c);")
        calls = find_nodes(ast, "call_expression")
        assert len(calls) == 1
        assert "type_arguments" in self._child_rules(calls[0])
        assert "< >" not in self._all_tokens(ast, "relational_expression")

    def test_type_member_separators(self) -> None:
        ast = self._parse("let t: { a: string; b: number };")
        assert self._all_tokens(ast, "type_member") == [";", ""]
        ast = self._parse("let u: { a: string, b: number };")
        assert self._all_tokens(ast, "type_member") == [",", ""]

    def test_leading_union_and_intersection_operator(self) -> None:
        ast = self._parse("type X = | A | B;")
        assert "| |" in self._all_tokens(ast, "union_type")
        ast = self._parse("type Y = & A & B;")
        assert "& &" in self._all_tokens(ast, "intersection_type")

    def test_reserved_word_property_names(self) -> None:
        assert self._reserved_words("let o = { default: false, new: 1 };") == [
            "default",
            "new",
        ]
        assert self._reserved_words("x.default; y.new;") == ["default", "new"]
        assert self._reserved_words(
            "interface I { default: string; delete(): void }"
        ) == ["default", "delete"]
        ast = self._parse("let t: { new: number };")
        assert self._all_tokens(ast, "reserved_word") == ["new"]
        assert not find_nodes(ast, "construct_signature")

    def test_indexed_access_types(self) -> None:
        ast = self._parse("type A = (typeof X)[number];")
        indexed = [
            n
            for n in find_nodes(ast, "array_type")
            if "type_expression" in self._child_rules(n)
        ]
        assert len(indexed) == 1
        assert self._tokens(indexed[0]) == "[ ]"
        ast = self._parse('type B = T["k"];')
        assert len(find_nodes(ast, "literal_type")) == 1
        ast = self._parse("type C = T[K][];")
        assert "[ ] [ ]" in self._all_tokens(ast, "array_type")

    def test_mapped_type_member_separator(self) -> None:
        ast = self._parse("type M = { [K in T]: X; };")
        mapped = find_nodes(ast, "mapped_type")
        assert len(mapped) == 1
        assert self._tokens(mapped[0]).endswith("; }")
        assert not find_nodes(ast, "object_type")

    # -- kept forms --------------------------------------------------------

    def test_kept_binding_named_type(self) -> None:
        ast = self._parse('import { type } from "z";')
        assert self._all_tokens(ast, "import_specifier") == ["type"]
        ast = self._parse('import { type as t } from "z";')
        assert self._all_tokens(ast, "import_specifier") == ["type as t"]

    def test_kept_rest_parameter_after_comma(self) -> None:
        ast = self._parse("function f(a, ...r) {}")
        assert len(find_nodes(ast, "rest_typed_parameter")) == 1

    def test_kept_generic_array_and_union_types(self) -> None:
        ast = self._parse("let z: Foo<Bar>[];")
        names = []
        for ref in find_nodes(ast, "type_reference"):
            first = ref.children[0]
            assert isinstance(first, Token)
            names.append(first.value)
        assert names == ["Foo", "Bar"]
        assert len(find_nodes(ast, "type_arguments")) == 1
        ast = self._parse("let u: A | B | C;")
        assert "| |" in self._all_tokens(ast, "union_type")

    def test_kept_comparisons(self) -> None:
        ast = self._parse("a < b > c;")
        assert not find_nodes(ast, "type_arguments")
        assert not find_nodes(ast, "call_expression")
        assert "< >" in self._all_tokens(ast, "relational_expression")
        ast = self._parse("a < b && c > (d);")
        assert not find_nodes(ast, "type_arguments")

    def test_kept_nested_generic_calls(self) -> None:
        ast = self._parse("f<Array<number> >(x);")
        assert len(find_nodes(ast, "type_arguments")) == 2
        ast = self._parse("f<Map<string, Set<Array<T> > > >(x);")
        assert len(find_nodes(ast, "type_arguments")) == 4
        assert len(find_nodes(ast, "call_expression")) == 1

    def test_kept_flat_comparison_lists(self) -> None:
        """Flat lists of comparisons parse at any practical length.

        Each ``a < b`` could start a type argument list, and without the
        grammar's fast-fail check each later one nested inside the one
        before, so 32 items hit Python's recursion limit. ``n`` items must
        give ``n`` comparisons and no type arguments; a chain of ``n``
        names joined by ``<`` must give one comparison with ``n - 1``
        operators.
        """
        for n in (50, 200):
            for source in (
                "f(" + ", ".join(["a < b"] * n) + ");",
                "x = [" + ", ".join(f"i < {k}" for k in range(n)) + "];",
            ):
                ast = self._parse(source)
                assert not find_nodes(ast, "type_arguments")
                comparisons = self._all_tokens(ast, "relational_expression")
                assert comparisons.count("<") == n
            ast = self._parse("x = " + " < ".join(["a"] * n) + ";")
            assert not find_nodes(ast, "type_arguments")
            comparisons = self._all_tokens(ast, "relational_expression")
            assert " ".join(["<"] * (n - 1)) in comparisons

    def test_kept_shift_closers(self) -> None:
        """``>>`` and ``>>>`` never close a type argument list in a call.

        The grammar's type argument scan reads every ``>`` through
        ``type_scan_close = !RIGHT_SHIFT !UNSIGNED_RIGHT_SHIFT GREATER_THAN``
        so that the Rust port, which splits a ``>>`` in place when it asks
        for ``>``, never splits one inside the scan (each split swept its
        memo table, so a long list of ``a < b >> c`` went quadratic and
        nested ``f<a<b>>(`` exponential). This engine never splits, so the
        lookaheads change nothing here, and these trees must stay as they
        were: ``f<A<B>>(x)`` is comparisons, a shift list has one ``<`` and
        one shift per item, and ``f<a<b>>(`` nested twelve times has no
        type arguments.
        """
        for source in ("f<A<B>>(x);", "f<A<B<C>>>(x);", "new A<B<C>>(x);"):
            ast = self._parse(source)
            assert not find_nodes(ast, "type_arguments"), source
            assert not find_nodes(ast, "arguments"), source
        ast = self._parse("f<A<B> >(x);")
        assert len(find_nodes(ast, "type_arguments")) == 2
        assert len(find_nodes(ast, "call_expression")) == 1
        n = 200
        for op in (">>", ">>>"):
            for source in (
                "f(" + ", ".join([f"a < b {op} c"] * n) + ");",
                "f(" + ", ".join([f"a < (b {op} c)"] * n) + ");",
                "x = [" + ", ".join([f"a < b {op} (c)"] * n) + "];",
            ):
                ast = self._parse(source)
                assert not find_nodes(ast, "type_arguments")
                comparisons = self._all_tokens(ast, "relational_expression")
                assert comparisons.count("<") == n
                shifts = self._all_tokens(ast, "shift_expression")
                assert shifts.count(op) == n
        source = "f<a<b>>(" * 12 + "x" + ")" * 12 + ";"
        ast = self._parse(source)
        assert not find_nodes(ast, "type_arguments")
        assert self._all_tokens(ast, "shift_expression").count(">>") == 12
        assert self._all_tokens(ast, "relational_expression").count("< <") == 12

    def test_kept_mapped_type(self) -> None:
        ast = self._parse("type M = { [K in T]: X };")
        assert len(find_nodes(ast, "mapped_type")) == 1
        assert not find_nodes(ast, "object_type")

    def test_kept_string_property_name(self) -> None:
        ast = self._parse('x = { "default": 1 };')
        assert not find_nodes(ast, "reserved_word")
        names = find_nodes(ast, "property_name")
        assert len(names) == 1
        assert _type_name(names[0].children[0]) == "STRING"

    def test_still_rejects(self) -> None:
        for source in ("let t: { a: string b: number };", 'x."new";'):
            with _raises(GrammarParseError):
                self._parse(source)


def _type_name(token: Token) -> str:
    """Return a token's type name, whether it is a string or a ``TokenType``."""
    return token.type if isinstance(token.type, str) else token.type.name


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    """Assert that the block raises ``exc_type`` (optionally matching ``match``)."""
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all typescript_parser tests into a deterministic Suite."""
    suite = Suite()
    for attr_name, obj in list(globals().items()):
        if attr_name.startswith("Test") and isinstance(obj, type):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, method_name: str = name) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{obj.__name__}.{name}", _wrap(_call))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
