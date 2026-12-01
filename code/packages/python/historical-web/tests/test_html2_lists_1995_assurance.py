"""Independent, bounded assurance for the HWEB26 single-list text profile."""

from __future__ import annotations

import itertools
import json
from pathlib import Path

import pytest
from coding_adventures_test_bootstrap import (
    FuzzOptions,
    PbtOptions,
    check_property,
    fuzz_function,
    gen_choice,
    gen_list,
)

from historical_web import (
    Element,
    parse_html2_lists_1995,
    parse_html2_paragraphs_1995,
    parse_html_tags_1992,
)

FIXTURE = json.loads(
    (
        Path(__file__).resolve().parents[4]
        / "specs/fixtures/historical-web-html2-lists-v1/vectors.json"
    ).read_text(encoding="utf-8")
)

SEPARATOR = frozenset(" \t\n\r\f")
TOKENS = ("<UL>", "</UL>", "<OL>", "</OL>", "<LI>", "</LI>", "x", " ", "\t")
TAG_ACTIONS = {
    "<UL>": ("root-open", "ul"),
    "</UL>": ("root-close", "ul"),
    "<OL>": ("root-open", "ol"),
    "</OL>": ("root-close", "ol"),
    "<LI>": ("item-open", "li"),
    "</LI>": ("item-close", "li"),
}


def _tree(nodes: list[object]) -> list[object]:
    """Canonical fixture shape and a local tree ownership/type check."""
    result: list[object] = []
    seen: set[int] = set()
    for node in nodes:
        assert isinstance(node, Element)
        assert id(node) not in seen, "root elements have distinct ownership"
        seen.add(id(node))
        assert node.tag in {"ul", "ol"}
        assert node.attributes == {}
        assert isinstance(node.children, list) and node.children
        for item in node.children:
            assert isinstance(item, Element)
            assert item.tag == "li" and item.attributes == {}
            assert isinstance(item.children, list)
            assert all(isinstance(text, str) for text in item.children)
            assert len(item.children) <= 1
        result.append(
            {
                "tag": node.tag,
                "attributes": node.attributes,
                "children": [
                    {
                        "tag": item.tag,
                        "attributes": item.attributes,
                        "children": list(item.children),
                    }
                    for item in node.children
                ],
            }
        )
    return result


def _historical_tree(nodes: list[object]) -> list[object]:
    result: list[object] = []
    for node in nodes:
        if isinstance(node, str):
            result.append(node)
        else:
            assert isinstance(node, Element)
            result.append(
                {
                    "tag": node.tag,
                    "attributes": node.attributes,
                    "children": _historical_tree(node.children),
                }
            )
    return result


def _decode_item_text(source: str) -> str:
    """Independent left-to-right decoder; emitted characters are never rescanned."""
    decoded: list[str] = []
    pos = 0
    replacements = {"&lt;": "<", "&gt;": ">", "&amp;": "&"}
    while pos < len(source):
        match = next(
            (spelling for spelling in replacements if source.startswith(spelling, pos)),
            None,
        )
        if match is None:
            decoded.append(source[pos])
            pos += 1
        else:
            decoded.append(replacements[match])
            pos += len(match)
    return "".join(decoded)


def _exact_tag_at(source: str, pos: int) -> tuple[str, str] | None:
    for spelling, action in TAG_ACTIONS.items():
        end = pos + len(spelling)
        candidate = source[pos:end]
        if (
            end <= len(source)
            and candidate.isascii()
            and candidate.lower() == spelling.lower()
        ):
            return action
    return None


def _state_model(source: str) -> list[object] | None:
    """Independent transition model; None represents a grammar rejection.

    The state tracks one root kind, whether its first item has begun, whether
    the current LI is open or explicitly closed, item count, and root closure.
    It does not call any production scanner or decoder helper.
    """
    source = source.replace("\r\n", "\n")
    roots: list[dict[str, object]] = []
    root_kind: str | None = None
    root_closed = False
    item_state = "none"  # none, open, explicitly-closed
    current_item: dict[str, object] | None = None
    cursor = 0

    def only_separators(text: str) -> bool:
        return all(character in SEPARATOR for character in text)

    while cursor < len(source):
        opening = source.find("<", cursor)
        if opening < 0:
            opening = len(source)
        text = source[cursor:opening]
        if text:
            if (
                root_kind is None
                or root_closed
                or item_state in {"none", "explicitly-closed"}
            ):
                if not only_separators(text):
                    return None
            else:
                assert current_item is not None
                decoded = _decode_item_text(text)
                children = current_item["children"]
                assert isinstance(children, list)
                if decoded:
                    if children and isinstance(children[-1], str):
                        children[-1] += decoded
                    else:
                        children.append(decoded)
        if opening == len(source):
            break
        action = _exact_tag_at(source, opening)
        if action is None:
            return None
        kind, tag = action
        if kind == "root-open":
            if root_kind is not None or root_closed:
                return None
            root_kind = tag
            roots.append({"tag": tag, "attributes": {}, "children": []})
        elif kind == "root-close":
            if root_kind is None or root_closed or tag != root_kind:
                return None
            root_children = roots[0]["children"]
            assert isinstance(root_children, list)
            if not root_children:
                return None
            root_closed = True
        elif kind == "item-open":
            if root_kind is None or root_closed:
                return None
            root_children = roots[0]["children"]
            assert isinstance(root_children, list)
            current_item = {"tag": "li", "attributes": {}, "children": []}
            root_children.append(current_item)
            item_state = "open"
        else:
            if root_kind is None or root_closed or item_state != "open":
                return None
            item_state = "explicitly-closed"
        cursor = opening + next(
            len(spelling)
            for spelling in TAG_ACTIONS
            if source[opening : opening + len(spelling)].isascii()
            and source[opening : opening + len(spelling)].lower() == spelling.lower()
        )

    if root_kind is None or not root_closed or len(roots) != 1:
        return None
    return roots


