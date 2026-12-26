"""Tests for the label cas_write_gate reads from a clause.

Run: python3 test_cas_write_gate.py   (exits non-zero on failure)
"""
import os
import tempfile

import cas_write_gate as gate

CASES = {
    '  source "g" @trust(authoritative)': "authoritative",
    '  source "g" trust inferred': "inferred",
    '  source "g" @multi_society': "multi_society",
    '  source "g" @ multi_society("true")': "multi_society",
    # words inside strings and comments, and other keys, are not the label
    '  source "@multi_society"  % @multi_society': "unattributed",
    '  source "g" @multi_society_note("x") @multi_society::x': "unattributed",
}
for body, expected in CASES.items():
    assert gate.declared_tier(body) == expected, (body, gate.declared_tier(body))

for body in ('  source "g" @multi_society("false")', '  source "g" @multi_society(no)'):
    try:
        gate.declared_tier(body)
    except ValueError:
        continue
    raise AssertionError(body)

# two trust annotations on one clause are refused, not resolved to the first
for body in ('  @trust(inferred) @trust(authoritative)',
             '  trust inferred\n  @trust(inferred)'):
    try:
        gate.declared_tier(body)
    except ValueError:
        continue
    raise AssertionError(body)

# a comment line between them does not hide the second one
CLAUSE = 'prior 0.1 for x\n  @trust(inferred)\n'
assert gate.tiers_in(CLAUSE + '% @trust(authoritative)\n') == {"x::prior": "inferred"}
try:
    gate.tiers_in(CLAUSE + '% note\n  @trust(authoritative)\n')
except ValueError:
    pass
else:
    raise AssertionError("a second annotation after a comment was not seen")

# the next statement's label is not this clause's, with or without a comment
OTHER = "interacts 2 when a(b) and d(e) for x\n  @trust(authoritative)\n"
assert gate.tiers_in('prior 0.1 for x\n  source "s"\n\n% more\n' + OTHER) == {
    "x::prior": "unattributed"}
assert gate.tiers_in(CLAUSE + "% more\n" + OTHER) == {"x::prior": "inferred"}
assert gate.tiers_in("contributes 2 from a(b) to c\n  " + OTHER) == {
    "c::a(b)": "unattributed"}

# what cannot be read after a clause is an error, not a lost label
for tail in ('@multi_society(f(x))', '@multi_society(', '@trust("a" x)',
             'trust "x"', 'sauce "s" @trust(inferred)'):
    try:
        gate.tiers_in("prior 0.1 for x\n  " + tail + "\n")
    except ValueError:
        continue
    raise AssertionError(tail)
for body in ("@multi_society(f(x))", "@multi_society(",
             '@multi_society @multi_society("false")'):
    try:
        gate.declared_tier(body)
    except ValueError:
        continue
    raise AssertionError(body)

# strings are not clauses, nested terms read, and every clause is found
assert gate.tiers_in('prior 0.1 for x\n  source "on the\n  prior odds" @trust(inferred)\n') == {
    "x::prior": "inferred"}
assert gate.tiers_in('rulebook m { prior 0.1 for x(f(g(h))) @trust(inferred) '
                     'contributes 2 from age >= 50 to x @trust(empirical) }') == {
    "x(f(g(h)))::prior": "inferred", "x::age>=50": "empirical"}
# a key comes from the head, never from a citation
assert gate.tiers_in('contributes 2 from csf(high) to x\n @trust(inferred)\n'
                     'prior 0.1 for x\n source "from csf(high) for y"\n @trust(authoritative)\n') == {
    "x::csf(high)": "inferred", "x::prior": "authoritative"}
assert gate.tiers_in("contributes 2 from exam(check) to x @trust(inferred)\n"
                     "@prior contributes 2 from a(b) to y @er::grade(prior)\n") == {
    "x::exam(check)": "inferred", "y::a(b)": "unattributed"}
# the engine reads `b -1` as two operands, so it is not the key of `b - 1`
try:
    gate.tiers_in("contributes 2 from a >= b -1 to x\n")
except ValueError:
    pass
else:
    raise AssertionError("`b -1` was glued")
assert "x::a>=-1" in gate.tiers_in("contributes 2 from a >= -1 to x\n")
# an `@prior` that no clause owns is an annotation, not the start of a clause
assert gate.tiers_in("observe a(b) @prior\nprior 0.1 for x\n") == {"x::prior": "unattributed"}
assert gate.declared_tier("@multi_society :: other") == "unattributed"
with tempfile.TemporaryDirectory() as directory:
    path = os.path.join(directory, "r.adj")
    with open(path, "wb") as handle:
        handle.write(b"prior 0.1 for x\n  % note\r@trust(authoritative)\n")
    assert gate.parse_declared_tiers(path) == {"x::prior": "unattributed"}
# a `contributes` with no `to` must not swallow the clause after it
try:
    gate.tiers_in("contributes 2 from a(b)\ncontributes 3 from c(d) to y\n")
except ValueError:
    pass
else:
    raise AssertionError("a missing `to` was read past")
for twice in (CLAUSE + CLAUSE, 'prior 0.1 for x\n source "unterminated\n'):
    try:
        gate.tiers_in(twice)
    except ValueError:
        continue
    raise AssertionError(twice)

# a bare key is not the sugar: the next keyword must not become the tier
for tail in ("@er::trust trust inferred", '@er::trust source "s"', '@ trust source "s"',
             '@er::trust cites "a" locator "b"', "@er :: trust source \"s\""):
    try:
        gate.tiers_in("prior 0.1 for x " + tail + "\n")
    except ValueError:
        continue
    raise AssertionError(tail)

# every clause of the shipped rulebook has a label
tiers = gate.parse_declared_tiers()
assert "unattributed" not in tiers.values(), tiers
assert tiers["bacterial_meningitis::csf_gram_stain(positive)"] == "multi_society", tiers

print("all cas_write_gate tests passed")
