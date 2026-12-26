"""F12 differential test over every grammar under ``code/grammars``.
=================================================================

F12 phase 1 moved the standard tokenizer's loop body into a shared step
function and replaced the group-stack list with a persistent stack. Neither
may change what ``tokenize()`` produces. This suite proves it against a
*frozen* copy of the pre-F12 lexer (``_legacy_grammar_lexer.py``), over
every ``.tokens`` file the Python grammar tools can read:

1. **tokenize() is byte-identical.** For every grammar — standard,
   indentation and layout mode alike — and every input, the live
   ``tokenize()`` returns exactly the oracle's tokens (type *and* the type's
   own type, value, line, column, flags), or raises the identical
   LexerError.
2. **Pulling equals tokenizing.** For every standard-mode grammar, pulling
   ``next_token()`` until EOF gives the oracle's tokens or, where the oracle
   raised, its tokens up to the failure, one LEX_ERROR and EOF (see
   ``_f12_support.check_pull_matches_tokenize``).
3. **Restoring reproduces the rest.** Every few inputs, a snapshot is taken
   before every token and random snapshots are restored; the stream from
   each must be the same again.

Inputs per grammar, all deterministic (seeded by the grammar's index):

- a few generic snippets in many languages' shapes;
- samples built from the grammar's own literals and keywords;
- source files from the grammar's own ``corpus/`` tree, and string literals
  from the tests of the Python ``<lang>-lexer`` package of the same name;
- a seeded sample of the corpus and test strings of *other* languages;
- random mutations of all of the above (stray characters, truncation),
  which reach LEX_ERROR and reserved-word paths that valid code never does.

Cost control (the Python lexer slices the remaining source per match, so
inputs are kept short):

- default:                 3 mutations per input (about 20 s)
- ``LEXER_F12_FULL_DIFF=1``: 8 mutations per input and larger samples

The test prints the grammar, input and restore counts it compared.
"""

from __future__ import annotations

import os
import random
import sys
from collections.abc import Callable

from _f12_support import (
    GRAMMARS_DIR,
    check_pull_matches_tokenize,
    check_restores_everywhere,
    check_tokenize_matches_oracle,
    error_signature,
    fingerprints,
    harvest_corpus,
    harvest_test_strings,
    mutate,
    run_oracle,
)
from _legacy_grammar_lexer import GrammarLexer as LegacyGrammarLexer
from grammar_tools import TokenGrammar, parse_token_grammar

from lexer.grammar_lexer import GrammarLexer, LexerContext
from lexer.tokenizer import LexerError, Token

GENERIC_SAMPLES = [
    "x = 1 + 2\n",
    "if (a) { b = \"c\" } // d\n",
    "def f(x):\n    return x * 2\n",
    "fn main() { let s = r#\"a\"#; let c = 'a'; /* c */ // d\n 1.0e3 0xff }\n",
    "`a ${b + `c${d}`} e` /re/g x = 1 / 2; <div a=\"b\">t</div>\n",
    "a / b / c; x = /re/.test(y) ? 1 : 2;\n",
    "SELECT name FROM t WHERE id = 3 AND x <> 'y';\n",
    "{\"k\": [1, 2.5, true, null], \"s\": \"\\u00e9\\n\"}\n",
    "(define (sq x) (* x x)) ; comment\n",
    "10 PRINT \"HI\": GOTO 10\n",
    "\u00e9\u4e2d\U0001f600 \"unterminated",
    "'''abc''' \"\"\"x\"\"\"",
    "'\\" * 30,
    "   \t\r\n\n  ",
    "a\fb\vc\x00d\x7fe\u00a0f\u2028g\ufeffh",
    "",
]

# Names of the grammar directories whose Python lexer package has a
# different name (the rest match ``<dir>-lexer``).
_PACKAGE_ALIASES = {
    "ecmascript": ("javascript", "ecmascript"),
    "typescript": ("typescript", "javascript"),
}


def _full() -> bool:
    return os.environ.get("LEXER_F12_FULL_DIFF", "") not in ("", "0")


def _grammar_files() -> list:
    files = sorted(GRAMMARS_DIR.glob("*/*.tokens"))
    files += sorted(GRAMMARS_DIR.glob("*/*/*.tokens"))
    return files


def _all_definitions(grammar: TokenGrammar) -> list:
    defs = list(grammar.definitions)
    for group in grammar.groups.values():
        defs.extend(group.definitions)
    return defs


