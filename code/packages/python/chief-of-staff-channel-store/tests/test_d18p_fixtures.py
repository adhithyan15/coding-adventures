from __future__ import annotations

import base64
import json
import re
from collections.abc import Callable
from dataclasses import dataclass, replace
from functools import partial
from pathlib import Path
from typing import Any

from coding_adventures_chief_of_staff_channel_crypto import (
    D18Message,
    message_serialize,
)
from coding_adventures_ed25519 import generate_keypair  # type: ignore[import-untyped]
from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from coding_adventures_chief_of_staff_channel_store import (
    CHANNEL_ACK_CONTENT_TYPE,
    CHANNEL_DEFINITION_CONTENT_TYPE,
    CHANNEL_ERROR_CODES,
    CHANNEL_GRANT_CONTENT_TYPE,
    CHANNEL_MESSAGE_CONTENT_TYPE,
    CHANNEL_STATE_CONTENT_TYPE,
    CHANNEL_STORAGE_NAMESPACE,
    MAX_CHANNEL_CAS_ATTEMPTS,
    MAX_CHANNEL_RECEIVERS,
    MAX_DEFINITION_CAS_ATTEMPTS,
    MAX_PENDING_HEADER_BYTES,
    AppendRequest,
    ChannelDefinition,
    ChannelDefinitionStore,
    ChannelProfileError,
    ChannelStore,
    DurableOriginator,
    DurableReceiver,
    MemoryChannelStorage,
    MessageHeader,
    MessageMetadata,
    OriginatorIdentity,
    ReceiverIdentity,
    ReservationNotReleasedError,
    StoragePage,
    StoragePut,
    StorageRecord,
    channel_definition_deserialize,
    channel_definition_record_key,
    channel_definition_serialize,
    channel_state_deserialize,
    channel_state_serialize,
    key_grant_record_key,
    message_record_key,
    message_record_prefix,
    receiver_ack_record_key,
    receiver_cursor_deserialize,
    receiver_cursor_serialize,
    sequence_state_record_key,
)

_FIXTURE_PATH = (
    Path(__file__).resolve().parents[4]
    / "fixtures"
    / "chief-of-staff-channel"
    / "v1"
    / "manifest.json"
)
_FIXTURE: dict[str, Any] = json.loads(_FIXTURE_PATH.read_text(encoding="utf-8"))


def _decode(value: str) -> bytes:
    return base64.b64decode(value)


_ACTIVE_BYTES = _decode(_FIXTURE["definition_cases"][0]["d18c_b64"])
_ACTIVE_DEFINITION = channel_definition_deserialize(_ACTIVE_BYTES)
_CHANNEL_ID = _ACTIVE_DEFINITION.channel_id
_ORIGINATOR_ID = _ACTIVE_DEFINITION.originator.agent_id
_BINARY_RECEIVER_ID = _decode(
    _FIXTURE["definition_cases"][0]["canonical_receiver_ids_b64"][0]
)
_TEXT_RECEIVER_ID = _decode(
    _FIXTURE["definition_cases"][0]["canonical_receiver_ids_b64"][1]
)
_PUBLIC_KEY, _SIGNING_SECRET_KEY = generate_keypair(
    bytes.fromhex(_FIXTURE["test_keys"]["originator_signing_seed_hex"])
)
_CHANNEL_MASTER_KEY = bytes.fromhex(_FIXTURE["test_keys"]["channel_master_key_hex"])

_EXPECTED_OPERATION_ERRORS = {
    "conflicting-definition": "conflicting_definition",
    "session-delivery-enforcement": "unknown_message_id",
    "unauthorized-originator": "unauthorized_originator",
    "unauthorized-receiver": "unauthorized_receiver",
    "receiver-public-key-mismatch": "public_key_mismatch",
    "channel-destroyed": "channel_destroyed",
    "missing-key-grant": "missing_key_grant",
    "pending-append": "pending_append",
    "acknowledgement-pending": "acknowledgement_pending",
    "pending-header-mismatch": "pending_header_mismatch",
    "no-pending-append": "no_pending_append",
    "invalid-page-size": "invalid_page_size",
    "invalid-receiver-id": "invalid_receiver_id",
    "acknowledgement-ahead": "acknowledgement_ahead",
    "acknowledgement-regression": "acknowledgement_regression",
    "message-key-body-mismatch": "corrupt_record",
    "message-content-type-mismatch": "corrupt_record",
}


def _expect_error(code: str, operation: Callable[[], object]) -> None:
    try:
        operation()
    except ChannelProfileError as raised:
        assert raised.code == code
        assert str(raised) == code
        return
    raise AssertionError(f"expected ChannelProfileError({code!r}), none raised")


