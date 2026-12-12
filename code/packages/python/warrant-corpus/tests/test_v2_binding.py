"""S6b's pure v2 binding reader and its shared-kit case execution."""

from __future__ import annotations

import copy
import tracemalloc

import _harness as pytest
from helpers import REPO_ROOT

from coding_adventures_warrant_corpus.v2 import (
    BindingArgumentError,
    BindingInvalid,
    validate_v2_binding,
)
from coding_adventures_warrant_corpus.v2.binding import (
    MAX_BINDING_BYTES,
    MAX_CONTEXT_DEPTH,
    MAX_CONTEXT_TEXT,
    REASONS,
)
from coding_adventures_warrant_corpus.v2.errors import KitError
from coding_adventures_warrant_corpus.v2.kit import (
    load_family,
    outcome_binding,
    run_kit,
)

FIXTURE = REPO_ROOT / "code" / "specs" / "fixtures" / "warrant-corpus-conformance-v1"
BINDING = "v2-binding"


@pytest.fixture(scope="module")
def binding_cases():
    return load_family(FIXTURE).cases[BINDING]


def test_all_shared_binding_cases_execute(binding_cases):
    report = run_kit(FIXTURE, categories=(BINDING,), sequential=False)
    row = report.categories[BINDING]
    assert (row.indexed, row.run, row.skipped, row.failed) == (176, 176, [], {})
    assert report.ok
    assert len(binding_cases) == 176


def test_shared_vectors_cover_all_closed_reasons(binding_cases):
    expected = {
        case["expect"]["reason"]
        for case in binding_cases
        if case["expect"].get("outcome") == "reject"
    }
    assert expected == set(REASONS)
    assert sum(case["expect"]["outcome"] == "accept" for case in binding_cases) == 30
    assert sum(case["expect"]["outcome"] == "reject" for case in binding_cases) == 146


def test_neutral_vector_checks_non_live_referenced_types(binding_cases):
    case = next(
        case
        for case in binding_cases
        if case["id"]
        == "v2-binding/accept-fresh-immutable-on-a-record-of-an-immutable-host"
    )
    got = validate_v2_binding(
        bytes.fromhex(case["binding_hex"]), case["corpus"], case["host"]
    )
    assert got == case["expect"]["normalized"]
    assert got["levels"] == ["ir.core", "ir.data", "ir.tuple"]
    assert got["types"]["Decoded"]["ctors"] == ["Short", "Done"]


