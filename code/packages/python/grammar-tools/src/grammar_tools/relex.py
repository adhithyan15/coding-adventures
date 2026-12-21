"""
relex.py — the F12 ``relex:`` section of a .grammar file.

Some tokens cannot be read without knowing where the parser is. In
ECMAScript ``/`` starts a regular expression where an expression may begin
and is division everywhere else, and the lexer, which runs ahead of the
parser, has to guess. A *relex rule* tells the parser how to correct a wrong
guess (``code/specs/F12-parser-driven-lexical-goals.md``)::

    relex:
      SLASH  from REGEX                 in mode div
      REGEX  from SLASH | SLASH_EQUALS  in mode default

The first line reads "when the grammar expects SLASH and finds a REGEX, lex
that token again in lexer mode ``div``; if that gives a SLASH, take it".
Modes are the lexer's pattern groups (F04 / F10). The rules name no language:
they are grammar data, and the shared parser (``lang_parser.GrammarParser``
built with ``GrammarParser.with_lexer``) applies them mechanically.

Section syntax
--------------

The section starts at a line that is exactly ``relex:`` (not indented;
trailing blanks are ignored) and runs over the indented, blank and comment
lines after it; the first line at column 0 ends it, so the section may sit
anywhere among the rules. Its lines are *blanked* before the EBNF parser
runs, so every other line keeps its number and error messages still point at
the right line::

    line   text                                   after extraction
     1     relex:                                 (blank)
     2       SLASH from REGEX in mode div  # x    (blank)  -> rule, line 2
     3                                            (blank)
     4     expr = NAME { SLASH NAME } ;           expr = NAME { SLASH NAME } ;

What is refused, and why
------------------------

==========================  ================================================
refused                     reason
==========================  ================================================
a malformed line            the shape is ``TARGET from A | B in mode MODE``
a second section            two sections would have to be merged by guessing
TARGET among its FROMs      a token cannot be re-read as itself
EOF or LEX_ERROR            EOF ends the stream; LEX_ERROR (text that lexed
                            as nothing) must never be accepted
(TARGET, FROM) twice        the mode to use would depend on rule order
the caps below              a hostile .grammar file stays cheap to read
==========================  ================================================

The line is split by hand on blanks and ``|``, never by a backtracking
regular expression, and its length is checked before it is split.

The messages are the reference ports' (TypeScript, Rust, Go) word for word,
so the same bad line gives the same reason in every language. Only the
length cap differs in its unit: Python measures a ``str`` in code points, so
it says "characters", as TypeScript does (Rust and Go say "bytes").
"""

from __future__ import annotations

from dataclasses import dataclass

# ---------------------------------------------------------------------------
# The data
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class RelexRule:
    """One line of a ``relex:`` section.

    When the grammar expects ``target`` and the token found is one of
    ``sources``, the parser re-lexes that token in lexer mode ``mode``; if
    the new reading is a ``target``, the parse goes on with it.

    Attributes:
        target: The terminal the grammar expects (``SLASH``).
        sources: The terminals a wrong first guess may have produced
            instead (``REGEX``), in file order, each listed once. The
            reference ports call this list ``from``, a Python keyword.
        mode: The lexer mode (a pattern group, or ``default``) to re-read
            the token in.
        line_number: The 1-based line of the rule in the .grammar file.
    """

    target: str
    sources: tuple[str, ...]
    mode: str
    line_number: int


# ---------------------------------------------------------------------------
# Caps, the same in every port
# ---------------------------------------------------------------------------

MAX_RELEX_RULES = 4096
"""The most relex rules one grammar may declare (the F10 transition cap)."""

MAX_RELEX_FROM = 64
"""The most ``from`` terminals one relex rule may list."""

MAX_RELEX_LINE = 4096
"""The longest relex line accepted, in characters, checked before the line
is split."""

MAX_RELEX_PAIRS = 4096
"""The most distinct (TARGET, FROM) pairs one section may declare, summed
over all its rules.

The two caps above multiply: 4096 rules of 64 sources each would be 262,144
pairs, and the parser keeps one table entry per pair and one set member per
distinct FROM. Its lookups are hashed, so a big table costs memory rather
than time per token, but nothing a grammar needs comes near this many (the
ECMAScript sketch in the spec has three), so the total is capped too, at the
same 4096 as the rule count. A section of 4096 one-source rules still fits.

This cap is Python's alone for now; the reference ports (TypeScript, Rust,
Go) cap the rules and the sources per rule but not their product."""

# ---------------------------------------------------------------------------
# Messages. Each error reads "Line N: " followed by one of these.
# ---------------------------------------------------------------------------

RELEX_MALFORMED_MESSAGE = "Malformed relex rule"
"""Starts every malformed-line message; the reason follows in parentheses,
then ``RELEX_EXPECTED_SHAPE``."""

RELEX_EXPECTED_SHAPE = "expected 'TARGET from A | B in mode MODE'"
"""Ends every malformed-line message."""

