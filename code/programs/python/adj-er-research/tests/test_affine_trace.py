"""Check score reconstruction and provenance against the pilot's byte scoring."""

import json
import re
from math import fsum, isclose

import pytest

from adj_er_research.affine_trace import reconstruct_score, trace_head
from adj_er_research.pool import feature_score, features, score
from adj_er_research.schema import byte_features, candidates


def test_repeated_grams_share_one_contribution_with_absolute_occurrences():
    prefix = "Préface · ".encode()
    fragment = b"\tA12\r\nA34 \n"
    start = len(prefix)
    gram = b"a#".hex()
    head = {"ngrams": {gram: 2.0}, "weight": 3.0, "bias": 0.25, "threshold": 0.5}
    report = trace_head(
        prefix + fragment + b"ignored", head, span=(start, start + len(fragment))
    )
    assert bytes.fromhex(report["normalized_hex"]) == b" a# a# "
    assert report["fragment_span"] == [start, start + len(fragment)]
    terms = {term["gram"]: term for term in report["terms"]}
    assert list(terms) == sorted(byte_features(fragment))
    assert terms[gram]["coefficient"] == 2.0
    assert terms[gram]["contribution"] == 3.0 * (2.0 / report["normalizer"])
    assert terms[gram]["occurrences"] == [
        {
            "normalized_span": [1, 3],
            "raw_span": [start + 1, start + 4],
            "left_padding": False,
            "right_padding": False,
        },
        {
            "normalized_span": [4, 6],
            "raw_span": [start + 6, start + 9],
            "left_padding": False,
            "right_padding": False,
        },
    ]
    # The digit marker covers two raw bytes and the space covers CR and LF.
    across = terms[b"# a".hex()]["occurrences"][0]
    assert across["raw_span"] == [start + 2, start + 7]
    assert terms[b" a".hex()]["occurrences"][0] == {
        "normalized_span": [0, 2],
        "raw_span": [start + 1, start + 2],
        "left_padding": True,
        "right_padding": False,
    }
    assert terms[b"# ".hex()]["occurrences"][-1] == {
        "normalized_span": [5, 7],
        "raw_span": [start + 7, start + 9],
        "left_padding": False,
        "right_padding": True,
    }
    assert sum(term["contribution"] != 0 for term in terms.values()) == 1
    assert (
        reconstruct_score(report)
        == report["score"]
        == score(head, byte_features(fragment))
    )


@pytest.mark.parametrize("fragment", ["É\u00a0١2é".encode(), bytes(range(256))])
def test_windows_map_each_byte_including_partial_utf8_and_non_ascii_whitespace(
    fragment,
):
    head = {"ngrams": {}, "weight": 1.0, "bias": 0.0, "threshold": 0.0}
    report = trace_head(fragment, head)
    actual = set()
    for term in report["terms"]:
        actual.add(term["gram"])
        for occurrence in term["occurrences"]:
            start, end = occurrence["raw_span"]
            source = fragment[start:end].lower()
            source = re.sub(rb"[0-9]+", b"#", source)
            source = re.sub(rb"\s+", b" ", source)
            if occurrence["left_padding"]:
                source = b" " + source
            if occurrence["right_padding"]:
                source += b" "
            assert source.hex() == term["gram"]
    assert actual == byte_features(fragment)


@pytest.mark.parametrize("fragment", [b"", b" \t\v\f\r\n "])
def test_artificial_spaces_have_no_raw_span(fragment):
    head = {"ngrams": {"2020": 2.0}, "weight": -1.5, "bias": 0.25, "threshold": 0.75}
    report = trace_head(fragment, head)
    assert report["normalized_hex"] == "2020"
    assert report["terms"] == [
        {
            "gram": "2020",
            "coefficient": 2.0,
            "contribution": -3.0,
            "occurrences": [
                {
                    "normalized_span": [0, 2],
                    "raw_span": None,
                    "left_padding": True,
                    "right_padding": True,
                }
            ],
        }
    ]
    assert reconstruct_score(report) == report["score"] == -2.75
    assert report["margin"] == -3.5


def test_exact_staged_reconstruction_and_two_head_target_vector():
    raw = "Résumé · glucose 012, glucose 98".encode()
    span = list(candidates(raw))[-1]
    grams = byte_features(raw[slice(*span)])
    first, second, third = sorted(grams)[:3]
    heads = (
        {
            "ngrams": {first: 1e16, second: 1.0, third: -1e16},
            "weight": 1.1,
            "bias": -0.2,
            "threshold": -0.11,
        },
        {
            "ngrams": {first: 0.25, third: -0.75},
            "weight": -1.1,
            "bias": 0.3,
            "threshold": 0.17,
        },
    )
    cache_before = features.cache_info()
    traces = [
        json.loads(json.dumps(trace_head(raw, head, span=span))) for head in heads
    ]
    assert features.cache_info() == cache_before
    for trace, head in zip(traces, heads, strict=True):
        direct = score(head, grams)
        assert trace["probe"] == feature_score(head["ngrams"], grams)
        assert reconstruct_score(trace) == trace["score"] == direct
        assert trace["margin"] == direct - head["threshold"]

    target = (1, -1)
    projected = fsum(
        factor * (reconstruct_score(trace) - trace["threshold"])
        for factor, trace in zip(target, traces, strict=True)
    )
    assert projected == fsum(
        factor * (score(head, grams) - head["threshold"])
        for factor, head in zip(target, heads, strict=True)
    )
    # A well-conditioned trace also adds up when using the displayed terms.
    stable = traces[1]
    assert isclose(
        fsum([stable["bias"], *(row["contribution"] for row in stable["terms"])]),
        stable["score"],
    )


@pytest.mark.parametrize("span", [(-1, 1), (2, 1), (0, 4)])
def test_invalid_fragment_is_rejected(span):
    with pytest.raises(ValueError, match="byte span"):
        trace_head(b"abc", {}, span=span)