def _operation(name: str) -> dict[str, Any]:
    return next(case for case in _FIXTURE["operation_cases"] if case["name"] == name)


def test_fixture_provenance_constants_and_closed_error_roster() -> None:
    assert _FIXTURE["fixture_format"] == "D18P-durable-channel-fixtures-v1"
    assert len(_FIXTURE["generator_blob_sha1"]) == 40
    assert _FIXTURE["constants"] == {
        "storage_namespace": CHANNEL_STORAGE_NAMESPACE,
        "content_types": {
            "definition": CHANNEL_DEFINITION_CONTENT_TYPE,
            "state": CHANNEL_STATE_CONTENT_TYPE,
            "message": CHANNEL_MESSAGE_CONTENT_TYPE,
            "grant": CHANNEL_GRANT_CONTENT_TYPE,
            "ack": CHANNEL_ACK_CONTENT_TYPE,
        },
        "max_receivers": str(MAX_CHANNEL_RECEIVERS),
        "max_pending_header_bytes": str(MAX_PENDING_HEADER_BYTES),
        "max_store_cas_attempts": str(MAX_CHANNEL_CAS_ATTEMPTS),
        "max_definition_cas_attempts": str(MAX_DEFINITION_CAS_ATTEMPTS),
    }
    assert list(CHANNEL_ERROR_CODES) == _FIXTURE["stable_error_codes"]
    assert {
        case["name"]: case["expected_error"]
        for case in _FIXTURE["operation_negative_cases"]
    } == _EXPECTED_OPERATION_ERRORS


def test_all_definition_state_cursor_and_storage_key_cases_are_exact() -> None:
    for case in _FIXTURE["definition_cases"]:
        encoded = _decode(case["d18c_b64"])
        definition = channel_definition_deserialize(encoded)
        assert definition.lifecycle == case["lifecycle"]
        assert channel_definition_serialize(definition) == encoded
    assert [
        base64.b64encode(receiver.agent_id).decode()
        for receiver in _ACTIVE_DEFINITION.receivers
    ] == _FIXTURE["definition_cases"][0]["canonical_receiver_ids_b64"]

    for case in _FIXTURE["state_cases"]:
        encoded = _decode(case["d18s_b64"])
        state = channel_state_deserialize(encoded, _CHANNEL_ID)
        assert state.next_sequence == int(case["next_sequence"])
        assert (state.pending_header is not None) is case["pending"]
        assert channel_state_serialize(state) == encoded
        if "d18h_b64" in case:
            assert channel_state_serialize(state)[18:] == _decode(case["d18h_b64"])

    for case in _FIXTURE["cursor_cases"]:
        encoded = _decode(case["d18a_b64"])
        cursor = receiver_cursor_deserialize(encoded)
        assert cursor == int(case["first_unread_sequence"])
        assert receiver_cursor_serialize(cursor) == encoded

    actual = {
        "definition": channel_definition_record_key(_CHANNEL_ID),
        "state": sequence_state_record_key(_CHANNEL_ID),
        "message-zero": message_record_key(_CHANNEL_ID, 0),
        "message-max": message_record_key(_CHANNEL_ID, (1 << 64) - 1),
        "message-prefix": message_record_prefix(_CHANNEL_ID),
        "grant": key_grant_record_key(_CHANNEL_ID, 7, _BINARY_RECEIVER_ID),
        "ack-binary-receiver": receiver_ack_record_key(
            _CHANNEL_ID, _BINARY_RECEIVER_ID
        ),
    }
    for case in _FIXTURE["storage_key_cases"]:
        assert actual[case["name"]] == case["expected_key"]


def test_all_malformed_codec_records_map_to_declared_errors(
    case: dict[str, str],
) -> None:
    def operation() -> None:
        encoded = _decode(case["record_b64"])
        if case["kind"] == "definition":
            channel_definition_deserialize(encoded)
        elif case["kind"] == "state":
            channel_state_deserialize(encoded, _CHANNEL_ID)
        else:
            receiver_cursor_deserialize(encoded)

    _expect_error(case["expected_error"], operation)


