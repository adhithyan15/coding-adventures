"""F12 phase 2 differential test over every grammar under ``code/grammars``.
=========================================================================

F12 phase 2 taught ``GrammarParser`` to pull tokens from a lexer as it goes
(``GrammarParser.with_lexer``) and to re-read them by the grammar's
``relex:`` rules. A grammar WITHOUT a ``relex:`` section must not notice.
This suite proves it against a *frozen* copy of the pre-T2 parser
(``_legacy_grammar_parser.py``), over every ``.tokens``/``.grammar`` pair
the Python grammar tools can read:

1. **The list path is byte-identical.** ``GrammarParser(tokens, grammar)``
   gives exactly the oracle's result: the same tree (every rule name,
   position, and token with its type, the type's own type, value, line,
   column and flags), or the same error (type, message and token).
2. **The lazy path is byte-identical.** ``GrammarParser.with_lexer`` over a
   fresh ``GrammarLexer`` gives the oracle's result over that lexer's
   ``tokenize()`` output, wherever ``tokenize()`` succeeds and the lexer
   supports the one-token-at-a-time API (standard mode).
3. **Text that does not lex never parses.** Where ``tokenize()`` raises,
   the lazy parse fails too: it may only succeed if it never needs the bad
   text, which a parse to EOF always does.

Inputs per pair, all deterministic:

- the pair's own ``.grammar`` and ``.tokens`` text, as foreign input the
  grammar mostly rejects somewhere in the middle;
- the string values of ``<base>-*.json`` corpus files next to it;
- files from the language's ``corpus/`` tree;
- string literals from the tests of the Python ``<lang>-parser`` package;
- a few generic snippets;
- prefixes (a third, two thirds) of all of those, so errors land at many
  positions.

Cost control: inputs are cut to 600 characters and capped per pair (the
Python parser is a tree-walking interpreter). ``PARSER_F12_FULL_DIFF=1``
raises the caps. The test prints what it compared.
"""

from __future__ import annotations

import ast
import hashlib
import json
import os
import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any

import _legacy_grammar_parser as legacy
from grammar_tools import (
    ParserGrammar,
    TokenGrammar,
    parse_parser_grammar,
    parse_token_grammar,
)
from lexer import GrammarLexer, Token

from lang_parser.grammar_parser import GrammarParser

GRAMMARS_DIR = Path(__file__).resolve().parents[4] / "grammars"
PYTHON_PACKAGES_DIR = Path(__file__).resolve().parents[2]

GENERIC_SAMPLES = [
    "x = 1 + 2\n",
    'if (a) { b = "c" } // d\n',
    "def f(x):\n    return x * 2\n",
    "a / b / c; x = /re/.test(y) ? 1 : 2;\n",
    "SELECT name FROM t WHERE id = 3;\n",
    '{"k": [1, 2.5, true, null]}\n',
    "(define (sq x) (* x x))\n",
    "",
]


def _full() -> bool:
    return os.environ.get("PARSER_F12_FULL_DIFF", "") not in ("", "0")


# ---------------------------------------------------------------------------
# Outcomes
# ---------------------------------------------------------------------------
#
# A parse is rendered as a hash of its whole tree (iteratively, so a deep
# tree cannot hit the recursion limit here), or as its error. The rendering
# reads only attributes the legacy and live ASTNode share, so the two
# classes compare by content.


def _token_fp(token: Token | None) -> str:
    if token is None:
        return "None"
    return repr(
        (
            type(token.type).__name__,
            token.type,
            token.value,
            token.line,
            token.column,
            token.flags,
        )
    )


def outcome(run: Callable[[], Any]) -> str:
    try:
        root = run()
    except RecursionError:
        return "RecursionError"
    except Exception as exc:  # noqa: BLE001 - the outcome IS the error
        return (
            f"ERR {type(exc).__name__}: {exc} "
            f"tok={_token_fp(getattr(exc, 'token', None))}"
        )
    h = hashlib.sha256()
    nodes = tokens = 0
    stack: list[Any] = [root]
    while stack:
        item = stack.pop()
        if isinstance(item, Token):
            tokens += 1
            h.update(b"T" + _token_fp(item).encode())
            continue
        nodes += 1
        h.update(
            repr(
                (
                    "N",
                    item.rule_name,
                    len(item.children),
                    item.start_line,
                    item.start_column,
                    item.end_line,
                    item.end_column,
                )
            ).encode()
        )
        stack.extend(reversed(item.children))
    return f"ok nodes={nodes} tokens={tokens} {h.hexdigest()}"


# ---------------------------------------------------------------------------
# Inputs
# ---------------------------------------------------------------------------


def _json_strings(text: str, limit: int) -> list[str]:
    try:
        value = json.loads(text)
    except ValueError:
        return []
    out: list[str] = []
    stack = [value]
    while stack and len(out) < limit:
        v = stack.pop()
        if isinstance(v, str):
            if len(v) >= 3:
                out.append(v)
        elif isinstance(v, list):
            stack.extend(reversed(v))
        elif isinstance(v, dict):
            stack.extend(v[k] for k in sorted(v, reverse=True))
    return out


def _test_strings(lang: str, limit: int) -> list[str]:
    tests_dir = PYTHON_PACKAGES_DIR / f"{lang}-parser" / "tests"
    seen: set[str] = set()
    for path in sorted(tests_dir.glob("*.py")):
        try:
            tree = ast.parse(path.read_text(encoding="utf-8"))
        except (OSError, SyntaxError, UnicodeDecodeError, ValueError):
            continue
        for node in ast.walk(tree):
            if (
                isinstance(node, ast.Constant)
                and isinstance(node.value, str)
                and 2 <= len(node.value) <= 400
            ):
                seen.add(node.value)
    return sorted(seen)[:limit]


