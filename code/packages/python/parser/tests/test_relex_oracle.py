"""Random re-reading, checked against oracles (F12 phase 2)
=======================================================

The precise memo invalidation (buckets by examined mark, the stash put back
on undo) is the subtle part of the lazy parser: keep one entry too many and
a result computed from replaced tokens leaks into the tree. Three oracles
catch that on random grammars and inputs that re-read a lot (a port of the
Go port's ``relex_oracle_test.go`` and ``relex_leftrec_oracle_test.go``):

1. CONSERVATIVE MEMO. With the ``_relex_conservative_memo`` knob set, every
   re-read and every undo drops all finished memo entries and restores
   none. That is sound whatever the bookkeeping, since a memo is only a
   cache, so the tree must be the same either way. (For errors only "both
   fail" is compared: a memo hit does not record failures again, so the
   "expected" lists can differ.) The premise is that an entry is a function
   of the tokens alone, which indirect left recursion breaks (an entry built
   inside a growing rule may have hit its seed); the left-recursion test
   below therefore uses only the other two oracles.
2. THE SOURCE ITSELF. A successful parse consumed every token up to EOF, so
   its leaves, in order, spell the source without its spaces, at strictly
   increasing columns. A tree mixing tokens from two readings cannot.
   2b. THE STREAM KEPT. The leaves must also be exactly the tokens the
   parse kept (its final buffer), types included. A tree here holds Token
   objects, so an entry replayed from another reading carries that
   reading's tokens: same text and column, another type. ``char_parse``
   applies this check to every successful parse.
3. THE GRAMMAR. Every node's children must be derivable from its rule's
   body. A stale memo entry replayed over re-read tokens shows up as a node
   whose children its rule cannot produce.

The lexer is the scripted ``CharLexer`` of ``_relex_support``: ``ab`` is AB
and ``cc`` CC by default; in mode ``m`` every letter is its own token, ``c``
reads as X and ``z`` as Q.
"""

from __future__ import annotations

import random

from _relex_support import (
    LEFT_REC_RELEX,
    ORACLE_RELEX,
    CharLexer,
    char_parse,
    derivable,
    kept_stream_mismatch,
    leaves,
    spells_source,
)
from grammar_tools import parse_parser_grammar
from lexer import Token

from lang_parser import RelexBudgetError, RelexLimitError
from lang_parser.grammar_parser import ASTNode

ORACLE_GRAMMARS = [
    "s = { t } ;\nt = A B C | AB X | A X | CC | X X | A B ;",
    "e = e A B | e X | AB | A | C ;",
    "s = { i } ;\ni = & ( A B ) AB | ! ( X ) C | A | B | X | CC ;",
    "s = { A // X } [ B ] { CC } ;",
    "s = a ;\na = b X | A ;\nb = a B | a C | AB ;",
    "s = x y z ;\nx = [ A ] ;\ny = { X } ;\nz = x B x | x CC | x ;",
    's = { "a" | "c" X | n } ;\nn = A B n | AB ;',
    "s = { p } ;\np = q B | q X | q ;\nq = A | AB | C ;",
    "s = { e } ;\ne = e X e | A B | AB | CC ;",
    "s = { w } ;\nw = & ( A ) A B | & ( X ) X | AB | B | C | CC ;",
    "s = { A B } { X } [ AB ] ;",
    "s = { l } ;\nl = { X // A }+ B | CC | AB ;",
    # Rules called past the re-readable token by several alternatives, so an
    # entry memoized from one reading is looked up under the other.
    "s = { t } ;\nt = AB u C | A B u X | A u | u ;\nu = B | C | X | CC | AB | A B ;",
    "s = { t } ;\nt = C v A | X v B | CC v | v ;\nv = A | B | AB | X X | X ;",
    "s = t ;\nt = A AB w | A A w | AB w | w ;\nw = B w | X w | C | B | A ;",
    "s = { t } ;\nt = AB y | A y ;\ny = B C y | B X | C | X | CC | A ;",
]

INPUTS_PER_GRAMMAR = 250


def random_oracle_source(rng: random.Random) -> str:
    out = []
    for _ in range(rng.randrange(14)):
        r = rng.randrange(20)
        if r < 6:
            out.append("a")
        elif r < 11:
            out.append("b")
        elif r < 17:
            out.append("c")
        elif r < 19:
            out.append(" ")
        else:
            out.append("d")  # does not lex
    return "".join(out)


