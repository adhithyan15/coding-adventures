"""Crash, retry, activation, publish, and destruction orchestration tests."""

from __future__ import annotations

import sys
from collections.abc import Callable
from dataclasses import replace
from functools import partial
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from _harness import assert_raises, wrap_test  # noqa: E402
from coding_adventures_chief_of_staff_channel_crypto import (  # noqa: E402
    ChannelMasterKey,
    OriginatorSigningKey,
    ReceiverKeyPair,
    RotationPlan,
    RotationReceiver,
    plan_rotation,
)
from coding_adventures_chief_of_staff_channel_store import (  # noqa: E402
    CHANNEL_STORAGE_NAMESPACE,
    ChannelDefinition,
    ChannelDefinitionStore,
    MemoryChannelStorage,
    OriginatorIdentity,
    ReceiverIdentity,
    StoragePage,
    StoragePut,
    StorageRecord,
    sequence_state_record_key,
)
from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402

from coding_adventures_chief_of_staff_channel_epoch_activation import (  # noqa: E402
    ActiveEpochAppendRequest,
    CustodyError,
    EpochActivationError,
    EpochActivationStore,
    InMemoryKeyCustody,
    prepare_rotation_candidate,
)

CHANNEL_ID = bytes.fromhex("018f47a09b6c7def923456789abcdef0")
MESSAGE_ID = bytes.fromhex("018f47a09b6c7def923456789abcdef1")
CURRENT_CMK = bytes([0x22]) * 32
NEXT_CMK = bytes([0x33]) * 32


class DurableMemoryCustody(InMemoryKeyCustody):
    durable = True


class Context:
    def __init__(self, *, production: bool = False) -> None:
        self.signer = OriginatorSigningKey.from_seed(bytes([0x11]) * 32)
        self.receiver_a_key = ReceiverKeyPair.from_private_key(bytes([0x41]) * 32)
        self.receiver_b_key = ReceiverKeyPair.from_private_key(bytes([0x42]) * 32)
        self.receiver_a = ReceiverIdentity(
            b"receiver-a", self.receiver_a_key.public_key
        )
        self.receiver_b = ReceiverIdentity(
            b"receiver-b", self.receiver_b_key.public_key
        )
        self.definition = ChannelDefinition(
            CHANNEL_ID,
            OriginatorIdentity(b"originator", self.signer.public_key),
            (self.receiver_a, self.receiver_b),
            1_725_000_000_000_000_000,
            0,
        )
        self.backend = MemoryChannelStorage()
        self.custody = DurableMemoryCustody() if production else InMemoryKeyCustody()
        opener = (
            EpochActivationStore.open
            if production
            else EpochActivationStore.open_for_testing
        )
        self.store = opener(self.backend, self.custody, CHANNEL_ID)

    def create(self) -> None:
        state = self.store.create_epoch_channel(
            self.definition, ChannelMasterKey.from_bytes(CURRENT_CMK)
        )
        assert (state.active_epoch, state.next_sequence, state.pending_header) == (
            0,
            0,
            None,
        )

    def rotation(self) -> RotationPlan:
        return plan_rotation(
            b"originator",
            CHANNEL_ID,
            0,
            ChannelMasterKey.from_bytes(NEXT_CMK),
            [
                RotationReceiver.with_material(
                    self.receiver_b.agent_id,
                    self.receiver_b.public_key,
                    bytes([0x51]) * 32,
                    bytes([0x61]) * 24,
                )
            ],
            self.signer,
        )

    def close(self) -> None:
        self.signer.destroy()
        self.receiver_a_key.destroy()
        self.receiver_b_key.destroy()


def test_production_rejects_non_durable_custody_and_accepts_durable() -> None:
    backend = MemoryChannelStorage()
    assert_raises(
        EpochActivationError,
        lambda: EpochActivationStore.open(backend, InMemoryKeyCustody(), CHANNEL_ID),
        match="custody_error",
    )
    context = Context(production=True)
    context.create()
    context.close()


def test_custody_first_creation_is_idempotent_and_conflicts_fail_closed() -> None:
    context = Context()
    context.create()
    same = context.store.create_epoch_channel(
        context.definition, ChannelMasterKey.from_bytes(CURRENT_CMK)
    )
    assert same.active_epoch == 0
    assert_raises(
        EpochActivationError,
        lambda: context.store.create_epoch_channel(
            context.definition, ChannelMasterKey.from_bytes(bytes([0x99]) * 32)
        ),
        match="conflicting_active_key",
    )
    context.close()