def test_all_compact_oversize_recipes_are_enforced() -> None:
    recipes = _FIXTURE["oversize_recipes"]
    _expect_error(
        "invalid_definition",
        lambda: ChannelDefinition(
            _CHANNEL_ID,
            OriginatorIdentity(
                bytes(int(recipes[0]["declared_length"])),
                _ACTIVE_DEFINITION.originator.public_key,
            ),
            _ACTIVE_DEFINITION.receivers,
            0,
            0,
        ),
    )
    oversized_receivers = tuple(
        ReceiverIdentity(bytes((index >> 8, index & 0xFF)), bytes(32))
        for index in range(int(recipes[1]["declared_length"]))
    )
    _expect_error(
        "invalid_definition",
        lambda: ChannelDefinition(
            _CHANNEL_ID,
            _ACTIVE_DEFINITION.originator,
            oversized_receivers,
            0,
            0,
        ),
    )
    oversized_state = bytes((68, 49, 56, 83, 1, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 64, 1))
    _expect_error(
        "corrupt_record",
        lambda: channel_state_deserialize(oversized_state, _CHANNEL_ID),
    )


def test_definition_create_is_idempotent_and_conflicts_are_closed() -> None:
    expected = _operation("definition-create-idempotent")
    backend = MemoryChannelStorage()
    definitions = ChannelDefinitionStore(backend)
    first = definitions.create(_ACTIVE_DEFINITION)
    second = definitions.create(_ACTIVE_DEFINITION)
    assert (first == second) is expected["definitions_equal"]
    assert (
        str(ChannelStore(backend, _CHANNEL_ID).state().next_sequence)
        == expected["initial_next_sequence"]
    )
    conflict = ChannelDefinition(
        _CHANNEL_ID,
        _ACTIVE_DEFINITION.originator,
        _ACTIVE_DEFINITION.receivers,
        _ACTIVE_DEFINITION.created_at_ns + 1,
        _ACTIVE_DEFINITION.key_epoch,
    )
    _expect_error("conflicting_definition", lambda: definitions.create(conflict))


def test_recovery_retry_abandon_gap_paging_and_acknowledgement_trace() -> None:
    expected = _operation("reserve-recover-complete-retry-abandon-gap")
    backend = MemoryChannelStorage()
    store = ChannelStore(backend, _CHANNEL_ID)
    store.initialize()
    header = store.reserve_append(_request(20, 20_000_000_020), b"recoverable")
    recovered = ChannelStore(backend, _CHANNEL_ID)
    assert (recovered.initialize().pending_header == header) is expected[
        "recovered_pending_equal"
    ]
    _expect_error(
        "pending_append",
        lambda: store.reserve_append(_request(21, 20_000_000_021), b"pending"),
    )
    _expect_error(
        "acknowledgement_pending",
        lambda: store.acknowledge(_BINARY_RECEIVER_ID, 0),
    )
    mismatch = MessageHeader(
        _uuid_v7(22),
        20_000_000_022,
        _ORIGINATOR_ID,
        _CHANNEL_ID,
        0,
        0,
        "text/plain",
        header.plaintext_hash,
    )
    _expect_error(
        "pending_header_mismatch",
        lambda: recovered.commit_reserved(
            mismatch, b"recoverable", _CHANNEL_MASTER_KEY, _SIGNING_SECRET_KEY
        ),
    )
    first = recovered.commit_reserved(
        header, b"recoverable", _CHANNEL_MASTER_KEY, _SIGNING_SECRET_KEY
    )
    retry = recovered.commit_reserved(
        header, b"recoverable", _CHANNEL_MASTER_KEY, _SIGNING_SECRET_KEY
    )
    assert message_serialize(first) == _decode(expected["first_d18m_b64"])
    assert (message_serialize(first) == message_serialize(retry)) is expected[
        "commit_retry_equal"
    ]
    abandoned = recovered.reserve_append(_request(23, 20_000_000_023), b"abandoned")
    result = recovered.abandon_pending()
    assert result is not None
    assert str(result.sequence) == expected["abandoned_sequence"]
    _expect_error(
        "no_pending_append",
        lambda: recovered.commit_reserved(
            abandoned, b"abandoned", _CHANNEL_MASTER_KEY, _SIGNING_SECRET_KEY
        ),
    )
    after_gap = recovered.append(
        _request(24, 20_000_000_024),
        b"after gap",
        _CHANNEL_MASTER_KEY,
        _SIGNING_SECRET_KEY,
    )
    assert str(after_gap.sequence) == expected["after_gap_sequence"]
    assert [
        str(message.sequence) for message in recovered.read_messages(0, 10).messages
    ] == expected["read_sequences"]
    first_page = recovered.read_messages(0, 1)
    assert [str(message.sequence) for message in first_page.messages] == expected[
        "first_page_sequences"
    ]
    assert str(first_page.next_start) == expected["first_page_next_start"]
    assert [
        str(message.sequence)
        for message in recovered.read_messages(first_page.next_start or 0, 1).messages
    ] == expected["second_page_sequences"]
    assert [
        str(message.sequence) for message in recovered.read_messages(2, 10).messages
    ] == expected["random_access_sequences"]
    assert (not recovered.read_messages(3, 10).messages) is expected[
        "empty_continuation"
    ]
    _expect_error("invalid_page_size", lambda: recovered.read_messages(0, 0))
    _expect_error(
        "acknowledgement_ahead",
        lambda: recovered.acknowledge(_BINARY_RECEIVER_ID, 3),
    )
    assert recovered.acknowledge(_BINARY_RECEIVER_ID, 0) == 1
    assert recovered.acknowledge(_BINARY_RECEIVER_ID, 2) == 3
    _expect_error(
        "acknowledgement_regression",
        lambda: recovered.acknowledge(_BINARY_RECEIVER_ID, 0),
    )
    _expect_error("invalid_receiver_id", lambda: recovered.receiver_cursor(b""))