def test_random_re_reading_agrees_with_every_oracle() -> None:
    rng = random.Random(2026)
    parsed = reread = several = 0
    for gi, g in enumerate(ORACLE_GRAMMARS):
        pg = ORACLE_RELEX + g
        grammar = parse_parser_grammar(pg)
        for _ in range(INPUTS_PER_GRAMMAR):
            src = random_oracle_source(rng)
            ast, stats, err = char_parse(pg, src)
            c_ast, _, c_err = char_parse(pg, src, conservative=True)
            if isinstance(c_err, (RelexLimitError, RelexBudgetError)):
                continue  # the conservative run re-did more than the cap allows
            assert (err is None) == (c_err is None), (gi, src, err, c_err)
            if err is not None:
                continue
            assert ast is not None and c_ast is not None
            assert repr(ast) == repr(c_ast), (gi, src, leaves(ast), leaves(c_ast))
            assert spells_source(ast, src) is None, (gi, src, spells_source(ast, src))
            assert derivable(grammar, ast) is None, (gi, src, derivable(grammar, ast))
            parsed += 1
            if stats.attempts > 0:
                reread += 1
            if stats.attempts > 1:
                several += 1
    # The test must exercise what it claims to.
    assert reread >= INPUTS_PER_GRAMMAR // 3, (parsed, reread)
    assert several > 0


def test_the_kept_stream_oracle_can_fail() -> None:
    z = Token("Z", "z", 1, 2)  # type: ignore[arg-type]
    q = Token("Q", "z", 1, 2)  # type: ignore[arg-type]
    y = Token("Y", "y", 1, 1)  # type: ignore[arg-type]
    tree = ASTNode("s", [y, z])
    assert kept_stream_mismatch(tree, [y, z]) is None
    assert kept_stream_mismatch(tree, [y, q]) is not None
    assert kept_stream_mismatch(tree, [y]) is not None


def test_the_oracles_can_fail() -> None:
    # A tree with a token from another reading, or a gap, is caught ...
    bad = ASTNode("s", [Token("AB", "ab", 1, 1), Token("B", "b", 1, 2)])  # type: ignore[arg-type]
    assert spells_source(bad, "ab") is not None
    assert spells_source(ASTNode("s", []), "ab") is not None
    # ... and a node its rule cannot produce.
    g = parse_parser_grammar("s = w { w } ;\nw = A | B ;")
    wrong = ASTNode("s", [ASTNode("w", [Token("AB", "ab", 1, 1)])])  # type: ignore[arg-type]
    assert derivable(g, wrong) is not None
    right = ASTNode(
        "s",
        [
            ASTNode("w", [Token("A", "a", 1, 1)]),  # type: ignore[arg-type]
            ASTNode("w", [Token("B", "b", 1, 2)]),  # type: ignore[arg-type]
        ],
    )
    assert derivable(g, right) is None
    assert derivable(g, ASTNode("zz", [])) is not None
    # ... and the char lexer really is ambiguous: without the relex rules
    # these inputs fail, with them they parse.
    for grammar, src in [
        ("s = A B C ;", "abc"),
        ("s = AB X ;", "abc"),
        ("s = A X X ;", "acc"),
    ]:
        assert char_parse(grammar, src)[2] is not None, (grammar, src)
        ast, _, err = char_parse(ORACLE_RELEX + grammar, src)
        assert err is None and ast is not None, (grammar, src, err)
        assert spells_source(ast, src) is None
    try:
        CharLexer("").next_token("zz")
    except ValueError:
        pass
    else:  # pragma: no cover
        raise AssertionError("an unknown mode was accepted")


def test_a_memo_hit_raises_the_callers_examined_mark() -> None:
    # Source "aab c" reads A AB C. The lookahead `& q` memoizes q at 0,
    # which looked at index 1 before settling for A alone. r = q at 0 is
    # then a memo HIT: r itself looked at nothing past index 0, but its
    # result depends on index 1 through q. The first growth of e re-reads
    # AB as A B, invalidating every entry that looked at index 1 or later.
    # If the hit did not raise r's mark, r's entry (A alone) would survive
    # and be replayed where q is now A "a" B.
    pg = ORACLE_RELEX + 's = e ;\ne = & q r C | e A B | A ;\nq = A "a" B | A ;\nr = q ;'
    ast, stats, err = char_parse(pg, "aab c")
    assert err is None and ast is not None, err
    c_ast, _, c_err = char_parse(pg, "aab c", conservative=True)
    assert c_err is None and repr(ast) == repr(c_ast)
    assert leaves(ast) == ["A:a", "A:a", "B:b", "C:c"]
    assert stats.attempts >= 1