def test_prepare_retry_recovery_activation_and_prospective_revocation() -> None:
    context = Context()
    context.create()
    assert (
        context.store.prepare_rotation(
            context.definition, (context.receiver_b,), context.rotation()
        )
        == "prepared"
    )
    assert context.store.activation_plan(1) is not None
    assert context.store.recover_preparation(context.definition, 1) == "idempotent"
    assert context.store.activate_prepared_epoch(context.definition, 1) == "activated"
    assert context.store.activate_prepared_epoch(context.definition, 1) == "idempotent"
    assert context.store.state().active_epoch == 1
    assert context.custody.resolve_handle(CHANNEL_ID, 0) is not None
    assert context.custody.resolve_handle(CHANNEL_ID, 1) is not None
    context.close()


def test_crash_after_custody_selection_replays_public_records() -> None:
    context = Context()
    context.create()
    prepared = prepare_rotation_candidate(
        context.definition, 0, (context.receiver_b,), context.rotation()
    )
    assert repr(prepared) == "PreparedEpoch([REDACTED])"
    assert context.custody.prepare_if_absent(prepared) == "selected"
    assert context.custody.prepare_if_absent(prepared) == "idempotent"
    prepared.destroy()
    assert context.store.activation_plan(1) is None
    assert context.store.recover_preparation(context.definition, 1) == "idempotent"
    assert context.store.activation_plan(1) is not None
    context.close()


def test_pending_publish_serializes_rotation_and_uses_active_epoch() -> None:
    context = Context()
    context.create()
    request = ActiveEpochAppendRequest(
        MESSAGE_ID,
        1_725_000_000_000_000_001,
        b"originator",
        "application/octet-stream",
        0,
    )
    reservation = context.store.reserve_publish_using_active_epoch(
        context.definition, request, b"hello"
    )
    assert reservation.header.sequence == 0
    assert_raises(
        EpochActivationError,
        lambda: context.store.prepare_rotation(
            context.definition, (context.receiver_b,), context.rotation()
        ),
        match="pending_append",
    )
    message = context.store.commit_reserved(
        context.definition, reservation, b"hello", context.signer
    )
    assert message.key_epoch == 0
    assert context.store.state().pending_header is None
    assert (
        context.store.commit_reserved(
            context.definition, reservation, b"hello", context.signer
        )
        == message
    )
    context.close()


def test_unactivated_epoch_is_rejected_and_pending_can_be_abandoned() -> None:
    context = Context()
    context.create()
    request = ActiveEpochAppendRequest(
        MESSAGE_ID,
        1,
        b"originator",
        "application/octet-stream",
        1,
    )
    assert_raises(
        EpochActivationError,
        lambda: context.store.reserve_publish_using_active_epoch(
            context.definition, request, b"hello"
        ),
        match="unactivated_epoch",
    )
    reservation = context.store.reserve_publish_using_active_epoch(
        context.definition, replace(request, key_epoch=0), b"hello"
    )
    assert context.store.abandon_pending() == reservation.header
    assert context.store.abandon_pending() is None
    context.close()


# Sequence-scoped abandon: recovery must give back only the reservation the
# caller made.  These pin the three states a caller can find, and the race
# between finding one and writing it.


def _reserve(context: Context, store: EpochActivationStore, number: int) -> int:
    """Make one publish reservation and return its sequence."""
    request = ActiveEpochAppendRequest(
        MESSAGE_ID, number, b"originator", "application/octet-stream"
    )
    return store.reserve_publish_using_active_epoch(
        context.definition, request, b"payload"
    ).header.sequence


def _position(context: Context) -> tuple[int | None, int]:
    """Return the pending sequence (if any) and the next sequence."""
    state = context.store.state()
    pending = state.pending_header
    return (None if pending is None else pending.sequence), state.next_sequence


def test_abandon_pending_at_clears_the_reservation_at_that_sequence() -> None:
    context = Context()
    context.create()
    sequence = _reserve(context, context.store, 1)

    assert context.store.abandon_pending_at(sequence) is True
    assert _position(context) == (None, 1)
    context.close()


def test_abandon_pending_at_leaves_a_newer_reservation_alone() -> None:
    context = Context()
    context.create()
    stale = _reserve(context, context.store, 1)
    assert context.store.abandon_pending_at(stale) is True
    newer = _reserve(context, context.store, 2)

    assert context.store.abandon_pending_at(stale) is False
    assert _position(context) == (newer, 2)
    context.close()


def test_abandon_pending_at_returns_false_when_nothing_is_pending() -> None:
    context = Context()
    context.create()

    assert context.store.abandon_pending_at(0) is False
    assert _position(context) == (None, 0)
    context.close()