def test_encrypted_endpoints_independent_cursors_sessions_and_destruction() -> None:
    expected = _operation("encrypted-endpoint-round-trip-independent-cursors")
    backend = MemoryChannelStorage()
    definitions = ChannelDefinitionStore(backend)
    definitions.create(_ACTIVE_DEFINITION)
    metadata = _MetadataSource(
        [
            MessageMetadata(_uuid_v7(1), 10_000_000_001),
            MessageMetadata(_uuid_v7(2), 10_000_000_002),
            MessageMetadata(_uuid_v7(3), 10_000_000_003),
        ]
    )
    originator = DurableOriginator.open(
        backend,
        _CHANNEL_ID,
        _ORIGINATOR_ID,
        _SIGNING_SECRET_KEY,
        _CHANNEL_MASTER_KEY,
        metadata,
    )
    originator.save_receiver_grant(_BINARY_RECEIVER_ID, b"\x01")
    originator.save_receiver_grant(_TEXT_RECEIVER_ID, b"\x02")
    first = originator.publish(b"message zero", "text/plain")
    second = originator.publish(b"message one", "application/octet-stream")
    assert [str(first.sequence), str(second.sequence)] == expected[
        "published_sequences"
    ]

    binary = DurableReceiver.open(
        backend, _CHANNEL_ID, _BINARY_RECEIVER_ID, _provider(_BINARY_RECEIVER_ID)
    )
    binary_zero = binary.receive(1)
    assert [str(message.sequence) for message in binary_zero] == expected[
        "binary_receiver_delivered_sequences"
    ][:1]
    assert (
        str(binary.acknowledge(binary_zero[0].message_id))
        == expected["binary_first_unread_after_zero"]
    )
    binary_one = binary.receive(10)
    assert [
        str(message.sequence) for message in (*binary_zero, *binary_one)
    ] == expected["binary_receiver_delivered_sequences"]
    assert (
        str(binary.acknowledge(binary_one[0].message_id))
        == expected["binary_first_unread_after_one"]
    )
    assert (
        str(binary.acknowledge(binary_one[0].message_id))
        == expected["binary_first_unread_after_retry"]
    )
    assert (not binary.receive(10)) is expected["binary_empty_continuation"]

    text = DurableReceiver.open(
        backend, _CHANNEL_ID, _TEXT_RECEIVER_ID, _provider(_TEXT_RECEIVER_ID)
    )
    text_messages = text.receive(10)
    assert [str(message.sequence) for message in text_messages] == expected[
        "text_receiver_delivered_sequences"
    ]
    assert (
        str(text.acknowledge(text_messages[0].message_id))
        == expected["text_first_unread_after_zero"]
    )
    store = ChannelStore(backend, _CHANNEL_ID)
    assert (
        str(store.receiver_cursor(_BINARY_RECEIVER_ID))
        == expected["binary_first_unread_after_retry"]
    )
    assert (
        str(store.receiver_cursor(_TEXT_RECEIVER_ID))
        == expected["text_first_unread_after_zero"]
    )

    failing_provider = _provider(_TEXT_RECEIVER_ID, fail=True)
    failing = DurableReceiver.open(
        backend, _CHANNEL_ID, _TEXT_RECEIVER_ID, failing_provider
    )
    _expect_error("crypto_error", lambda: failing.receive(1))
    fresh = DurableReceiver.open(
        backend, _CHANNEL_ID, _BINARY_RECEIVER_ID, _provider(_BINARY_RECEIVER_ID)
    )
    _expect_error("unknown_message_id", lambda: fresh.acknowledge(first.message_id))
    _expect_error(
        "unauthorized_originator",
        lambda: DurableOriginator.open(
            backend,
            _CHANNEL_ID,
            b"intruder",
            _SIGNING_SECRET_KEY,
            _CHANNEL_MASTER_KEY,
            metadata,
        ),
    )
    _expect_error(
        "unauthorized_receiver",
        lambda: DurableReceiver.open(
            backend, _CHANNEL_ID, b"intruder", _provider(_BINARY_RECEIVER_ID)
        ),
    )
    _expect_error(
        "public_key_mismatch",
        lambda: DurableReceiver.open(
            backend,
            _CHANNEL_ID,
            _BINARY_RECEIVER_ID,
            _Provider(bytes(32)),
        ),
    )

    first_destroyed = definitions.destroy(_CHANNEL_ID)
    retry_destroyed = definitions.destroy(_CHANNEL_ID)
    destroyed = _operation("destroy-idempotent-history-preserved")
    assert (first_destroyed == retry_destroyed) is destroyed["definitions_equal"]
    assert str(len(store.read_messages(0, 10).messages)) == destroyed["history_count"]
    _expect_error(
        "channel_destroyed",
        lambda: originator.publish(b"denied", "text/plain"),
    )