RELEX_DUPLICATE_SECTION_MESSAGE = "Duplicate 'relex:' section"
RELEX_LINE_TOO_LONG_MESSAGE = "Relex rule longer than {} characters"
RELEX_TOO_MANY_RULES_MESSAGE = "Too many relex rules (max {})"
RELEX_TOO_MANY_PAIRS_MESSAGE = "Too many relex (target, from) pairs (max {})"
RELEX_DUPLICATE_PAIR_MESSAGE = (
    "Relex rule for {} from {} already declared on line {}"
)
RELEX_UNDEFINED_TOKEN_MESSAGE = "Relex rule names undefined token '{}'"
"""``validate_parser_grammar``'s report of a relex terminal missing from the
token names it was given."""

RELEX_CROSS_TOKEN_MESSAGE = (
    "Error: Relex rule (line {}) names token '{}' which is not defined in "
    "the tokens file"
)
"""``cross_validate``'s report of a relex terminal the .tokens file does not
define."""

RELEX_CROSS_MODE_MESSAGE = (
    "Error: Relex rule (line {}) names lexer mode '{}' which is not a group "
    "in the tokens file"
)
"""``cross_validate``'s report of a mode that is neither ``default`` nor a
group of the .tokens file."""

# The token types a relex rule may not name. EOF ends the stream; LEX_ERROR is
# text that lexed as nothing, which no rule may ever accept. (The string is
# ``lexer.LEX_ERROR_TYPE_NAME``; grammar-tools does not depend on the lexer,
# and the parser's tests pin the two together.)
RELEX_RESERVED = frozenset({"EOF", "LEX_ERROR"})


class RelexSectionError(Exception):
    """A ``relex:`` section was refused.

    ``parse_parser_grammar`` turns it into a ``ParserGrammarError`` with the
    same message and line, so callers see one exception type for every
    problem in a .grammar file.

    Attributes:
        message: The reason, without the "Line N: " prefix.
        line_number: The 1-based line of the problem.
    """

    def __init__(self, message: str, line_number: int) -> None:
        self.message = message
        self.line_number = line_number
        super().__init__(f"Line {line_number}: {message}")


# ---------------------------------------------------------------------------
# Name predicates
# ---------------------------------------------------------------------------
#
# Written out character by character (ASCII only) rather than as regular
# expressions or ``str.isalnum()``, which accepts letters from every script:
#
#     word     terminal  mode
#     A_1      yes       yes
#     _X       yes       yes
#     div      no        yes
#     1A       no        no
#     É        no        no


def _is_terminal_char(char: str, first: bool) -> bool:
    if "A" <= char <= "Z" or char == "_":
        return True
    return not first and "0" <= char <= "9"


def is_relex_terminal(word: str) -> bool:
    """True if ``word`` is a terminal name: ``[A-Z_][A-Z0-9_]*``."""
    return bool(word) and all(
        _is_terminal_char(c, i == 0) for i, c in enumerate(word)
    )


def is_relex_mode(word: str) -> bool:
    """True if ``word`` is a mode name: ``[A-Za-z_][A-Za-z0-9_]*``."""
    return bool(word) and all(
        "a" <= c <= "z" or _is_terminal_char(c, i == 0)
        for i, c in enumerate(word)
    )


# ---------------------------------------------------------------------------
# Extraction
# ---------------------------------------------------------------------------


def extract_relex_section(
    source: str,
) -> tuple[str, list[RelexRule] | None]:
    """Cut the ``relex:`` section out of a .grammar source.

    Returns the source with the section's lines blanked, and the rules.
    When the file has no section the source comes back unchanged and the
    rules are ``None``; an empty section gives an empty list. Every refusal
    is in the table at the top of this module.

    Raises:
        RelexSectionError: The section was refused.
    """
    lines = source.split("\n")
    # Fast path: no line is exactly ``relex:``, so nothing changes.
    if not any(line.rstrip(" \t\r") == "relex:" for line in lines):
        return source, None

    rules: list[RelexRule] = []
    seen_section = in_section = False
    seen_pairs: dict[tuple[str, str], int] = {}

    for index, raw in enumerate(lines):
        line_number = index + 1
        line = raw.rstrip(" \t\r")
        if line == "relex:":
            if seen_section:
                raise RelexSectionError(
                    RELEX_DUPLICATE_SECTION_MESSAGE, line_number,
                )
            seen_section = in_section = True
            lines[index] = ""
            continue
        if not in_section:
            continue
        stripped = line.strip()
        if stripped == "" or stripped.startswith("#"):
            lines[index] = ""
            continue
        if line[0] not in (" ", "\t"):
            in_section = False  # a rule at column 0 ends the section
            continue
        if len(stripped) > MAX_RELEX_LINE:
            raise RelexSectionError(
                RELEX_LINE_TOO_LONG_MESSAGE.format(MAX_RELEX_LINE), line_number,
            )
        body = stripped.split("#", 1)[0]
        rule = _parse_relex_line(body.strip(), line_number)
        if len(rules) >= MAX_RELEX_RULES:
            raise RelexSectionError(
                RELEX_TOO_MANY_RULES_MESSAGE.format(MAX_RELEX_RULES),
                line_number,
            )
        if len(seen_pairs) + len(rule.sources) > MAX_RELEX_PAIRS:
            # Checked before the pairs are recorded, so the dictionary
            # never holds more than MAX_RELEX_PAIRS entries.
            raise RelexSectionError(
                RELEX_TOO_MANY_PAIRS_MESSAGE.format(MAX_RELEX_PAIRS),
                line_number,
            )
        for source_name in rule.sources:
            key = (rule.target, source_name)
            if key in seen_pairs:
                raise RelexSectionError(
                    RELEX_DUPLICATE_PAIR_MESSAGE.format(
                        rule.target, source_name, seen_pairs[key],
                    ),
                    line_number,
                )
            seen_pairs[key] = line_number
        rules.append(rule)
        lines[index] = ""
    return "\n".join(lines), rules


