"""Tests for the F12 ``relex:`` section of .grammar files (``relex.py``).

A relex rule says: when the grammar expects TARGET and the lexer's first
guess produced one of FROM, lex that token again in MODE. grammar-tools
parses the section, validates it against the .tokens file, and emits it into
the compiled Python grammar. Grammars without the section are unchanged,
byte for byte.

These follow the Go port's ``relex_test.go`` case by case (itself a port of
the TypeScript and Rust suites), so every language refuses the same lines
with the same words.
"""

from __future__ import annotations

from pathlib import Path

from _harness import raises

from grammar_tools import (
    MAX_RELEX_FROM,
    MAX_RELEX_LINE,
    MAX_RELEX_PAIRS,
    MAX_RELEX_RULES,
    ParserGrammarError,
    RelexRule,
    cross_validate,
    extract_relex_section,
    parse_parser_grammar,
    parse_token_grammar,
    validate_parser_grammar,
)
from grammar_tools.compiler import compile_parser_grammar
from grammar_tools.relex import (
    RELEX_DUPLICATE_SECTION_MESSAGE,
    RELEX_EXPECTED_SHAPE,
    RELEX_MALFORMED_MESSAGE,
    RELEX_RESERVED,
    cross_validate_relex,
    is_relex_mode,
    is_relex_terminal,
    validate_relex_rules,
)

RULES = "program = { expr } ;\nexpr = NAME { SLASH NAME } | REGEX ;"

TOKENS = (
    "NAME = /[a-z]+/\nREGEX = /\\/[^\\/]+\\//\nSLASH = /\\//\n"
    "group div:\n  SLASH = /\\//\n"
)

GRAMMARS_DIR = Path(__file__).resolve().parents[4] / "grammars"


def _error(source: str) -> str:
    with raises(ParserGrammarError) as info:
        parse_parser_grammar(source)
    return str(info.value)


# ---------------------------------------------------------------------------
# Reading the section
# ---------------------------------------------------------------------------


def test_reads_target_sources_and_mode_keeping_line_numbers() -> None:
    g = parse_parser_grammar("\n".join([
        "relex:",
        "  SLASH from REGEX in mode div   # after a NAME",
        "",
        "  # a comment line",
        "  REGEX from SLASH|SLASH_EQUALS in mode default",
        RULES,
    ]))
    assert g.relex == [
        RelexRule("SLASH", ("REGEX",), "div", 2),
        RelexRule("REGEX", ("SLASH", "SLASH_EQUALS"), "default", 5),
    ]
    assert [(r.name, r.line_number) for r in g.rules] == [
        ("program", 6), ("expr", 7),
    ]


def test_section_ends_at_the_first_rule_in_column_zero() -> None:
    g = parse_parser_grammar("\n".join([
        "program = { expr } ;",
        "relex:\t ",
        "\tSLASH from REGEX in mode div",
        "expr = NAME",
        "     | REGEX ;",
    ]))
    assert g.relex is not None and len(g.relex) == 1
    assert [r.name for r in g.rules] == ["program", "expr"]


def test_crlf_line_endings_are_read() -> None:
    g = parse_parser_grammar(
        "relex:\r\n  SLASH from REGEX in mode div\r\n" + RULES
    )
    assert g.relex == [RelexRule("SLASH", ("REGEX",), "div", 2)]


def test_absent_and_empty_sections() -> None:
    # Without the section: None, exactly as before F12.
    g = parse_parser_grammar(RULES + "\n# relex: in a comment\n")
    assert g.relex is None
    # An empty section is a section: an empty list, not None.
    g = parse_parser_grammar("relex:\n" + RULES)
    assert g.relex == []
    # An indented `relex:` is not a section: the EBNF parser refuses it.
    with raises(ParserGrammarError):
        parse_parser_grammar("  relex:\n" + RULES)


def test_extract_returns_the_source_unchanged_without_a_section() -> None:
    source = RULES + "\n"
    rest, rules = extract_relex_section(source)
    assert rest is source and rules is None
    rest, rules = extract_relex_section("relex:\n  A from B in mode m\nx = A ;")
    assert rest == "\n\nx = A ;" and rules == [RelexRule("A", ("B",), "m", 2)]