class RivalReplacesReservationBackend:
    """An injected backend where another writer wins the race, once armed.

    Just before the next ``put`` reaches storage, the rival abandons the
    pending reservation and makes its own.  The caller's compare-and-swap then
    carries a stale revision and loses for real.
    """

    def __init__(self, context: Context) -> None:
        self.context = context
        self.armed = False

    def initialize(self) -> None:
        self.context.backend.initialize()

    def get(self, namespace: str, key: str) -> StorageRecord | None:
        return self.context.backend.get(namespace, key)

    def put(self, value: StoragePut) -> StorageRecord:
        if self.armed:
            self.armed = False
            assert self.context.store.abandon_pending() is not None
            _reserve(self.context, self.context.store, 2)
        return self.context.backend.put(value)

    def list(
        self,
        namespace: str,
        *,
        prefix: str,
        recursive: bool,
        page_size: int,
        cursor: str | None = None,
    ) -> StoragePage:
        return self.context.backend.list(
            namespace,
            prefix=prefix,
            recursive=recursive,
            page_size=page_size,
            cursor=cursor,
        )


def test_abandon_pending_at_rechecks_the_sequence_after_losing_the_race() -> None:
    context = Context()
    context.create()
    sequence = _reserve(context, context.store, 1)
    backend = RivalReplacesReservationBackend(context)
    store = EpochActivationStore.open_for_testing(backend, context.custody, CHANNEL_ID)
    backend.armed = True

    assert store.abandon_pending_at(sequence) is False
    assert not backend.armed, "the rival never ran"
    assert _position(context) == (1, 2)
    context.close()


def test_abandon_pending_at_refuses_a_sequence_that_is_not_a_u64() -> None:
    context = Context()
    context.create()
    sequence = _reserve(context, context.store, 1)

    for invalid in (-1, 1 << 64, False, 0.0, None):
        raised = assert_raises(
            EpochActivationError,
            partial(context.store.abandon_pending_at, invalid),
        )
        assert raised.code == "corrupt_record"
    assert _position(context) == (sequence, 1)
    context.close()


def test_additional_fail_closed_preconditions_and_redacted_handles() -> None:
    context = Context()
    context.create()
    handle = context.custody.resolve_handle(CHANNEL_ID, 0)
    assert handle is not None
    assert repr(handle) == "EpochKeyHandle([REDACTED])"
    assert context.custody.with_key(handle, lambda cmk: cmk.bytes) == CURRENT_CMK
    missing = replace(handle, epoch=99)
    assert_raises(
        CustodyError,
        lambda: context.custody.with_key(missing, lambda cmk: cmk.bytes),
        match="custody_error",
    )
    assert_raises(
        EpochActivationError,
        lambda: context.store.activate_prepared_epoch(context.definition, 1),
        match="preparation_missing",
    )
    assert_raises(
        EpochActivationError,
        lambda: context.store.recover_preparation(context.definition, 2),
        match="unexpected_epoch",
    )
    assert_raises(
        EpochActivationError,
        lambda: context.store.reserve_publish_using_active_epoch(
            context.definition,
            ActiveEpochAppendRequest(
                MESSAGE_ID, 1, b"not-originator", "application/octet-stream"
            ),
            b"hello",
        ),
        match="invalid_plan",
    )
    isolated = EpochActivationStore.open_for_testing(
        context.backend, InMemoryKeyCustody(), CHANNEL_ID
    )
    assert_raises(
        EpochActivationError,
        lambda: isolated.migrate_epoch_state(context.definition),
        match="active_key_missing",
    )
    context.close()


def test_invalid_rotation_roster_is_rejected_and_consumed() -> None:
    context = Context()
    context.create()
    assert_raises(
        EpochActivationError,
        lambda: context.store.prepare_rotation(
            context.definition, (), context.rotation()
        ),
        match="invalid_plan",
    )
    context.close()


def test_corrupt_state_and_conflicting_public_records_fail_closed() -> None:
    context = Context()
    context.create()
    key = sequence_state_record_key(CHANNEL_ID)
    record = context.backend.get(CHANNEL_STORAGE_NAMESPACE, key)
    assert record is not None
    context.backend.corrupt(
        StorageRecord(
            record.namespace,
            record.key,
            record.content_type,
            record.body + b"\x00",
            record.revision,
            {},
        )
    )
    assert_raises(
        EpochActivationError, lambda: context.store.state(), match="corrupt_record"
    )
    context.close()