def test_a_hit_on_a_growing_seed_is_invalidated_by_a_re_read_inside_it() -> None:
    # b is first computed inside a's growth, as a hit on a's seed Y Z. The
    # start rule later re-reads that Z as Q and, growing, replays b at 0.
    # Filed with a mark of its own start, b would survive the re-read and
    # be replayed as a(Y, Q), which a cannot derive.
    pg = "relex:\n  Q from Z in mode m\n" + (
        "r = & ( r ) b W | s ;\ns = a V | Y Q ;\na = & ( a ) b X | Y Z ;\nb = a ;"
    )
    g = parse_parser_grammar(pg)
    ast, _, err = char_parse(pg, "yzw")
    assert err is not None, (
        leaves(ast) if ast else None,
        derivable(g, ast) if ast else None,
    )
    assert "Unexpected token: 'w'" in str(err), err
    _, _, c_err = char_parse(pg, "yzw", conservative=True)
    assert c_err is not None and str(c_err) == str(err)
    # The grammar still parses what it derives.
    for src in ["yzv", "yz"]:
        ast, _, err = char_parse(pg, src)
        assert err is None and ast is not None, (src, err)
        assert derivable(g, ast) is None
        assert spells_source(ast, src) is None


# ---------------------------------------------------------------------------
# Random re-reading through indirect left recursion
# ---------------------------------------------------------------------------

LEFT_REC_GRAMMARS = 400
LEFT_REC_INPUTS = 20


def random_left_rec_grammar(rng: random.Random) -> str:
    """Rules s (the start), a, b, c: alternatives that gate a call to
    another rule with a lookahead on their own rule (left recursion through
    the other rule), plain calls first, and token sequences, some reading a
    Z and some needing it re-read as a Q."""
    toks = ["Y", "Z", "Q", "W", "X", "V"]
    rules = ["s", "a", "b", "c"]

    def other(me: str) -> str:
        while True:
            r = rules[1 + rng.randrange(3)]
            if r != me:
                return r

    def tail() -> str:
        return " ".join(
            toks[rng.randrange(len(toks))] for _ in range(rng.randrange(2) + 1)
        )

    def one(name: str) -> str:
        alts = []
        for _ in range(1 + rng.randrange(3)):
            kind = rng.randrange(5)
            if kind in (0, 1):
                alts.append(f"& ( {name} ) {other(name)} {tail()}")
            elif kind == 2:
                alts.append(f"{other(name)} {tail()}")
            elif kind == 3:
                alts.append(other(name))
            else:
                alts.append(tail())
        alts.append("Y " + tail())  # a base case
        return f"{name} = " + " | ".join(alts) + " ;"

    return "\n".join(one(r) for r in rules)


def random_left_rec_source(rng: random.Random) -> str:
    letters = "yzzwxv"
    return "y" + "".join(
        letters[rng.randrange(len(letters))] for _ in range(rng.randrange(5))
    )


def test_indirect_left_recursion_keeps_every_tree_derivable() -> None:
    rng = random.Random(21952)
    parsed = reread = 0
    for _ in range(LEFT_REC_GRAMMARS):
        pg = LEFT_REC_RELEX + random_left_rec_grammar(rng)
        g = parse_parser_grammar(pg)
        for _ in range(LEFT_REC_INPUTS):
            src = random_left_rec_source(rng)
            ast, stats, err = char_parse(pg, src)
            if err is not None:
                continue
            assert ast is not None
            assert spells_source(ast, src) is None, (pg, src, spells_source(ast, src))
            assert derivable(g, ast) is None, (pg, src, derivable(g, ast), leaves(ast))
            parsed += 1
            if stats.attempts > 0:
                reread += 1
    assert reread >= LEFT_REC_GRAMMARS // 10, (parsed, reread)


def test_a_stale_seed_is_not_replayed_over_its_re_read_tokens() -> None:
    # c's seed is Y Z; growing c calls b, whose seed Y Q re-reads that Z;
    # growing b then hits c's seed, which would put c(Y, Q) in the tree.
    pg = LEFT_REC_RELEX + "s = c ;\nc = & ( c ) b Z | Y Z ;\nb = & ( b ) c Q Q | Y Q ;"
    # Without the stale-seed check, "yzzzz" parses here to a tree whose
    # second leaf is the seed's old Z token while the stream the parse kept
    # has a Q there: derivable from each rule, spelling the source, and
    # still wrong. char_parse's kept-stream check (oracle 2b) catches it.
    g = parse_parser_grammar(pg)
    outcomes = []
    for src in ["yzzzz", "yzzz", "yz", "yzz"]:
        ast, _, err = char_parse(pg, src)
        outcomes.append(err is None)
        if err is not None:
            continue  # failing is allowed; a wrong tree is not
        assert ast is not None
        assert derivable(g, ast) is None, (src, derivable(g, ast), leaves(ast))
        assert spells_source(ast, src) is None
    assert outcomes == [False, False, True, True], outcomes