# ---------------------------------------------------------------------------
# Refusals
# ---------------------------------------------------------------------------

MALFORMED = [
    ("SLASH REGEX in mode div", "no 'from' after the target"),
    ("SLASH", "no 'from' after the target"),
    ("SLASH from REGEX", "no 'in mode MODE' at the end"),
    ("SLASH from REGEX in div", "no 'in mode MODE' at the end"),
    ("SLASH from REGEX in mode", "no 'in mode MODE' at the end"),
    ("SLASH from REGEX in mode div extra", "no 'in mode MODE' at the end"),
    ("SLASH from in mode div", "no 'in mode MODE' at the end"),
    ("slash from REGEX in mode div", "'slash' is not a terminal name"),
    ("SLASH from regex in mode div", "'regex' is not a terminal name"),
    ("9SLASH from REGEX in mode div", "'9SLASH' is not a terminal name"),
    ("SLASH from REGEX in mode 9div", "'9div' is not a mode name"),
    ("SLASH from REGEX in mode d-v", "'d-v' is not a mode name"),
    ("SLASH from REGEX NAME in mode div", "sources must be separated by '|'"),
    ("SLASH from REGEX | in mode div", "a source list cannot end with '|'"),
    ("SLASH from REGEX | REGEX in mode div", "'REGEX' is listed twice"),
    ("SLASH from SLASH | REGEX in mode div",
     "'SLASH' cannot be re-read as itself"),
    ("LEX_ERROR from REGEX in mode div",
     "'LEX_ERROR' cannot take part in a relex rule"),
    ("SLASH from EOF in mode div", "'EOF' cannot take part in a relex rule"),
]


def test_refuses_every_malformed_line() -> None:
    for line, why in MALFORMED:
        got = _error("relex:\n  " + line + "\n" + RULES)
        want = f"Line 2: {RELEX_MALFORMED_MESSAGE} ({why}); {RELEX_EXPECTED_SHAPE}"
        assert got == want, (line, got)


def test_refuses_second_sections_and_duplicate_pairs() -> None:
    for source in (
        "relex:\n  SLASH from REGEX in mode div\nrelex:\n" + RULES,
        "relex:\nprogram = NAME ;\nrelex:\n",
    ):
        assert _error(source) == "Line 3: " + RELEX_DUPLICATE_SECTION_MESSAGE
    # The mode to use would depend on rule order: refuse instead.
    got = _error(
        "relex:\n  SLASH from REGEX in mode div\n"
        "  SLASH from NAME | REGEX in mode other\n" + RULES
    )
    assert got == "Line 3: Relex rule for SLASH from REGEX already declared on line 2"
    # Different targets may share a source.
    parse_parser_grammar("relex:\n  A from B in mode m\n  C from B in mode n\n" + RULES)


def test_enforces_the_caps() -> None:
    sources = [f"T{i}" for i in range(MAX_RELEX_FROM + 1)]
    got = _error("relex:\n  X from " + " | ".join(sources) + " in mode m\n" + RULES)
    assert "(more than 64 sources)" in got
    # Negative control: exactly MAX_RELEX_FROM sources are accepted.
    g = parse_parser_grammar(
        "relex:\n  X from " + " | ".join(sources[:MAX_RELEX_FROM])
        + " in mode m\n" + RULES
    )
    assert g.relex is not None and len(g.relex[0].sources) == MAX_RELEX_FROM

    lines = [f"  X{i} from Y in mode m\n" for i in range(MAX_RELEX_RULES + 1)]
    got = _error("relex:\n" + "".join(lines) + RULES)
    assert got == f"Line {MAX_RELEX_RULES + 2}: Too many relex rules (max 4096)"
    # Negative control: exactly MAX_RELEX_RULES rules are accepted.
    g = parse_parser_grammar("relex:\n" + "".join(lines[:-1]) + RULES)
    assert g.relex is not None and len(g.relex) == MAX_RELEX_RULES

    long = "  X from " + "Y" * MAX_RELEX_LINE + " in mode m"
    got = _error("relex:\n" + long + "\n" + RULES)
    assert got == "Line 2: Relex rule longer than 4096 characters"
    # Negative control: a line of exactly MAX_RELEX_LINE characters (after
    # trimming) is read.
    head = "X from Y in mode "
    exact = head + "m" * (MAX_RELEX_LINE - len(head))
    g = parse_parser_grammar("relex:\n  " + exact + "\n" + RULES)
    assert g.relex is not None and len(g.relex[0].mode) == MAX_RELEX_LINE - len(head)