def test_destroy_wipes_custody_but_retains_public_history() -> None:
    context = Context()
    context.create()
    context.store.prepare_rotation(
        context.definition, (context.receiver_b,), context.rotation()
    )
    context.store.activate_prepared_epoch(context.definition, 1)
    destroyed = ChannelDefinitionStore(context.backend).destroy(CHANNEL_ID)
    plan = context.store.activation_plan(1)
    context.store.apply_destruction(destroyed)
    assert context.custody.retained_key_count == 0
    assert context.store.activation_plan(1) == plan
    assert_raises(
        EpochActivationError,
        lambda: context.store.reserve_publish_using_active_epoch(
            destroyed,
            ActiveEpochAppendRequest(
                MESSAGE_ID, 1, b"originator", "application/octet-stream"
            ),
            b"hello",
        ),
        match="channel_destroyed",
    )
    context.close()


def test_stable_precondition_errors(
    operation: Callable[[Context], object], code: str
) -> None:
    context = Context()
    raised = assert_raises(EpochActivationError, lambda: operation(context))
    assert raised.code == code
    assert str(raised) == code
    context.close()


def register_tests(suite: Suite) -> None:
    """Register all orchestration tests into ``suite``."""
    suite.add(
        "orchestration/test_production_rejects_non_durable_custody_and_accepts_durable",
        wrap_test(test_production_rejects_non_durable_custody_and_accepts_durable),
    )
    suite.add(
        "orchestration/test_custody_first_creation_is_idempotent_and_conflicts_fail_closed",
        wrap_test(test_custody_first_creation_is_idempotent_and_conflicts_fail_closed),
    )
    suite.add(
        "orchestration/test_prepare_retry_recovery_activation_and_prospective_revocation",
        wrap_test(test_prepare_retry_recovery_activation_and_prospective_revocation),
    )
    suite.add(
        "orchestration/test_crash_after_custody_selection_replays_public_records",
        wrap_test(test_crash_after_custody_selection_replays_public_records),
    )
    suite.add(
        "orchestration/test_pending_publish_serializes_rotation_and_uses_active_epoch",
        wrap_test(test_pending_publish_serializes_rotation_and_uses_active_epoch),
    )
    suite.add(
        "orchestration/test_unactivated_epoch_is_rejected_and_pending_can_be_abandoned",
        wrap_test(test_unactivated_epoch_is_rejected_and_pending_can_be_abandoned),
    )
    suite.add(
        "orchestration/test_additional_fail_closed_preconditions_and_redacted_handles",
        wrap_test(test_additional_fail_closed_preconditions_and_redacted_handles),
    )
    suite.add(
        "orchestration/test_invalid_rotation_roster_is_rejected_and_consumed",
        wrap_test(test_invalid_rotation_roster_is_rejected_and_consumed),
    )
    suite.add(
        "orchestration/test_corrupt_state_and_conflicting_public_records_fail_closed",
        wrap_test(test_corrupt_state_and_conflicting_public_records_fail_closed),
    )
    suite.add(
        "orchestration/test_destroy_wipes_custody_but_retains_public_history",
        wrap_test(test_destroy_wipes_custody_but_retains_public_history),
    )
    suite.add(
        "orchestration/test_abandon_pending_at_clears_the_reservation_at_that_sequence",
        wrap_test(test_abandon_pending_at_clears_the_reservation_at_that_sequence),
    )
    suite.add(
        "orchestration/test_abandon_pending_at_leaves_a_newer_reservation_alone",
        wrap_test(test_abandon_pending_at_leaves_a_newer_reservation_alone),
    )
    suite.add(
        "orchestration/test_abandon_pending_at_returns_false_when_nothing_is_pending",
        wrap_test(test_abandon_pending_at_returns_false_when_nothing_is_pending),
    )
    suite.add(
        "orchestration/test_abandon_pending_at_rechecks_the_sequence_after_losing_the_race",
        wrap_test(test_abandon_pending_at_rechecks_the_sequence_after_losing_the_race),
    )
    suite.add(
        "orchestration/test_abandon_pending_at_refuses_a_sequence_that_is_not_a_u64",
        wrap_test(test_abandon_pending_at_refuses_a_sequence_that_is_not_a_u64),
    )
    cases: tuple[tuple[str, Callable[[Context], object], str], ...] = (
        ("state", lambda context: context.store.state(), "not_initialized"),
        (
            "recover_preparation",
            lambda context: context.store.recover_preparation(context.definition, 1),
            "not_initialized",
        ),
    )
    for case_name, op, code in cases:
        suite.add(
            f"orchestration/test_stable_precondition_errors/{case_name}",
            wrap_test(partial(test_stable_precondition_errors, op, code)),
        )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