def inputs_for(grammar_path: Path) -> list[str]:
    full = _full()
    cut = 1500 if full else 600
    base = grammar_path.stem
    folder = grammar_path.parent
    sources: list[str] = []
    for ext in (".grammar", ".tokens"):
        sources.append(folder.joinpath(base + ext).read_text(encoding="utf-8")[:cut])
    for path in sorted(folder.glob(f"{base}-*.json"))[: 8 if full else 3]:
        sources.extend(
            _json_strings(path.read_text(encoding="utf-8"), 10 if full else 4)
        )
    corpus = sorted(p for p in folder.glob("corpus/**/*") if p.is_file())
    for path in corpus[: 40 if full else 10]:
        try:
            sources.append(path.read_text(encoding="utf-8")[:cut])
        except (OSError, UnicodeDecodeError):
            continue
    sources.extend(_test_strings(folder.name, 40 if full else 12))
    sources.extend(GENERIC_SAMPLES)
    for s in list(sources):
        if len(s) > 8:
            sources.append(s[: len(s) // 3])
            sources.append(s[: 2 * len(s) // 3])
    return [s[:cut] for s in sources]


# ---------------------------------------------------------------------------
# The test
# ---------------------------------------------------------------------------


def _compare_one(
    rel: str,
    src: str,
    token_grammar: TokenGrammar,
    grammar: ParserGrammar,
    standard: bool,
    counts: dict[str, int],
    failures: list[str],
) -> None:
    """Points 1-3 of the module docstring, for one input."""

    def lazy_parse() -> object:
        return GrammarParser.with_lexer(
            GrammarLexer(src, token_grammar), grammar
        ).parse()

    counts["inputs"] += 1
    try:
        tokens = GrammarLexer(src, token_grammar).tokenize()
    except Exception:  # noqa: BLE001 - point 3
        counts["lex_failures"] += 1
        if standard:
            if outcome(lazy_parse).startswith("ok"):
                failures.append(
                    f"{rel}: tokenize() fails, the lazy parse succeeds: {src!r}"
                )
            else:
                counts["lazy_on_lex_failure_refused"] += 1
        return

    want = outcome(lambda: legacy.GrammarParser(list(tokens), grammar).parse())
    got = outcome(lambda: GrammarParser(list(tokens), grammar).parse())
    counts["list_compared"] += 1
    counts["accepted"] += want.startswith("ok")
    if got != want:
        failures.append(f"{rel} list path:\n  new    {got}\n  oracle {want}\n  {src!r}")
    if not standard:
        return
    lazy = outcome(lazy_parse)
    if "RecursionError" in (lazy, want):
        # The lazy parse adds the lexer's frames at its deepest point, so it
        # may reach the limit a little sooner; nothing else may differ.
        counts["recursion_limit"] += 1
        if lazy != "RecursionError":
            failures.append(f"{rel}: only the oracle hit the recursion limit: {src!r}")
        return
    counts["lazy_compared"] += 1
    if lazy != want:
        failures.append(
            f"{rel} lazy path:\n  lazy   {lazy}\n  oracle {want}\n  {src!r}"
        )


def test_no_relex_section_parses_exactly_like_the_frozen_oracle() -> None:
    pairs = sorted(
        p
        for p in GRAMMARS_DIR.glob("**/*.grammar")
        if p.with_suffix(".tokens").is_file()
    )
    assert pairs, f"no .grammar/.tokens pairs under {GRAMMARS_DIR}"
    counts = {
        "pairs": len(pairs),
        "skipped": 0,
        "with_relex": 0,
        "inputs": 0,
        "list_compared": 0,
        "lazy_compared": 0,
        "accepted": 0,
        "lex_failures": 0,
        "lazy_on_lex_failure_refused": 0,
        "whole_stream_lexers": 0,
        "recursion_limit": 0,
    }
    skipped: list[str] = []
    failures: list[str] = []

    for path in pairs:
        rel = path.relative_to(GRAMMARS_DIR).as_posix()
        try:
            token_grammar = parse_token_grammar(
                path.with_suffix(".tokens").read_text(encoding="utf-8")
            )
            grammar = parse_parser_grammar(path.read_text(encoding="utf-8"))
            GrammarLexer("", token_grammar)
        except Exception as exc:  # noqa: BLE001 - unreadable here, as Go skips
            counts["skipped"] += 1
            skipped.append(f"{rel}: {type(exc).__name__}")
            continue
        if grammar.relex:
            counts["with_relex"] += 1  # this test is about grammars without
            continue
        standard = token_grammar.mode not in ("indentation", "layout")
        counts["whole_stream_lexers"] += not standard

        for src in inputs_for(path):
            _compare_one(rel, src, token_grammar, grammar, standard, counts, failures)

    summary = ", ".join(f"{k}={v}" for k, v in counts.items())
    print(f"# F12 T2 parser differential: {summary}", file=sys.stderr)
    for why in skipped:
        print(f"# skipped {why}", file=sys.stderr)
    assert not failures, "\n".join(failures[:10]) + (
        f"\n... {len(failures)} failures in all" if len(failures) > 10 else ""
    )
    # Fail loudly if the grammar tree went missing or stopped parsing,
    # rather than passing on nothing.
    assert counts["lazy_compared"] >= 3000, summary
    assert counts["accepted"] >= 300, summary