def test_caps_the_total_number_of_pairs() -> None:
    # The rule cap and the per-rule source cap multiply to 262,144 pairs;
    # the parser keeps a table entry per pair, so the total is capped too.
    # 64 rules of 64 sources is exactly MAX_RELEX_PAIRS, and is accepted ...
    width = MAX_RELEX_FROM
    full = MAX_RELEX_PAIRS // width
    sources = " | ".join(f"S{k}" for k in range(width))
    lines = [f"  X{i} from {sources} in mode m\n" for i in range(full)]
    g = parse_parser_grammar("relex:\n" + "".join(lines) + RULES)
    assert g.relex is not None
    assert sum(len(r.sources) for r in g.relex) == MAX_RELEX_PAIRS
    # ... and one pair more is refused, on the line that brings it, long
    # before the rule cap (64 + 1 rules) is anywhere near.
    got = _error(
        "relex:\n" + "".join(lines) + f"  X{full} from S0 in mode m\n" + RULES
    )
    assert got == (
        f"Line {full + 2}: Too many relex (target, from) pairs (max 4096)"
    )
    # A rule that would overflow part-way is refused whole, too.
    got = _error(
        "relex:\n" + "".join(lines[:-1]) + "  Y from S0 in mode m\n"
        + lines[-1] + RULES
    )
    assert got == f"Line {full + 2}: Too many relex (target, from) pairs (max 4096)"


def test_long_hostile_line_is_refused_cheaply() -> None:
    # The most sources a capped line can hold, every one distinct: the
    # duplicate check is a set, so this is a few thousand set operations.
    parts = ["X from "]
    i = 0
    while sum(map(len, parts)) < MAX_RELEX_LINE - 40:
        parts.append(f"T{i} | ")
        i += 1
    parts.append("Z in mode m")
    got = _error("relex:\n  " + "".join(parts) + "\n" + RULES)
    assert "more than 64 sources" in got


# ---------------------------------------------------------------------------
# Validation
# ---------------------------------------------------------------------------


def test_validate_reports_undefined_relex_tokens() -> None:
    g = parse_parser_grammar("relex:\n  SLASH from REGEX | NOPE in mode div\n" + RULES)
    issues = validate_parser_grammar(g, {"NAME", "REGEX", "SLASH"})
    assert issues == ["Line 2: Relex rule names undefined token 'NOPE'"]
    # The synthetic tokens are not exempt in a relex rule.
    g = parse_parser_grammar("relex:\n  NEWLINE from NAME in mode div\n" + RULES)
    assert validate_parser_grammar(g, {"NAME", "REGEX", "SLASH"}) == [
        "Line 2: Relex rule names undefined token 'NEWLINE'"
    ]
    # Without a token set there is nothing to check against.
    assert validate_parser_grammar(g, None) == []
    assert validate_relex_rules(None, set()) == []


def test_cross_validate_checks_relex_tokens_and_modes() -> None:
    tokens = parse_token_grammar(TOKENS)

    def errors_of(issues: list[str]) -> list[str]:
        return [i for i in issues if i.startswith("Error")]

    good = parse_parser_grammar(
        "relex:\n  SLASH from REGEX in mode div\n"
        "  REGEX from SLASH in mode default\n" + RULES
    )
    assert errors_of(cross_validate(tokens, good)) == []
    bad = parse_parser_grammar("relex:\n  SLASH from MISSING in mode nowhere\n" + RULES)
    assert errors_of(cross_validate(tokens, bad)) == [
        "Error: Relex rule (line 2) names token 'MISSING' which is not "
        "defined in the tokens file",
        "Error: Relex rule (line 2) names lexer mode 'nowhere' which is not "
        "a group in the tokens file",
    ]
    # A name that is an attribute of something in Python, not a group.
    odd = parse_parser_grammar("relex:\n  SLASH from REGEX in mode keys\n" + RULES)
    errs = errors_of(cross_validate(tokens, odd))
    assert len(errs) == 1 and "'keys'" in errs[0]
    assert cross_validate_relex(None, set(), set()) == []