def test_missing_grants_and_corrupt_message_envelopes_fail_closed() -> None:
    missing_backend = MemoryChannelStorage()
    ChannelDefinitionStore(missing_backend).create(_ACTIVE_DEFINITION)
    originator = DurableOriginator.open(
        missing_backend,
        _CHANNEL_ID,
        _ORIGINATOR_ID,
        _SIGNING_SECRET_KEY,
        _CHANNEL_MASTER_KEY,
        _MetadataSource([MessageMetadata(_uuid_v7(9), 10_000_000_009)]),
    )
    originator.publish(b"no grant", "text/plain")
    receiver = DurableReceiver.open(
        missing_backend,
        _CHANNEL_ID,
        _BINARY_RECEIVER_ID,
        _provider(_BINARY_RECEIVER_ID),
    )
    _expect_error("missing_key_grant", lambda: receiver.receive(1))

    key_mismatch = _backend_with_one_message()
    original = key_mismatch.get(
        CHANNEL_STORAGE_NAMESPACE, message_record_key(_CHANNEL_ID, 0)
    )
    assert original is not None
    key_mismatch.corrupt(replace(original, key=message_record_key(_CHANNEL_ID, 1)))
    _expect_error(
        "corrupt_record",
        lambda: ChannelStore(key_mismatch, _CHANNEL_ID).read_messages(0, 10),
    )

    type_backend = _backend_with_one_message()
    typed = type_backend.get(
        CHANNEL_STORAGE_NAMESPACE, message_record_key(_CHANNEL_ID, 0)
    )
    assert typed is not None
    type_backend.corrupt(replace(typed, content_type="application/octet-stream"))
    _expect_error(
        "corrupt_record",
        lambda: ChannelStore(type_backend, _CHANNEL_ID).read_messages(0, 10),
    )


def _backend_with_one_message() -> MemoryChannelStorage:
    backend = MemoryChannelStorage()
    store = ChannelStore(backend, _CHANNEL_ID)
    store.initialize()
    store.append(_request(30, 30), b"record", _CHANNEL_MASTER_KEY, _SIGNING_SECRET_KEY)
    return backend


def _request(byte: int, timestamp_ns: int) -> AppendRequest:
    return AppendRequest(_uuid_v7(byte), timestamp_ns, _ORIGINATOR_ID, 0, "text/plain")


def _uuid_v7(byte: int) -> bytes:
    value = bytearray([byte] * 16)
    value[6] = 0x70 | (byte & 0x0F)
    value[8] = 0x80 | (byte & 0x3F)
    return bytes(value)


class _MetadataSource:
    def __init__(self, values: list[MessageMetadata]) -> None:
        self._values = list(values)

    def next(self) -> MessageMetadata:
        if not self._values:
            raise RuntimeError("metadata exhausted")
        return self._values.pop(0)


class _Provider:
    def __init__(self, public_key: bytes, *, fail: bool = False) -> None:
        self.public_key = public_key
        self._fail = fail

    def open_grant(self, key_epoch: int, grant_body: bytes) -> bytes | None:
        if self._fail:
            raise RuntimeError("provider details must not escape")
        return _CHANNEL_MASTER_KEY


def _provider(receiver_id: bytes, *, fail: bool = False) -> _Provider:
    receiver = _ACTIVE_DEFINITION.receiver(receiver_id)
    assert receiver is not None
    return _Provider(receiver.public_key, fail=fail)