def _matches_model(source: str) -> bool:
    expected = _state_model(source)
    try:
        observed = parse_html2_lists_1995(source)
    except ValueError:
        return expected is None
    return expected is not None and _tree(observed) == expected


def _assert_tree_invariants(nodes: list[object]) -> None:
    canonical = _tree(nodes)
    assert len(canonical) == 1
    root = canonical[0]
    assert root["tag"] in {"ul", "ol"}
    assert root["children"]
    assert all(item["tag"] == "li" for item in root["children"])


def test_shared_fixture_replays_positive_and_negative_vectors() -> None:
    assert FIXTURE["format"] == "historical-web-html2-lists-v1"
    assert FIXTURE["profile"] == "html2-lists-1995"
    assert len(FIXTURE["positive"]) == 14
    assert len(FIXTURE["negative"]) == 24
    for vector in FIXTURE["positive"]:
        observed = parse_html2_lists_1995(vector["source"])
        assert _tree(observed) == vector["tree"], vector["id"]
        assert _state_model(vector["source"]) == vector["tree"], vector["id"]
        _assert_tree_invariants(observed)
    for vector in FIXTURE["negative"]:
        assert vector["error"] == "ValueError"
        with pytest.raises(ValueError):
            parse_html2_lists_1995(vector["source"])
        assert _state_model(vector["source"]) is None, vector["id"]
    for vector in FIXTURE["type_errors"]:
        with pytest.raises(TypeError):
            parse_html2_lists_1995(vector["value"])


def test_hweb00_profiles_are_separate_and_hweb06_rejects_lists() -> None:
    for vector in FIXTURE["hweb00_comparison"]:
        source = vector["source"]
        assert _tree(parse_html2_lists_1995(source)) == vector["html2_tree"]
        assert _historical_tree(parse_html_tags_1992(source)) == vector["html00_tree"]
    for vector in FIXTURE["hweb06_negative"]:
        with pytest.raises(ValueError):
            parse_html2_paragraphs_1995(vector["source"])


def test_exhaustive_short_list_grammar_words_match_state_model() -> None:
    cases = 0
    for length in range(6):
        for word in itertools.product(TOKENS, repeat=length):
            source = "".join(word)
            assert _matches_model(source), f"word={word!r}, source={source!r}"
            cases += 1
    assert cases == sum(len(TOKENS) ** length for length in range(6)) == 66_430


def test_ver05_generated_list_histories_match_independent_model() -> None:
    words = gen_list(gen_choice(TOKENS), 0, 20)
    verdict = check_property(
        0x1995_2601,
        words,
        lambda tokens: _matches_model("".join(tokens)),
        PbtOptions(num_tests=768, ci=False),
    )
    assert verdict.passed, verdict.message
    assert verdict.cases_run == 768


def test_ver05_constructive_ul_ol_lists_cover_valid_text_compositions() -> None:
    text_atoms = [
        "a",
        "0",
        " ",
        "\t",
        "\n",
        "\r",
        "\r\n",
        "é",
        "&lt;",
        "&amp;lt;",
        "&unknown;",
    ]
    item_texts = gen_list(gen_choice(text_atoms), 1, 6).map("".join)
    item_sets = gen_list(item_texts, 1, 6)

    def check_constructed(kind: str, payloads: list[str]) -> bool:
        tag = kind.upper()
        items = []
        parts = [" \t", f"<{tag}>\r\n"]
        for index, payload in enumerate(payloads):
            parts.append("<LI>")
            parts.append(payload)
            normalized = payload.replace("\r\n", "\n")
            items.append(
                {
                    "tag": "li",
                    "attributes": {},
                    "children": [_decode_item_text(normalized)] if normalized else [],
                }
            )
            if index % 2 == 0:
                parts.extend(["</LI>", " \t\n"])
        parts.extend([f"</{tag}>", "\f\r"])
        source = "".join(parts)
        expected = [{"tag": kind, "attributes": {}, "children": items}]
        if _state_model(source) != expected:
            return False
        try:
            observed = parse_html2_lists_1995(source)
        except ValueError:
            return False
        if _tree(observed) != expected:
            return False

        # Explicit LI ends can be omitted without changing adjacent item text.
        omitted = source.replace("</LI> \t\n", "")
        try:
            return _tree(parse_html2_lists_1995(omitted)) == expected
        except ValueError:
            return False

    for kind, seed in (("ul", 0x1995_2610), ("ol", 0x1995_2611)):
        verdict = check_property(
            seed,
            item_sets,
            lambda payloads, kind=kind: check_constructed(kind, payloads),
            PbtOptions(num_tests=384, ci=False),
        )
        assert verdict.passed, verdict.message
        assert verdict.cases_run == 384


