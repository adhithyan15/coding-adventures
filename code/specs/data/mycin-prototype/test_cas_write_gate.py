#!/usr/bin/env python3
"""Tests for the label cas_write_gate reads from a clause.

Run: python3 test_cas_write_gate.py   (exits non-zero on failure)
"""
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

# every clause of the shipped rulebook has a label
tiers = gate.parse_declared_tiers()
assert "unattributed" not in tiers.values(), tiers
assert tiers["bacterial_meningitis::csf_gram_stain(positive)"] == "multi_society", tiers

print("all cas_write_gate tests passed")