def _inputs_for(
    grammar: TokenGrammar,
    lang: str,
    corpus: dict[str, list[str]],
    strings: dict[str, list[str]],
    pool: list[str],
    rng: random.Random,
) -> list[str]:
    """Build this grammar's unmutated inputs (see the module docstring)."""
    full = _full()
    samples = list(GENERIC_SAMPLES)
    literals = [d.pattern for d in _all_definitions(grammar) if not d.is_regex]
    if literals:
        samples.append(" ".join(literals))
        samples.append("\n  ".join(literals))
    for keyword in list(grammar.keywords)[: 80 if full else 30]:
        samples.append(f"{keyword} {keyword.upper()} x{keyword}")
    for word in list(grammar.reserved_keywords)[:4]:
        samples.append(f"a {word} b")
    own: list[str] = list(corpus.get(lang, []))
    for name in _PACKAGE_ALIASES.get(lang, (lang,)):
        own.extend(strings.get(name, []))
    own_budget = 200 if full else 60
    if len(own) > own_budget:
        own = rng.sample(own, own_budget)
    samples.extend(own)
    samples.extend(rng.sample(pool, min(len(pool), 80 if full else 24)))
    return samples


def test_f12_every_grammar_matches_the_frozen_oracle() -> None:
    """Points 1-3 of the module docstring, over every grammar."""
    files = _grammar_files()
    assert files, f"no .tokens files under {GRAMMARS_DIR}"
    corpus = harvest_corpus()
    strings = harvest_test_strings()
    pool = sorted({s for v in corpus.values() for s in v} | {
        s for v in strings.values() for s in v
    })
    mutations = 8 if _full() else 3

    counts = {
        "files": len(files), "unreadable": 0, "regex_unsupported": 0,
        "grammars": 0, "standard": 0, "whole_stream": 0, "inputs": 0,
        "tokenize_compared": 0, "pull_compared": 0, "oracle_errors": 0,
        "restore_runs": 0, "restores": 0,
    }
    failures: list[str] = []

    for index, path in enumerate(files):
        rel = path.relative_to(GRAMMARS_DIR).as_posix()
        try:
            grammar = parse_token_grammar(path.read_text(encoding="utf-8"))
        except Exception:  # noqa: BLE001 - unreadable here, skip as Go does
            counts["unreadable"] += 1
            continue
        # Some grammars use regex syntax Python's ``re`` rejects (``\p{..}``,
        # ``\x`` without digits). Both lexers must refuse them alike.
        try:
            LegacyGrammarLexer("", grammar)
        except Exception as legacy_exc:  # noqa: BLE001
            try:
                GrammarLexer("", grammar)
            except Exception as exc:  # noqa: BLE001
                assert type(exc) is type(legacy_exc), rel
            else:
                failures.append(f"{rel}: oracle refused the grammar, new did not")
            counts["regex_unsupported"] += 1
            continue
        counts["grammars"] += 1
        standard = grammar.mode not in ("indentation", "layout")
        counts["standard" if standard else "whole_stream"] += 1

        rng = random.Random(index)
        lang = rel.split("/")[0]
        bad = 0
        for n, base in enumerate(
            _inputs_for(grammar, lang, corpus, strings, pool, rng)
        ):
            for m in range(mutations + 1):
                if bad >= 3:
                    break
                source = base if m == 0 else mutate(rng, base)
                counts["inputs"] += 1
                oracle = run_oracle(grammar, source)
                counts["oracle_errors"] += oracle.error is not None
                try:
                    check_tokenize_matches_oracle(grammar, source, oracle)
                    counts["tokenize_compared"] += 1
                    if not standard:
                        continue
                    check_pull_matches_tokenize(grammar, source, oracle)
                    counts["pull_compared"] += 1
                    if (n + m) % 3 == 0:
                        counts["restore_runs"] += 1
                        counts["restores"] += check_restores_everywhere(
                            grammar, source, rng, picks=3,
                        )
                except AssertionError as exc:
                    bad += 1
                    failures.append(f"{rel}: {exc}\n  input: {source!r}")

    summary = ", ".join(f"{k}={v}" for k, v in counts.items())
    print(f"# F12 all-grammar differential: {summary}", file=sys.stderr)
    assert not failures, "\n".join(failures[:10]) + (
        f"\n... {len(failures)} failures in all" if len(failures) > 10 else ""
    )
    # Fail loudly if the grammar tree went missing or stopped parsing,
    # rather than passing on nothing.
    assert counts["standard"] >= 200, summary
    assert counts["pull_compared"] >= 10_000, summary