def test_fixture_originator_public_key_matches_python_crypto() -> None:
    assert (
        bytes.fromhex(_FIXTURE["test_keys"]["originator_public_key_hex"]) == _PUBLIC_KEY
    )


# ---------------------------------------------------------------------------
# A failed commit inside `append` (D18P, "One-call append").
#
# `append` owns its reservation: the caller never sees the header.  The backend
# below is the real in-memory one, injected behind the storage protocol, except
# that chosen calls fail.  Each fault names a call by its operation and key,
# lets `skip` matching calls through, and then fires once.
#
# Effects:
#   "refuse"           fail without touching storage
#   "land_then_refuse" perform the write, then report failure (lost reply)
#   "supersede"        another writer takes over the channel first: ours is
#                      abandoned and theirs reserved.  Then this call fails.
#   "race"             the same takeover, then our write is attempted anyway,
#                      so it loses the compare-and-swap for real
# ---------------------------------------------------------------------------

_STATE = "/state/next-sequence"
_MESSAGE = "/messages/"


@dataclass
class _Fault:
    call: str
    key: str
    skip: int
    effect: str


class _FaultyBackend:
    def __init__(self) -> None:
        self.inner = MemoryChannelStorage()
        self.faults: list[_Fault] = []

    def _due(self, call: str, key: str) -> str | None:
        for index, fault in enumerate(self.faults):
            if fault.call == call and fault.key in key:
                if fault.skip > 0:
                    fault.skip -= 1
                    return None
                return self.faults.pop(index).effect
        return None

    def initialize(self) -> None:
        self.inner.initialize()

    def get(self, namespace: str, key: str) -> StorageRecord | None:
        if self._due("get", key) is not None:
            raise OSError("injected fault")
        return self.inner.get(namespace, key)

    def put(self, value: StoragePut) -> StorageRecord:
        effect = self._due("put", value.key)
        if effect is None:
            return self.inner.put(value)
        if effect == "land_then_refuse":
            self.inner.put(value)
        elif effect in ("supersede", "race"):
            rival = ChannelStore(self.inner, _CHANNEL_ID)
            rival.abandon_pending()
            rival.reserve_append(_request(99, 99), b"rival")
            if effect == "race":
                # The rival moved the revision, so this raises the conflict.
                return self.inner.put(value)
        raise OSError("injected fault")

    def list(
        self,
        namespace: str,
        *,
        prefix: str,
        recursive: bool,
        page_size: int,
        cursor: str | None = None,
    ) -> StoragePage:
        return self.inner.list(
            namespace,
            prefix=prefix,
            recursive=recursive,
            page_size=page_size,
            cursor=cursor,
        )


def _faulty() -> tuple[_FaultyBackend, ChannelStore]:
    backend = _FaultyBackend()
    store = ChannelStore(backend, _CHANNEL_ID)
    store.initialize()
    return backend, store


def _append(store: ChannelStore, byte: int) -> D18Message:
    return store.append(
        _request(byte, byte), bytes([byte]), _CHANNEL_MASTER_KEY, _SIGNING_SECRET_KEY
    )


def _append_error(store: ChannelStore, byte: int) -> ChannelProfileError:
    try:
        _append(store, byte)
    except ChannelProfileError as raised:
        return raised
    raise AssertionError("expected the append to fail")


def _assert_next_append(store: ChannelStore, sequence: int) -> None:
    """The channel is free: the next append takes `sequence` and commits."""
    assert _append(store, 2).sequence == sequence
    assert store.state().pending_header is None


def _pending_sequence(store: ChannelStore) -> int | None:
    header = store.state().pending_header
    return None if header is None else header.sequence


def test_a_failed_message_write_gives_the_reservation_back() -> None:
    backend, store = _faulty()
    backend.faults.append(_Fault("put", _MESSAGE, 0, "refuse"))
    error = _append_error(store, 1)
    assert type(error) is ChannelProfileError and error.code == "storage_error"
    assert _pending_sequence(store) is None
    assert not store.read_messages(0, 10).messages
    # The failed sequence stays consumed.
    _assert_next_append(store, 1)


def test_a_commit_that_cannot_read_the_state_gives_the_reservation_back() -> None:
    backend, store = _faulty()
    # Read 0 is the reservation's; read 1 is the commit's.
    backend.faults.append(_Fault("get", _STATE, 1, "refuse"))
    assert _append_error(store, 1).code == "storage_error"
    _assert_next_append(store, 1)