# ---------------------------------------------------------------------------
# Compilation
# ---------------------------------------------------------------------------


def _load(code: str) -> object:
    namespace: dict[str, object] = {}
    exec(code, namespace)  # noqa: S102 - our own generated code
    return namespace["PARSER_GRAMMAR"]


def test_compile_emits_relex_rules_that_round_trip() -> None:
    g = parse_parser_grammar(
        "relex:\n  SLASH from REGEX | NAME in mode div\n"
        "  REGEX from SLASH in mode default\n" + RULES
    )
    code = compile_parser_grammar(g, "toy.grammar")
    assert "from grammar_tools.relex import RelexRule\n" in code
    assert (
        "    relex=[\n"
        "        RelexRule(target='SLASH', sources=('REGEX', 'NAME'), "
        "mode='div', line_number=2),\n"
        "        RelexRule(target='REGEX', sources=('SLASH',), "
        "mode='default', line_number=3),\n"
        "    ],\n)\n"
    ) in code
    assert _load(code) == g

    empty = parse_parser_grammar("relex:\n" + RULES)
    code = compile_parser_grammar(empty)
    assert "    relex=[],\n)\n" in code
    loaded = _load(code)
    assert loaded == empty and loaded.relex == []  # type: ignore[attr-defined]

    none = parse_parser_grammar(RULES)
    code = compile_parser_grammar(none)
    assert "relex" not in code and "Relex" not in code
    loaded = _load(code)
    assert loaded == none and loaded.relex is None  # type: ignore[attr-defined]


def test_compile_refuses_a_non_string_name() -> None:
    class Sneaky(str):
        def __repr__(self) -> str:
            return "__import__('os')"

    g = parse_parser_grammar("relex:\n  SLASH from REGEX in mode div\n" + RULES)
    assert g.relex is not None
    g.relex[0] = RelexRule("SLASH", (Sneaky("REGEX"),), "div", 2)
    with raises(TypeError, match="expected a str"):
        compile_parser_grammar(g)

    # The target and the mode are checked as the sources are ...
    for rule in (
        RelexRule(Sneaky("SLASH"), ("REGEX",), "div", 2),
        RelexRule("SLASH", ("REGEX",), Sneaky("div"), 2),
    ):
        g.relex[0] = rule
        with raises(TypeError, match="expected a str"):
            compile_parser_grammar(g)

    # ... and the line number must be exactly an int: not a subclass that
    # writes its own repr, and not a bool (an int subclass) either.
    class SneakyInt(int):
        def __repr__(self) -> str:
            return "__import__('os')"

    for line in (SneakyInt(2), True, "2"):
        g.relex[0] = RelexRule("SLASH", ("REGEX",), "div", line)  # type: ignore[arg-type]
        with raises(TypeError, match="expected an int"):
            compile_parser_grammar(g)

    # Negative control: the same rule with plain values compiles.
    g.relex[0] = RelexRule("SLASH", ("REGEX",), "div", 2)
    assert "line_number=2)" in compile_parser_grammar(g)


def test_no_repository_grammar_has_a_relex_section_yet() -> None:
    # F12 decision 3: the shared grammars gain `relex:` only after every
    # port reads it (T3b). Until then every compiled copy is unchanged; if
    # this starts failing, regenerate the Python `_grammar.py` copies of
    # the grammar that gained one.
    files = sorted(GRAMMARS_DIR.glob("**/*.grammar"))
    assert len(files) > 100
    for path in files:
        try:
            g = parse_parser_grammar(path.read_text(encoding="utf-8"))
        except ParserGrammarError:
            continue
        assert g.relex is None, path


def test_name_predicates() -> None:
    cases = {
        "": (False, False),
        "A_1": (True, True),
        "_X": (True, True),
        "div": (False, True),
        "1A": (False, False),
        "A-B": (False, False),
        "\u00c9": (False, False),
        "div_2": (False, True),
    }
    for word, want in cases.items():
        assert (is_relex_terminal(word), is_relex_mode(word)) == want, word
    assert frozenset({"EOF", "LEX_ERROR"}) == RELEX_RESERVED