# ---------------------------------------------------------------------------
# tokenize() paths the all-grammar loop does not reach
# ---------------------------------------------------------------------------
#
# The loop above runs plain ``tokenize()``. The refactor also moved the
# on-token callback branch into the shared step and touched the hooks and
# the group-stack actions, so those run against the oracle here, with a
# callback that pushes, pops, emits, suppresses, toggles skipping and reads
# the context (it is duck-typed, so the same function serves both lexers).

_TAGS = r"""
BANG = "!"
TEXT = /[^<!]+/
OPEN = "<"
skip:
  WS = /[ \t\n]+/
group tag:
  NAME = /[a-z]+/
  EQ = "="
  VALUE = /"[^"]*"/
  CLOSE = ">"
  SLASH = "/"
errors:
  BAD = /[(){}\[\]?]/
transitions:
  on OPEN -> push tag
  on CLOSE -> pop
  on SLASH in tag -> enable-skip
"""

_TAG_INPUTS = [
    '<x y="1">t</x>\n<b>u',
    "<p>v w</p> <q>z",
    "<a>>>x</a>",
    "<x>\n<a>q>",
    "<( x>t",
    "!z<b>!y!<q>w",
    "<a>>!!z<{ x>",
    '<a href="x">hi there</a> tail <b/>',
    "<p>one</p>\n<q  x = \"y\" >two",
    "<<>>",
    "plain text only",
    '<a b="unterminated>',
]


def _tag_callback(token: Token, ctx: LexerContext) -> None:
    value = token.value
    if value == "a":
        ctx.push_group("tag")
        ctx.emit(Token(
            type="MARK", value=str(ctx.group_stack_depth()), line=0, column=0,
        ))
    elif value in ("b", "!"):
        # "!" lexes in the default group, so it pops at the floor.
        ctx.pop_group()
        ctx.suppress()
    elif value == "p":
        ctx.set_skip_enabled(False)
    elif value == "q":
        ctx.set_skip_enabled(True)
    # Read-only context queries must agree too; fold them into a token.
    if value == "x":
        seen = (
            ctx.active_group(), ctx.bracket_depth(), ctx.preceded_by_newline(),
            ctx.peek(), ctx.peek_str(2),
        )
        ctx.emit(Token(type="CTX", value=repr(seen), line=0, column=0))


def _both(
    grammar: TokenGrammar,
    source: str,
    configure: Callable[[GrammarLexer], object],
) -> None:
    """Configure an oracle lexer and a live lexer alike, tokenize both twice
    (the second call exercises the end-of-tokenize reset), and compare."""
    results = []
    for cls in (LegacyGrammarLexer, GrammarLexer):
        lx = cls(source, grammar)
        configure(lx)
        outcome: list[object] = []
        for _ in range(2):
            try:
                outcome.append(("ok", fingerprints(lx.tokenize())))
            except LexerError as exc:
                outcome.append(("err", error_signature(exc)))
        results.append(outcome)
    assert results[0] == results[1], (
        f"{source!r}:\n oracle {results[0]}\n new    {results[1]}"
    )


def test_f12_tokenize_paths_with_callbacks_and_hooks_match_the_oracle() -> None:
    tags = parse_token_grammar(_TAGS)
    for source in _TAG_INPUTS:
        _both(tags, source, lambda lx: None)
        _both(tags, source, lambda lx: lx.set_on_token(_tag_callback))
        _both(tags, source, lambda lx: (
            lx.add_pre_tokenize(lambda s: s.replace("x", "y")),
            lx.add_pre_tokenize(lambda s: s + " <a>"),
            lx.add_post_tokenize(lambda ts: ts[::-1]),
            lx.add_post_tokenize(lambda ts: [t for t in ts if t.value != "a"]),
        ))
    # Indentation and layout mode share the refactored helpers
    # (``_try_match_token_in_group``, the reserved-word check).
    for rel, sources in {
        "starlark/starlark.tokens": [
            "def f(x):\n    if x:\n        return [1,\n 2]\n    pass\n",
            "x = 1\n  y = 2\n",
            "x = 1\n\ty = 2\n",
            "class = 1\n",
            "a = 'b' # c\n\n# d\nz ? 1\n",
        ],
        "haskell/haskell1.0.tokens": [
            "f x = case x of\n  1 -> a\n  _ -> b\n  where\n    a = 2\n",
            "let { y = 1 } in (y)\n",
        ],
    }.items():
        grammar = parse_token_grammar(
            (GRAMMARS_DIR / rel).read_text(encoding="utf-8")
        )
        for source in sources:
            _both(grammar, source, lambda lx: None)
