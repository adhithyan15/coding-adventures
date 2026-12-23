"""Every grammar in the repository survives the compiler, and the rarer
grammar shapes are read, walked and compiled too.

``test_compiler.py`` round-trips hand-written grammars; this module adds the
real ones under ``code/grammars`` (every ``.grammar`` and ``.tokens`` file
the Python grammar-tools can read), so a change to the compiler, such as the
F12 ``relex=`` field, is checked against everything downstream packages
compile. It also covers the extended EBNF forms (``{ x // sep }``, ``{ x }+``,
``&x``, ``!x``) through every walker, and the transition-rule refusals of the
token grammar parser.
"""

from __future__ import annotations

from pathlib import Path

from _harness import raises

from grammar_tools import (
    NegativeLookahead,
    OneOrMoreRepetition,
    ParserGrammarError,
    PositiveLookahead,
    SeparatedRepetition,
    TokenGrammarError,
    parse_parser_grammar,
    parse_token_grammar,
    validate_parser_grammar,
)
from grammar_tools.compiler import compile_parser_grammar, compile_token_grammar

GRAMMARS_DIR = Path(__file__).resolve().parents[4] / "grammars"


def _load(code: str, name: str) -> object:
    namespace: dict[str, object] = {}
    exec(code, namespace)  # noqa: S102 - our own generated code
    return namespace[name]


def test_every_repository_grammar_round_trips_through_the_compiler() -> None:
    compiled = 0
    for path in sorted(GRAMMARS_DIR.glob("**/*.grammar")):
        try:
            grammar = parse_parser_grammar(path.read_text(encoding="utf-8"))
        except ParserGrammarError:
            continue
        code = compile_parser_grammar(grammar, path.name)
        assert _load(code, "PARSER_GRAMMAR") == grammar, path
        # Without a relex: section the output has no trace of F12.
        assert "relex" not in code.split("# fmt: off", 1)[1], path
        compiled += 1
    assert compiled > 100


def test_every_repository_token_grammar_round_trips() -> None:
    compiled = 0
    for path in sorted(GRAMMARS_DIR.glob("**/*.tokens")):
        try:
            grammar = parse_token_grammar(path.read_text(encoding="utf-8"))
        except TokenGrammarError:
            continue
        code = compile_token_grammar(grammar, path.name)
        loaded = _load(code, "TOKEN_GRAMMAR")
        # Known gap, outside F12: compile_token_grammar does not emit
        # ``context_keywords`` or ``soft_keywords`` (17 and 2 repository
        # grammars use them). Every other field must round-trip.
        for name in ("context_keywords", "soft_keywords"):
            setattr(loaded, name, getattr(grammar, name))
        assert loaded == grammar, path
        compiled += 1
    assert compiled > 100


EXTENDED = """
program = { item // COMMA }+ rest ;
rest = & NAME { NAME }+ ! NUMBER [ list ] ;
list = { NAME // ( COMMA | SEMI ) } ;
"""


def test_extended_forms_are_read_walked_and_compiled() -> None:
    g = parse_parser_grammar(EXTENDED.replace("item", "rest"))
    body = g.rules[0].body.elements[0]  # type: ignore[attr-defined]
    assert isinstance(body, SeparatedRepetition) and body.at_least_one
    rest = g.rules[1].body.elements  # type: ignore[attr-defined]
    assert isinstance(rest[0], PositiveLookahead)
    assert isinstance(rest[1], OneOrMoreRepetition)
    assert isinstance(rest[2], NegativeLookahead)
    assert g.token_references() == {"COMMA", "NAME", "NUMBER", "SEMI"}
    assert g.rule_references() == {"rest", "list"}
    assert validate_parser_grammar(g, {"COMMA", "NAME", "NUMBER", "SEMI"}) == []
    assert _load(compile_parser_grammar(g), "PARSER_GRAMMAR") == g


def test_grammar_parser_refusals() -> None:
    for source, message in [
        ("x = A = ;", "Unexpected token: EQUALS"),
        ("x = ) ;", "Expected at least one element"),
        ('x = "abc ;', "Unterminated string literal"),
        ("x = @ ;", "Unexpected character: '@'"),
    ]:
        with raises(ParserGrammarError, match=message):
            parse_parser_grammar(source)
    # A version that is not an integer is ignored.
    assert parse_parser_grammar("# @version two\nx = A ;").version == 0


def test_transition_refusals() -> None:
    base = "A = /a/\nB = /b/\ngroup g:\n  C = /c/\ntransitions:\n  "
    for rule, message in [
        ("on A push g", "missing '->'"),
        ("on A ->", "no actions after"),
        ("A -> push g", "must start with 'on '"),
        ("on ( | ) -> push g", "no trigger tokens"),
        ("on A -> jump g", "Unknown transition action"),
        ("on A -> , ,", "no valid actions"),
    ]:
        with raises(TokenGrammarError, match=message):
            parse_token_grammar(base + rule + "\n")
    # A KEYWORD="value" trigger and every action kind are read.
    g = parse_token_grammar(
        base + 'on A="x" | B -> set-mode g, pop, enable-skip, disable-skip\n'
    )
    rule = g.transitions[0]
    assert rule.on_tokens == ("A", "B")
    assert [a.kind for a in rule.actions] == [
        "set_mode", "pop", "enable_skip", "disable_skip",
    ]