def _parse_relex_line(body: str, line_number: int) -> RelexRule:
    """Parse ``TARGET from A | B in mode MODE`` (the comment already
    removed). The checks run in the reference ports' order, so the same bad
    line gives the same reason in every language."""

    def bad(why: str) -> RelexSectionError:
        return RelexSectionError(
            f"{RELEX_MALFORMED_MESSAGE} ({why}); {RELEX_EXPECTED_SHAPE}",
            line_number,
        )

    # Split on blanks and ``|`` without any backtracking regular expression.
    words = body.replace("|", " | ").split()
    if len(words) < 2 or words[1] != "from":
        raise bad("no 'from' after the target")
    in_at = -1
    for k in range(len(words) - 1, -1, -1):
        if words[k] == "in":
            in_at = k
            break
    if (
        in_at < 3
        or in_at + 1 >= len(words)
        or words[in_at + 1] != "mode"
        or len(words) != in_at + 3
    ):
        raise bad("no 'in mode MODE' at the end")
    target = words[0]
    if not is_relex_terminal(target):
        raise bad(f"'{target}' is not a terminal name")
    mode = words[in_at + 2]
    if not is_relex_mode(mode):
        raise bad(f"'{mode}' is not a mode name")

    listed = words[2:in_at]
    sources: list[str] = []
    seen: set[str] = set()  # a set, so a hostile line stays linear
    for k, word in enumerate(listed):
        if k % 2 == 1:
            if word != "|":
                raise bad("sources must be separated by '|'")
            continue
        if not is_relex_terminal(word):
            raise bad(f"'{word}' is not a terminal name")
        if word in seen:
            raise bad(f"'{word}' is listed twice")
        seen.add(word)
        sources.append(word)
    if len(listed) % 2 == 0:
        raise bad("a source list cannot end with '|'")
    if len(sources) > MAX_RELEX_FROM:
        raise bad(f"more than {MAX_RELEX_FROM} sources")
    if target in seen:
        raise bad(f"'{target}' cannot be re-read as itself")
    for name in (target, *sources):
        if name in RELEX_RESERVED:
            raise bad(f"'{name}' cannot take part in a relex rule")
    return RelexRule(
        target=target, sources=tuple(sources), mode=mode,
        line_number=line_number,
    )


# ---------------------------------------------------------------------------
# Validation
# ---------------------------------------------------------------------------


def validate_relex_rules(
    rules: list[RelexRule] | None, token_names: set[str],
) -> list[str]:
    """Report every relex terminal missing from ``token_names``.

    This is ``validate_parser_grammar``'s check. Unlike token references in
    rule bodies, the synthetic tokens are not exempt: a relex rule re-reads
    a token the lexer produced from a pattern. Modes need the .tokens file,
    so they are checked by ``cross_validate_relex``.
    """
    issues: list[str] = []
    for rule in rules or ():
        for name in (rule.target, *rule.sources):
            if name not in token_names:
                issues.append(
                    f"Line {rule.line_number}: "
                    + RELEX_UNDEFINED_TOKEN_MESSAGE.format(name)
                )
    return issues


def cross_validate_relex(
    rules: list[RelexRule] | None,
    defined_tokens: set[str],
    groups: set[str],
) -> list[str]:
    """Check relex rules against a .tokens file (``cross_validate``'s check).

    Each terminal must be one the lexer can produce (``defined_tokens``,
    which already holds the synthetic NEWLINE and EOF), and each mode
    ``default`` or one of the file's pattern ``groups``. A rule naming a
    missing mode would otherwise only fail when an input first needs it.
    """
    issues: list[str] = []
    for rule in rules or ():
        for name in (rule.target, *rule.sources):
            if name not in defined_tokens:
                issues.append(
                    RELEX_CROSS_TOKEN_MESSAGE.format(rule.line_number, name)
                )
        if rule.mode != "default" and rule.mode not in groups:
            issues.append(
                RELEX_CROSS_MODE_MESSAGE.format(rule.line_number, rule.mode)
            )
    return issues