def test_a_stored_message_is_finished_not_abandoned_when_clearing_fails() -> None:
    for effect in ("refuse", "land_then_refuse"):
        backend, store = _faulty()
        # Put 0 reserves; put 1 clears the pending header.
        backend.faults.append(_Fault("put", _STATE, 1, effect))
        message = _append(store, 1)
        assert store.read_messages(0, 10).messages == (message,)
        assert _pending_sequence(store) is None
        store.acknowledge(_BINARY_RECEIVER_ID, 0)
        _assert_next_append(store, 1)


def test_a_message_write_that_lands_but_reports_failure_is_finished() -> None:
    backend, store = _faulty()
    backend.faults.append(_Fault("put", _MESSAGE, 0, "land_then_refuse"))
    message = _append(store, 1)
    assert store.read_messages(0, 10).messages == (message,)
    _assert_next_append(store, 1)


def test_a_different_pending_header_on_retry_means_success() -> None:
    backend, store = _faulty()
    backend.faults.append(_Fault("put", _STATE, 1, "supersede"))
    message = _append(store, 1)
    assert store.read_messages(0, 10).messages == (message,)
    rival = store.state().pending_header
    assert rival is not None and rival.message_id == _uuid_v7(99)


def test_a_stored_message_that_cannot_be_finished_stays_readable_and_pending() -> None:
    backend, store = _faulty()
    backend.faults += [
        _Fault("put", _STATE, 1, "refuse"),
        _Fault("put", _STATE, 0, "refuse"),
    ]
    error = _append_error(store, 1)
    assert isinstance(error, ReservationNotReleasedError) and error.sequence == 0
    assert _pending_sequence(store) == 0
    assert len(store.read_messages(0, 10).messages) == 1
    # Recovery: clearing the marker loses nothing.
    assert store.abandon_pending() is not None
    assert len(store.read_messages(0, 10).messages) == 1
    _assert_next_append(store, 1)


def test_another_writers_reservation_is_left_alone() -> None:
    backend, store = _faulty()
    backend.faults.append(_Fault("put", _MESSAGE, 0, "supersede"))
    error = _append_error(store, 1)
    assert type(error) is ChannelProfileError and error.code == "storage_error"
    rival = store.state().pending_header
    assert rival is not None and rival.message_id == _uuid_v7(99)
    # And an append that never got a reservation touches nothing.
    assert _append_error(store, 3).code == "pending_append"
    assert store.state().pending_header == rival


def test_a_refused_abandon_reports_both_failures_and_can_be_recovered() -> None:
    backend, store = _faulty()
    backend.faults += [
        _Fault("put", _MESSAGE, 0, "refuse"),
        _Fault("put", _STATE, 1, "refuse"),
    ]
    error = _append_error(store, 1)
    assert isinstance(error, ReservationNotReleasedError)
    assert error.code == "storage_error"
    assert "sequence 0 was not released" in str(error)
    assert isinstance(error.cause, ChannelProfileError)
    assert isinstance(error.release, ChannelProfileError)
    assert error.cause is not error.release
    assert _pending_sequence(store) == 0
    assert store.abandon_pending() is not None
    _assert_next_append(store, 1)


def test_an_unreadable_message_slot_is_not_abandoned() -> None:
    backend, store = _faulty()
    backend.faults += [
        _Fault("put", _MESSAGE, 0, "land_then_refuse"),
        _Fault("get", _MESSAGE, 0, "refuse"),
    ]
    assert isinstance(_append_error(store, 1), ReservationNotReleasedError)
    assert _pending_sequence(store) == 0
    assert len(store.read_messages(0, 10).messages) == 1


def test_a_slot_holding_other_bytes_is_not_abandoned() -> None:
    backend, store = _faulty()
    backend.put(
        StoragePut(
            CHANNEL_STORAGE_NAMESPACE,
            message_record_key(_CHANNEL_ID, 0),
            CHANNEL_MESSAGE_CONTENT_TYPE,
            b"someone else's",
            if_absent=True,
        )
    )
    error = _append_error(store, 1)
    assert isinstance(error, ReservationNotReleasedError)
    assert error.code == "conflicting_record"
    assert isinstance(error.release, ChannelProfileError)
    assert error.release.code == "conflicting_record"
    assert _pending_sequence(store) == 0


# ---------------------------------------------------------------------------
# `abandon_pending_at`, the recovery step for a reservation that was not
# released.  Sequence numbers are never reused, so naming one names exactly one
# reservation: the caller's own, or nothing.
# ---------------------------------------------------------------------------


def _reserve(store: ChannelStore, byte: int) -> int:
    return store.reserve_append(_request(byte, byte), bytes([byte])).sequence