def _fuzz_token_history(data: bytes) -> None:
    tokens = [TOKENS[byte % len(TOKENS)] for byte in data]
    source = "".join(tokens)
    expected = _state_model(source)
    try:
        actual = parse_html2_lists_1995(source)
    except ValueError:
        assert expected is None
        return
    assert expected is not None
    assert _tree(actual) == expected


def test_ver06_fuzz_checks_real_parser_and_independent_transitions() -> None:
    report = fuzz_function(
        _fuzz_token_history,
        [b"\x00", b"\x00\x04\x04", b"\x02\x04\x01", b"\x02\x05\x03"],
        FuzzOptions(max_iterations=2_048, seed=0x1995_2602, max_input_len=64),
    )
    assert report.iterations == 2_048
    assert report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier in {"sys.monitoring", "sys.settrace"}
    assert report.total_edges > 0


def _fuzz_raw_source(data: bytes) -> None:
    source = data.decode("utf-8", errors="surrogateescape")
    expected = _state_model(source)
    try:
        nodes = parse_html2_lists_1995(source)
    except ValueError:
        assert expected is None
        return
    assert expected is not None
    assert _tree(nodes) == expected
    _assert_tree_invariants(nodes)


def test_ver06_raw_source_fuzz_checks_malformed_and_unicode_text() -> None:
    report = fuzz_function(
        _fuzz_raw_source,
        [
            b"<UL><LI>x</LI></UL>",
            b"<OL><LI>a<LI>b</OL>",
            b"<UL><LI class=x>",
            b"<!-- <UL><LI>x</LI></UL> -->",
            b"<UL><LI>\xff\x80</LI></UL>",
        ],
        FuzzOptions(max_iterations=2_048, seed=0x1995_2603, max_input_len=128),
    )
    assert report.iterations == 2_048
    assert report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier in {"sys.monitoring", "sys.settrace"}
    assert report.total_edges > 0


def test_mutations_pin_omitted_item_end_and_required_root_close() -> None:
    explicit = "<UL><LI>a</LI><LI>b</LI></UL>"
    omitted = explicit.replace("</LI>", "")
    assert omitted == "<UL><LI>a<LI>b</UL>"
    expected = [
        {
            "tag": "ul",
            "attributes": {},
            "children": [
                {"tag": "li", "attributes": {}, "children": ["a"]},
                {"tag": "li", "attributes": {}, "children": ["b"]},
            ],
        }
    ]
    assert _tree(parse_html2_lists_1995(omitted)) == expected
    assert _tree(parse_html2_lists_1995(explicit)) == expected

    missing_required_close = omitted.removesuffix("</UL>")
    assert _state_model(missing_required_close) is None
    with pytest.raises(ValueError):
        parse_html2_lists_1995(missing_required_close)
    # An explicit LI close closes only LI; it does not imply the root close.
    with pytest.raises(ValueError):
        parse_html2_lists_1995("<UL><LI>a</LI>")


def test_hostile_str_subclass_cannot_override_record_normalization() -> None:
    class HostileString(str):
        def replace(self, *_args: object, **_kwargs: object) -> str:
            raise AssertionError("subclass replace must not run")

    observed = parse_html2_lists_1995(HostileString("<UL><LI>a\r\nb</LI></UL>"))
    assert _tree(observed) == [
        {
            "tag": "ul",
            "attributes": {},
            "children": [{"tag": "li", "attributes": {}, "children": ["a\nb"]}],
        }
    ]


def test_hostile_nonstring_class_proxy_is_rejected_without_inspection() -> None:
    class ClassProxy:
        @property
        def __class__(self) -> type[object]:
            raise AssertionError("the parser must not consult a spoofed __class__")

    with pytest.raises(TypeError):
        parse_html2_lists_1995(ClassProxy())  # type: ignore[arg-type]


def test_long_flat_lists_and_unclosed_required_root_boundary() -> None:
    count = 20_000
    source = "<UL>" + "<LI>x" * count + "</UL>"
    nodes = parse_html2_lists_1995(source)
    assert len(nodes) == 1
    root = nodes[0]
    assert isinstance(root, Element)
    assert len(root.children) == count
    assert root.children[0].children == ["x"]
    assert root.children[-1].children == ["x"]
    _assert_tree_invariants(nodes)

    with pytest.raises(ValueError):
        parse_html2_lists_1995("<OL>" + "<LI>x" * count)