def test_exact_byte_limit_is_accepted(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    raw = bytes.fromhex(case["binding_hex"])
    padded = raw + b"#" + b"x" * (MAX_BINDING_BYTES - len(raw) - 1)
    assert len(padded) == MAX_BINDING_BYTES
    assert validate_v2_binding(padded, case["corpus"], case["host"]) == case["expect"][
        "normalized"
    ]


def test_raw_byte_phase_precedence(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    context = (case["corpus"], case["host"])
    for raw, reason in (
        (b"\xff" * (MAX_BINDING_BYTES + 1), "too-large"),
        (b"\xff", "invalid-utf8"),
        (b"\xef\xbb\xbf", "bom"),
        (b"\r\x01", "cr"),
        (b"\x01", "control-character"),
    ):
        with pytest.raises(BindingInvalid) as raised:
            validate_v2_binding(raw, *context)
        assert raised.value.reason == reason


def test_line_phase_rejects_indented_directive_and_comment(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    raw = bytes.fromhex(case["binding_hex"])
    for prefix in (b" lane python\n", b" # indented comment\n"):
        with pytest.raises(BindingInvalid) as raised:
            validate_v2_binding(prefix + raw, case["corpus"], case["host"])
        assert raised.value.reason == "syntax"


def test_context_is_validated_before_binding_bytes(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    malformed = copy.deepcopy(case["corpus"])
    malformed["ops"]["eq"]["params"][0][1] = True
    with pytest.raises(BindingArgumentError):
        validate_v2_binding(b"\xff" * (MAX_BINDING_BYTES + 1), malformed, case["host"])


def test_context_rejects_cycles_but_copies_noncyclic_aliases(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    host = copy.deepcopy(case["host"])
    host["immutable"] = host["exports"]
    assert validate_v2_binding(
        bytes.fromhex(case["binding_hex"]), case["corpus"], host
    ) == case["expect"]["normalized"]

    cyclic = copy.deepcopy(case["corpus"])
    cyclic["cycle"] = cyclic
    with pytest.raises(BindingArgumentError):
        validate_v2_binding(bytes.fromhex(case["binding_hex"]), cyclic, case["host"])


def test_binding_bytes_require_exact_bytes_not_mutable_or_subclassed_input(
    binding_cases,
):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    raw = bytes.fromhex(case["binding_hex"])

    class BytesSubclass(bytes):
        pass

    for invalid_bytes in (bytearray(raw), BytesSubclass(raw)):
        with pytest.raises(BindingArgumentError):
            validate_v2_binding(invalid_bytes, case["corpus"], case["host"])


def test_kit_hex_is_lowercase_even_length_and_case_owned(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    for bad in ("AA", "0", "zz"):
        changed = dict(case, binding_hex=bad)
        try:
            outcome_binding(changed, None)
        except KitError as error:
            assert "lowercase byte hex" in str(error)
        else:
            raise AssertionError(f"accepted malformed binding_hex {bad!r}")


def test_short_source_path_is_normalized_without_runtime_io(binding_cases):
    case = next(
        case
        for case in binding_cases
        if case["id"] == "v2-binding/accept-depth-full-and-source-dot"
    )
    got = validate_v2_binding(
        bytes.fromhex(case["binding_hex"]), case["corpus"], case["host"]
    )
    assert got == case["expect"]["normalized"]
    assert got["source"] == "."


def test_context_uses_exact_boolean_integer_and_depth_types(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    raw = bytes.fromhex(case["binding_hex"])

    integer_instead_of_bool = copy.deepcopy(case["corpus"])
    integer_instead_of_bool["ops"]["eq"]["fresh"] = 1
    with pytest.raises(BindingArgumentError):
        validate_v2_binding(raw, integer_instead_of_bool, case["host"])

    boolean_instead_of_text = copy.deepcopy(case["corpus"])
    boolean_instead_of_text["ops"]["eq"]["params"][0][1] = True
    with pytest.raises(BindingArgumentError):
        validate_v2_binding(raw, boolean_instead_of_text, case["host"])

    too_deep = copy.deepcopy(case["corpus"])
    nested = None
    for _ in range(MAX_CONTEXT_DEPTH + 1):
        nested = [nested]
    too_deep["unused"] = nested
    with pytest.raises(BindingArgumentError):
        validate_v2_binding(raw, too_deep, case["host"])


def test_line_phase_argument_forms_precede_model_missing_directive(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    raw = bytes.fromhex(case["binding_hex"])
    missing_levels = raw.replace(b"levels ir.core\n", b"", 1)
    invalid_depth = missing_levels.replace(b"depth slim\n", b"depth bogus\n", 1)
    with pytest.raises(BindingInvalid) as raised:
        validate_v2_binding(invalid_depth, case["corpus"], case["host"])
    assert raised.value.reason == "bad-value"

    malformed_values = raw.replace(
        b"values Bool=bool Bytes=bytes Nat=int U64=int\n",
        b"values Bytes\n",
        1,
    ).replace(b"depth slim\n", b"", 1)
    with pytest.raises(BindingInvalid) as raised:
        validate_v2_binding(malformed_values, case["corpus"], case["host"])
    assert raised.value.reason == "syntax"


def test_direct_context_rejects_lone_surrogates_even_in_unused_host_data(
    binding_cases,
):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    host = copy.deepcopy(case["host"])
    host["exports"].append("\ud800")
    raw = bytes.fromhex(case["binding_hex"])
    with pytest.raises(BindingArgumentError):
        validate_v2_binding(raw, case["corpus"], host)

    bad_key_host = copy.deepcopy(case["host"])
    bad_key_host["values"]["\ud800"] = []
    with pytest.raises(BindingArgumentError):
        validate_v2_binding(raw, case["corpus"], bad_key_host)


def _context_text_units(value):
    if type(value) is str:
        return sum(2 if ord(char) > 0xFFFF else 1 for char in value)
    if type(value) is list:
        return sum(_context_text_units(item) for item in value)
    if type(value) is dict:
        return sum(
            _context_text_units(key) + _context_text_units(item)
            for key, item in value.items()
        )
    return 0


def test_context_text_budget_exact_limit_with_mixed_utf16_units(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    host = copy.deepcopy(case["host"])
    remaining = MAX_CONTEXT_TEXT - _context_text_units(host)
    mixed = "A😀B"
    mixed_units = _context_text_units(mixed)
    host["exports"].append("x" * (remaining - mixed_units) + mixed)
    assert _context_text_units(host) == MAX_CONTEXT_TEXT
    normalized = validate_v2_binding(
        bytes.fromhex(case["binding_hex"]), case["corpus"], host
    )
    assert normalized == case["expect"]["normalized"]


def test_context_text_budget_plus_one_refuses_before_copying_a_large_value(
    binding_cases,
):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    raw = bytes.fromhex(case["binding_hex"])
    host = copy.deepcopy(case["host"])
    remaining = MAX_CONTEXT_TEXT - _context_text_units(host)
    host["exports"].append("x" * (remaining + 1))
    tracemalloc.start()
    try:
        with pytest.raises(BindingArgumentError):
            validate_v2_binding(raw, case["corpus"], host)
        _current, peak = tracemalloc.get_traced_memory()
    finally:
        tracemalloc.stop()
    assert peak < 128 * 1024


def test_context_text_budget_plus_one_refuses_in_a_dictionary_key(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    raw = bytes.fromhex(case["binding_hex"])
    host = copy.deepcopy(case["host"])
    remaining = MAX_CONTEXT_TEXT - _context_text_units(host)
    host["values"]["x" * (remaining + 1)] = []
    with pytest.raises(BindingArgumentError):
        validate_v2_binding(raw, case["corpus"], host)


def test_public_context_shape_and_scalar_guards(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    raw = bytes.fromhex(case["binding_hex"])

    overrange = copy.deepcopy(case["corpus"])
    overrange["unused"] = 2**53
    bad_value_type = copy.deepcopy(case["host"])
    bad_value_type["exports"] = ("ct_eq",)
    bad_key = copy.deepcopy(case["host"])
    bad_key["values"][1] = []
    bad_host_keys = copy.deepcopy(case["host"])
    del bad_host_keys["immutable"]
    unknown_value = copy.deepcopy(case["host"])
    unknown_value["values"]["made_up"] = ["object"]

    malformed_contexts = (
        (None, case["host"]),
        (overrange, case["host"]),
        (case["corpus"], bad_value_type),
        (case["corpus"], bad_key),
        (case["corpus"], bad_host_keys),
        (case["corpus"], unknown_value),
        ([], case["host"]),
        ({**case["corpus"], "types": []}, case["host"]),
        (
            {**case["corpus"], "types": {"Broken": {"kind": "record", "fields": []}}},
            case["host"],
        ),
    )
    for corpus, host in malformed_contexts:
        with pytest.raises(BindingArgumentError):
            validate_v2_binding(raw, corpus, host)


def test_public_context_node_limit_refuses_oversized_immediate_list(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    corpus = copy.deepcopy(case["corpus"])
    corpus["unused"] = [None] * 65_537
    with pytest.raises(BindingArgumentError):
        validate_v2_binding(bytes.fromhex(case["binding_hex"]), corpus, case["host"])


def test_public_corpus_shape_guards(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    raw = bytes.fromhex(case["binding_hex"])

    def changed(mutator):
        corpus = copy.deepcopy(case["corpus"])
        mutator(corpus)
        return corpus

    malformed = (
        changed(lambda corpus: corpus.update(extra=True)),
        changed(lambda corpus: corpus["ops"].update({"bad-name!": {}})),
        changed(lambda corpus: corpus["ops"]["eq"].update(extra=True)),
        changed(lambda corpus: corpus["ops"]["eq"].update(width_params=[1])),
        changed(lambda corpus: corpus["ops"]["eq"].update(width_params=["N", "N"])),
        changed(lambda corpus: corpus["ops"]["eq"].update(params="not-a-list")),
        changed(lambda corpus: corpus["ops"]["eq"].update(params=[["a"]])),
        changed(lambda corpus: corpus["ops"]["eq"].update(params=[["bad-name!", "Bytes"]])),
        changed(lambda corpus: corpus["ops"]["eq"].update(params=[["a", "Unknown"]])),
        changed(lambda corpus: corpus["ops"]["eq"].update(params=[["a", "Bytes"], ["a", "Bytes"]])),
        changed(lambda corpus: corpus["ops"]["eq"].update(ret=True)),
        changed(lambda corpus: corpus["ops"]["eq"].update(inout=[1])),
        changed(lambda corpus: corpus["ops"]["eq"].update(inout=["b", "a"])),
    )
    for corpus in malformed:
        with pytest.raises(BindingArgumentError):
            validate_v2_binding(raw, corpus, case["host"])


def test_public_type_collection_mapping_and_immutability(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    corpus = copy.deepcopy(case["corpus"])
    host = copy.deepcopy(case["host"])
    corpus["types"]["Point"] = {
        "kind": "record",
        "fields": [["x", "Bytes"]],
    }
    corpus["ops"]["point"] = {
        "params": [["value", "Point"]],
        "ret": "Point",
        "requires": ["ir.core"],
    }
    corpus["ops"]["points"] = {
        "params": [["values", "List<Point>"]],
        "ret": "Option<Point>",
        "requires": ["ir.core"],
        "fresh": True,
    }
    host["exports"].extend(["point", "points"])
    host["values"]["List"] = ["list"]
    host["values"]["Option"] = ["optional"]
    host["immutable"].extend(["Point", "list", "optional"])
    raw = (
        bytes.fromhex(case["binding_hex"]).replace(
            b"values Bool=bool Bytes=bytes Nat=int U64=int\n",
            b"values Bool=bool Bytes=bytes List=list Nat=int Option=optional U64=int\n",
            1,
        )
        + b"type Point host=Point fields=x\n"
        + b"op point export=point args=Point ret=Point\n"
        + b"op points export=points args=list ret=optional fresh=immutable\n"
    )
    normalized = validate_v2_binding(raw, corpus, host)
    assert normalized["types"] == {"Point": {"host": "Point", "fields": ["x"]}}
    assert normalized["ops"]["point"] == {
        "export": "point",
        "args": ["Point"],
        "ret": "Point",
    }
    assert normalized["ops"]["points"]["fresh"] == "immutable"


def test_public_inout_mapping_requires_every_declared_parameter(binding_cases):
    case = next(
        case for case in binding_cases if case["id"] == "v2-binding/accept-ct-compare"
    )
    corpus = copy.deepcopy(case["corpus"])
    corpus["ops"]["eq"]["inout"] = ["a", "b"]
    raw = bytes.fromhex(case["binding_hex"]).replace(
        b"op eq export=ct_eq\n", b"op eq export=ct_eq inout=a:mutable\n", 1
    )
    with pytest.raises(BindingInvalid) as raised:
        validate_v2_binding(raw, corpus, case["host"])
    assert raised.value.reason == "inout-param"