def test_abandoning_at_the_pending_sequence_clears_it() -> None:
    _, store = _faulty()
    assert _reserve(store, 1) == 0
    assert store.abandon_pending_at(0) is True
    assert _pending_sequence(store) is None
    assert store.state().next_sequence == 1
    _assert_next_append(store, 1)


def test_abandoning_at_a_stale_sequence_leaves_the_newer_reservation() -> None:
    _, store = _faulty()
    assert _reserve(store, 1) == 0
    assert store.abandon_pending_at(0) is True
    assert _reserve(store, 3) == 1
    newer = store.state()
    assert store.abandon_pending_at(0) is False
    assert store.state() == newer
    assert _pending_sequence(store) == 1


def test_abandoning_when_nothing_is_pending_does_nothing() -> None:
    _, store = _faulty()
    assert store.abandon_pending_at(0) is False
    assert store.state().next_sequence == 0


def test_a_lost_abandon_race_leaves_the_rivals_reservation() -> None:
    backend, store = _faulty()
    assert _reserve(store, 1) == 0
    backend.faults.append(_Fault("put", _STATE, 0, "race"))
    assert store.abandon_pending_at(0) is False
    assert not backend.faults  # the race really happened
    rival = store.state().pending_header
    assert rival is not None and rival.message_id == _uuid_v7(99)
    assert rival.sequence == 1


_APPEND_SETTLEMENT_TESTS = (
    test_a_failed_message_write_gives_the_reservation_back,
    test_a_commit_that_cannot_read_the_state_gives_the_reservation_back,
    test_a_stored_message_is_finished_not_abandoned_when_clearing_fails,
    test_a_message_write_that_lands_but_reports_failure_is_finished,
    test_a_different_pending_header_on_retry_means_success,
    test_a_stored_message_that_cannot_be_finished_stays_readable_and_pending,
    test_another_writers_reservation_is_left_alone,
    test_a_refused_abandon_reports_both_failures_and_can_be_recovered,
    test_an_unreadable_message_slot_is_not_abandoned,
    test_a_slot_holding_other_bytes_is_not_abandoned,
    test_abandoning_at_the_pending_sequence_clears_it,
    test_abandoning_at_a_stale_sequence_leaves_the_newer_reservation,
    test_abandoning_when_nothing_is_pending_does_nothing,
    test_a_lost_abandon_race_leaves_the_rivals_reservation,
)


def _wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _sanitize_test_id(raw: str) -> str:
    cleaned = re.sub(r"[^A-Za-z0-9._/-]", "_", raw).strip("/")
    return cleaned or "case"


def register_tests(suite: Suite) -> None:
    """Register all D18P fixture tests into ``suite``."""
    suite.add(
        "d18p/test_fixture_provenance_constants_and_closed_error_roster",
        _wrap_test(test_fixture_provenance_constants_and_closed_error_roster),
    )
    suite.add(
        "d18p/test_all_definition_state_cursor_and_storage_key_cases_are_exact",
        _wrap_test(test_all_definition_state_cursor_and_storage_key_cases_are_exact),
    )
    for case in _FIXTURE["codec_negative_cases"]:
        cid = _sanitize_test_id(case["name"])
        suite.add(
            f"d18p/codec_negative/{cid}",
            _wrap_test(
                partial(test_all_malformed_codec_records_map_to_declared_errors, case)
            ),
        )
    suite.add(
        "d18p/test_all_compact_oversize_recipes_are_enforced",
        _wrap_test(test_all_compact_oversize_recipes_are_enforced),
    )
    suite.add(
        "d18p/test_definition_create_is_idempotent_and_conflicts_are_closed",
        _wrap_test(test_definition_create_is_idempotent_and_conflicts_are_closed),
    )
    suite.add(
        "d18p/test_recovery_retry_abandon_gap_paging_and_acknowledgement_trace",
        _wrap_test(test_recovery_retry_abandon_gap_paging_and_acknowledgement_trace),
    )
    suite.add(
        "d18p/test_encrypted_endpoints_independent_cursors_sessions_and_destruction",
        _wrap_test(
            test_encrypted_endpoints_independent_cursors_sessions_and_destruction
        ),
    )
    suite.add(
        "d18p/test_missing_grants_and_corrupt_message_envelopes_fail_closed",
        _wrap_test(test_missing_grants_and_corrupt_message_envelopes_fail_closed),
    )
    suite.add(
        "d18p/test_fixture_originator_public_key_matches_python_crypto",
        _wrap_test(test_fixture_originator_public_key_matches_python_crypto),
    )
    for test in _APPEND_SETTLEMENT_TESTS:
        suite.add(f"d18p/append_settlement/{test.__name__}", _wrap_test(test))


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
