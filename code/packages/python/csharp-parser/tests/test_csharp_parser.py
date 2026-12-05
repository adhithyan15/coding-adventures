"""Tests for the C# parser package."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    run_main,
)
from lang_parser import ASTNode

from csharp_parser import create_csharp_parser, parse_csharp


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    """Assert that the enclosed block raises ``exc_type`` (matching ``match``)."""
    try:
        yield
    except exc_type as exc:
        if match is not None and re.search(match, str(exc)) is None:
            raise AssertionError(
                f"exception {str(exc)!r} did not match {match!r}"
            ) from exc
        return
    raise AssertionError(f"expected {exc_type} to be raised")


def assert_parses_compilation_unit(
    source: str, version: str | None = None
) -> ASTNode:
    """Parse C# source and assert the grammar returns a compilation unit."""
    ast = parse_csharp(source, version)
    assert ast.rule_name == "compilation_unit"
    return ast


class TestClassDeclaration:
    def test_simple_class(self) -> None:
        assert_parses_compilation_unit("class Hello {}")

    def test_public_class(self) -> None:
        assert_parses_compilation_unit("public class Main {}")

    def test_namespace_declaration(self) -> None:
        assert_parses_compilation_unit("namespace MyApp { public class Greeter {} }")

    def test_method_in_class(self) -> None:
        assert_parses_compilation_unit("class Program { void Main() {} }")


class TestCreateCSharpParser:
    def test_creates_parser_with_parse_method(self) -> None:
        parser = create_csharp_parser("public class Foo {}")
        assert hasattr(parser, "parse")

    def test_factory_produces_same_result_as_parse_csharp(self) -> None:
        source = "public class Foo {}"
        ast_direct = parse_csharp(source)
        ast_factory = create_csharp_parser(source).parse()

        assert ast_direct.rule_name == ast_factory.rule_name
        assert len(ast_direct.children) == len(ast_factory.children)

    def test_factory_with_version(self) -> None:
        ast = create_csharp_parser("public class Foo {}", "8.0").parse()
        assert ast.rule_name == "compilation_unit"


_VERSIONED_DECLARATION_CASES: tuple[tuple[str, str], ...] = (
    ("1.0", "public class Foo {}"),
    ("2.0", "public class Foo {}"),
    ("3.0", "public class Foo {}"),
    ("4.0", "public class Foo {}"),
    ("5.0", "public class Foo {}"),
    ("6.0", "public class Foo {}"),
    ("7.0", "public class Foo {}"),
    ("8.0", "public class Foo {}"),
    ("9.0", "public class Foo {}"),
    ("10.0", "public class Foo {}"),
    ("11.0", "public class Foo {}"),
    ("12.0", "public class Foo {}"),
)

_TOP_LEVEL_STATEMENT_VERSIONS: tuple[str, ...] = ("9.0", "10.0", "11.0", "12.0", "")


def check_versioned_class_declaration(version: str, source: str) -> None:
    """Assert that a class declaration parses under ``version``."""
    assert_parses_compilation_unit(source, version)


def check_top_level_statements_supported_in_csharp_9_and_later(version: str) -> None:
    """Assert that top-level statements parse under C# 9.0+."""
    assert_parses_compilation_unit("int x = 1;", version)


def test_no_version_uses_default_grammar() -> None:
    assert_parses_compilation_unit("public class Foo {}")


def test_empty_string_uses_default_grammar() -> None:
    assert_parses_compilation_unit("public class Foo {}", "")


def test_unknown_version_raises_value_error() -> None:
    with _raises(ValueError, match="Unknown C# version"):
        parse_csharp("public class Foo {}", "99.0")


def test_version_propagates_to_factory() -> None:
    ast = create_csharp_parser("public class Foo {}", "8.0").parse()
    assert ast.rule_name == "compilation_unit"


def _wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a zero-argument test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Register every C# parser test in deterministic order."""
    suite = Suite()
    for test_cls in (TestClassDeclaration, TestCreateCSharpParser):
        for name in sorted(dir(test_cls)):
            if not name.startswith("test_"):
                continue
            method_obj = getattr(test_cls, name)
            if callable(method_obj):

                def _call(
                    cls: type[Any] = test_cls, method_name: str = name
                ) -> None:
                    getattr(cls(), method_name)()

                suite.add(f"{test_cls.__name__}/{name}", _wrap_test(_call))

    for version, source in _VERSIONED_DECLARATION_CASES:

        def _call_ver(v: str = version, s: str = source) -> None:
            check_versioned_class_declaration(v, s)

        suite.add(
            f"test_versioned_class_declarations/{version}",
            _wrap_test(_call_ver),
        )

    for version in _TOP_LEVEL_STATEMENT_VERSIONS:

        def _call_top(v: str = version) -> None:
            check_top_level_statements_supported_in_csharp_9_and_later(v)

        label = version if version else "default"
        suite.add(
            f"test_top_level_statements_supported_in_csharp_9_and_later/{label}",
            _wrap_test(_call_top),
        )

    for fn in (
        test_no_version_uses_default_grammar,
        test_empty_string_uses_default_grammar,
        test_unknown_version_raises_value_error,
        test_version_propagates_to_factory,
    ):
        suite.add(fn.__name__, _wrap_test(fn))

    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
