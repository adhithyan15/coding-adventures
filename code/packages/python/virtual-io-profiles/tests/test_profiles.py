from __future__ import annotations

import re
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager
from typing import Any, TypeVar

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from virtual_io_profiles import (
    CompletionState,
    ReadinessDescriptor,
    ReadinessState,
    RequestRecord,
    VirtualCompletionProfile,
    VirtualReadinessProfile,
)

_F = TypeVar("_F", bound=Callable[..., Any])


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def _parametrize(
    argnames: str | Sequence[str],
    argvalues: Sequence[Any],
) -> Callable[[_F], _F]:
    def _decorator(fn: _F) -> _F:
        names = (
            [n.strip() for n in argnames.split(",")]
            if isinstance(argnames, str)
            else list(argnames)
        )
        fn._param_spec = (names, list(argvalues))  # type: ignore[attr-defined]
        return fn

    return _decorator

MAX_TIME = 9_007_199_254_740_991


def _effects(result: Any) -> list[dict[str, object]]:
    return [
        {"kind": effect.kind, "data": effect.to_json()} for effect in result.effects
    ]


@_parametrize(
    "profile",
    [VirtualReadinessProfile(), VirtualCompletionProfile()],
)
def test_exact_empty_clock_tick_is_a_virtual_noop(profile: Any) -> None:
    state = profile.initial_state()
    reduction = profile.apply(state, "clock.tick", {})
    assert reduction.state is state
    assert reduction.effects == ()

    for malformed in ({"to": 1}, {"now": 1}, [], None):
        with _raises(ValueError):
            profile.apply(state, "clock.tick", malformed)


def test_readiness_state_is_immutable_and_semantic_rejection_is_atomic() -> None:
    profile = VirtualReadinessProfile()
    initial = profile.initial_state()
    opened = profile.apply(
        initial,
        "descriptor.open",
        {"id": "sock-a", "interest": ["read"], "writable": False},
    )
    assert opened.state is not initial
    assert initial == ReadinessState(())

    rejected = profile.apply(
        opened.state,
        "read.consume",
        {"id": "sock-a", "bytes": 1},
    )
    assert rejected.state is opened.state
    assert _effects(rejected) == [
        {
            "kind": "io.rejected",
            "data": {
                "operation": "read.consume",
                "reason": "insufficient-readable-bytes",
            },
        }
    ]
    assert opened.state.to_json() == {
        "descriptors": [
            {
                "id": "sock-a",
                "interest": ["read"],
                "readableBytes": 0,
                "writable": False,
            }
        ]
    }


def test_readiness_repeats_until_consumed_then_reopens_cleanly() -> None:
    profile = VirtualReadinessProfile()
    state = profile.initial_state()
    state = profile.apply(
        state,
        "descriptor.open",
        {"id": "sock-z", "interest": ["read"], "writable": False},
    ).state
    state = profile.apply(state, "readiness.inject", {"id": "sock-z", "bytes": 2}).state
    first = profile.apply(state, "readiness.poll", {"maxEvents": 1})
    second = profile.apply(state, "readiness.poll", {"maxEvents": 1})
    assert (
        _effects(first)
        == _effects(second)
        == [
            {
                "kind": "io.ready",
                "data": {"id": "sock-z", "events": ["readable"]},
            }
        ]
    )

    consumed = profile.apply(state, "read.consume", {"id": "sock-z", "bytes": 2})
    assert consumed.state.descriptors[0].readable_bytes == 0
    assert _effects(
        profile.apply(consumed.state, "readiness.poll", {"maxEvents": 1})
    ) == [{"kind": "io.poll.empty", "data": {}}]
    closed = profile.apply(consumed.state, "descriptor.close", {"id": "sock-z"})
    reopened = profile.apply(
        closed.state,
        "descriptor.open",
        {"id": "sock-z", "interest": ["write"], "writable": False},
    )
    assert reopened.state.to_json() == {
        "descriptors": [
            {
                "id": "sock-z",
                "interest": ["write"],
                "readableBytes": 0,
                "writable": False,
            }
        ]
    }


def test_readiness_cap_sort_and_invalid_open_are_staged() -> None:
    profile = VirtualReadinessProfile()
    state = profile.initial_state()
    for identifier in ("sock-c", "sock-a", "sock-b"):
        state = profile.apply(
            state,
            "descriptor.open",
            {"id": identifier, "interest": ["write"], "writable": True},
        ).state
    assert [item.id for item in state.descriptors] == ["sock-a", "sock-b", "sock-c"]
    limited = profile.apply(state, "readiness.poll", {"maxEvents": 2})
    assert [effect.to_json()["id"] for effect in limited.effects] == [
        "sock-a",
        "sock-b",
    ]
    duplicate = profile.apply(
        state,
        "descriptor.open",
        {"id": "sock-a", "interest": ["read"], "writable": True},
    )
    assert duplicate.state is state
    assert _effects(duplicate)[0]["data"]["reason"] == "duplicate-descriptor"
    bad_limit = profile.apply(state, "readiness.poll", {"maxEvents": 17})
    assert bad_limit.state is state
    assert _effects(bad_limit)[0]["data"]["reason"] == "event-limit"


def test_readiness_byte_overflow_and_unknown_descriptor_do_not_mutate() -> None:
    profile = VirtualReadinessProfile()
    state = profile.apply(
        profile.initial_state(),
        "descriptor.open",
        {"id": "sock-a", "interest": ["read"], "writable": False},
    ).state
    state = profile.apply(
        state, "readiness.inject", {"id": "sock-a", "bytes": 1_048_576}
    ).state
    overflow = profile.apply(state, "readiness.inject", {"id": "sock-a", "bytes": 1})
    unknown = profile.apply(state, "read.consume", {"id": "missing", "bytes": 0})
    assert overflow.state is state
    assert _effects(overflow)[0]["data"]["reason"] == "byte-limit"
    assert unknown.state is state
    assert _effects(unknown)[0]["data"]["reason"] == "unknown-descriptor"


def test_readiness_unknown_updates_zero_bytes_and_close_drop_state() -> None:
    profile = VirtualReadinessProfile()
    state = profile.initial_state()
    for kind, data in (
        ("readiness.inject", {"id": "missing", "bytes": 0}),
        ("readiness.set-writable", {"id": "missing", "writable": True}),
        ("read.consume", {"id": "missing", "bytes": 0}),
        ("descriptor.close", {"id": "missing"}),
    ):
        result = profile.apply(state, kind, data)
        assert result.state is state
        assert _effects(result)[0]["data"]["reason"] == "unknown-descriptor"

    opened = profile.apply(
        state,
        "descriptor.open",
        {"id": "sock-a", "interest": ["read", "write"], "writable": True},
    ).state
    injected = profile.apply(opened, "readiness.inject", {"id": "sock-a", "bytes": 0})
    assert injected.state.descriptors[0].readable_bytes == 0
    zero = profile.apply(injected.state, "read.consume", {"id": "sock-a", "bytes": 0})
    assert zero.state.descriptors[0].readable_bytes == 0
    assert _effects(zero)[0]["data"] == {
        "id": "sock-a",
        "bytes": 0,
        "bytesRemaining": 0,
    }
    closed = profile.apply(
        profile.apply(
            zero.state, "readiness.inject", {"id": "sock-a", "bytes": 1}
        ).state,
        "descriptor.close",
        {"id": "sock-a"},
    )
    assert closed.state.descriptors == ()


def test_readiness_descriptor_capacity_and_mutable_internal_state_reject() -> None:
    profile = VirtualReadinessProfile()
    state = profile.initial_state()
    for index in range(32):
        state = profile.apply(
            state,
            "descriptor.open",
            {
                "id": f"sock-{index:02d}",
                "interest": ["read"],
                "writable": False,
            },
        ).state
    full = profile.apply(
        state,
        "descriptor.open",
        {"id": "sock-32", "interest": ["read"], "writable": False},
    )
    assert full.state is state
    assert _effects(full)[0]["data"]["reason"] == "descriptor-limit"
    invalid_states = (
        object(),
        ReadinessState([]),  # type: ignore[arg-type]
        ReadinessState((ReadinessDescriptor("bad", ("read",), True, False),)),
        ReadinessState((ReadinessDescriptor("bad", ["read"], 0, False),)),  # type: ignore[arg-type]
        ReadinessState(
            (
                ReadinessDescriptor("z", ("read",), 0, False),
                ReadinessDescriptor("a", ("read",), 0, False),
            )
        ),
    )
    for invalid in invalid_states:
        with _raises(ValueError):
            profile.apply(invalid, "readiness.poll", {"maxEvents": 1})  # type: ignore[arg-type]


def test_readiness_set_writable_and_invalid_boolean_are_explicit() -> None:
    profile = VirtualReadinessProfile()
    state = profile.apply(
        profile.initial_state(),
        "descriptor.open",
        {"id": "sock-a", "interest": ["write"], "writable": False},
    ).state
    changed = profile.apply(
        state, "readiness.set-writable", {"id": "sock-a", "writable": True}
    )
    assert changed.state.descriptors[0].writable is True
    assert _effects(changed)[0]["kind"] == "readiness.writable-set"
    with _raises(ValueError):
        profile.apply(
            state,
            "descriptor.open",
            {"id": "sock-b", "interest": ["read"], "writable": 1},
        )


@_parametrize(
    "kind,data",
    [
        ("read.consume", {"id": "sock-a", "bytes": True}),
        ("read.consume", {"id": "sock-a", "bytes": -1}),
        ("read.consume", {"id": "sock-a", "bytes": 1, "extra": 1}),
        (
            "descriptor.open",
            {"id": "not valid", "interest": ["read"], "writable": False},
        ),
        (
            "descriptor.open",
            {"id": "sock-a", "interest": ["write", "read"], "writable": False},
        ),
        ("unrecognized", {}),
    ],
)
def test_readiness_malformed_inputs_raise_without_touching_state(
    kind: str, data: dict[str, object]
) -> None:
    profile = VirtualReadinessProfile()
    state = profile.initial_state()
    with _raises(ValueError):
        profile.apply(state, kind, data)
    assert state == ReadinessState(())


def test_readiness_state_boundary_validation() -> None:
    state = ReadinessState.from_json(
        {
            "descriptors": [
                {
                    "id": "sock-a",
                    "interest": ["read"],
                    "readableBytes": 1.0,
                    "writable": False,
                }
            ]
        }
    )
    assert state.descriptors[0].readable_bytes == 1
    with _raises(ValueError):
        ReadinessState.from_json({"descriptors": [], "extra": []})
    with _raises(ValueError):
        ReadinessState.from_json(
            {
                "descriptors": [
                    {
                        "id": "sock-a",
                        "interest": ["read", "write", "read"],
                        "readableBytes": 0,
                        "writable": False,
                    }
                ]
            }
        )


def test_completion_waits_for_advance_orders_ties_and_dequeues_once() -> None:
    profile = VirtualCompletionProfile()
    state = profile.apply(
        profile.initial_state(), "descriptor.open", {"id": "device-a"}
    ).state
    for identifier, operation, amount in (
        ("req-b", "read", 5),
        ("req-a", "write", 2),
    ):
        state = profile.apply(
            state,
            "request.submit",
            {
                "id": identifier,
                "descriptor": "device-a",
                "operation": operation,
                "delay": 2,
                "resultBytes": amount,
            },
        ).state
    empty = profile.apply(state, "completion.dequeue", {"maxItems": 2})
    assert _effects(empty) == [{"kind": "io.completion.empty", "data": {}}]
    advanced = profile.apply(state, "clock.advance", {"to": 2})
    assert [effect.kind for effect in advanced.effects] == [
        "clock.advanced",
        "io.completion-enqueued",
        "io.completion-enqueued",
    ]
    assert [item.id for item in advanced.state.completions] == ["req-a", "req-b"]
    first = profile.apply(advanced.state, "completion.dequeue", {"maxItems": 1})
    assert _effects(first) == [
        {
            "kind": "io.completion-dequeued",
            "data": {
                "id": "req-a",
                "descriptor": "device-a",
                "operation": "write",
                "resultBytes": 2,
            },
        }
    ]
    second = profile.apply(first.state, "completion.dequeue", {"maxItems": 1})
    assert second.state.completions == ()
    assert second.state.issued_requests == ("req-a", "req-b")


def test_completion_cancel_reversal_and_close_reopen_are_atomic() -> None:
    profile = VirtualCompletionProfile()
    state = profile.apply(
        profile.initial_state(), "descriptor.open", {"id": "dev-a"}
    ).state
    state = profile.apply(
        state,
        "request.submit",
        {
            "id": "req-a",
            "descriptor": "dev-a",
            "operation": "read",
            "delay": 3,
            "resultBytes": 7,
        },
    ).state
    busy = profile.apply(state, "descriptor.close", {"id": "dev-a"})
    assert busy.state is state
    assert _effects(busy)[0]["data"]["reason"] == "descriptor-busy"
    cancelled = profile.apply(state, "request.cancel", {"id": "req-a"})
    assert cancelled.state.pending == ()
    assert cancelled.state.issued_requests == ("req-a",)
    missing_cancel = profile.apply(cancelled.state, "request.cancel", {"id": "req-a"})
    assert missing_cancel.state is cancelled.state
    assert _effects(missing_cancel)[0]["data"]["reason"] == "request-not-pending"

    advanced = profile.apply(cancelled.state, "clock.advance", {"to": 4})
    assert [effect.kind for effect in advanced.effects] == ["clock.advanced"]
    reverse = profile.apply(advanced.state, "clock.advance", {"to": 3})
    assert reverse.state is advanced.state
    assert _effects(reverse)[0]["data"]["reason"] == "time-reversal"
    closed = profile.apply(advanced.state, "descriptor.close", {"id": "dev-a"})
    reopened = profile.apply(closed.state, "descriptor.open", {"id": "dev-a"})
    assert reopened.state.descriptors[0].id == "dev-a"
    assert reopened.state.issued_requests == ("req-a",)


def test_completion_overflow_unknown_duplicate_and_limit_rejections_are_atomic() -> (
    None
):
    profile = VirtualCompletionProfile()
    initial = profile.initial_state()
    unknown = profile.apply(
        initial,
        "request.submit",
        {
            "id": "req-a",
            "descriptor": "missing",
            "operation": "read",
            "delay": 1,
            "resultBytes": 0,
        },
    )
    assert unknown.state is initial
    assert _effects(unknown)[0]["data"]["reason"] == "unknown-descriptor"

    state = profile.apply(initial, "descriptor.open", {"id": "dev-a"}).state
    state = profile.apply(state, "clock.advance", {"to": MAX_TIME}).state
    overflow = profile.apply(
        state,
        "request.submit",
        {
            "id": "req-a",
            "descriptor": "dev-a",
            "operation": "read",
            "delay": 1,
            "resultBytes": 0,
        },
    )
    assert overflow.state is state
    assert _effects(overflow)[0]["data"]["reason"] == "time-overflow"

    state = profile.initial_state()
    state = profile.apply(state, "descriptor.open", {"id": "dev-a"}).state
    for index in range(128):
        state = profile.apply(
            state,
            "request.submit",
            {
                "id": f"req-{index:03d}",
                "descriptor": "dev-a",
                "operation": "read",
                "delay": 1,
                "resultBytes": 0,
            },
        ).state
    full = profile.apply(
        state,
        "request.submit",
        {
            "id": "req-overflow",
            "descriptor": "dev-a",
            "operation": "read",
            "delay": 1,
            "resultBytes": 0,
        },
    )
    duplicate = profile.apply(
        state,
        "request.submit",
        {
            "id": "req-000",
            "descriptor": "missing",
            "operation": "read",
            "delay": 1,
            "resultBytes": 0,
        },
    )
    assert full.state is state
    assert _effects(full)[0]["data"]["reason"] == "request-limit"
    assert duplicate.state is state
    assert _effects(duplicate)[0]["data"]["reason"] == "duplicate-request"


def test_completion_state_boundary_checks_order_and_exact_shape() -> None:
    base = {
        "now": 1,
        "descriptors": [{"id": "dev-a"}],
        "issuedRequests": ["req-a", "req-b"],
        "pending": [],
        "completions": [
            {
                "id": "req-a",
                "descriptor": "dev-a",
                "operation": "read",
                "dueAt": 1,
                "resultBytes": 0,
            },
            {
                "id": "req-b",
                "descriptor": "dev-a",
                "operation": "write",
                "dueAt": 1,
                "resultBytes": 1,
            },
        ],
    }
    state = CompletionState.from_json(base)
    assert [item.id for item in state.completions] == ["req-a", "req-b"]
    assert state.to_json()["completions"][0]["id"] == "req-a"
    duplicate_id = {**base, "issuedRequests": ["req-a", "req-a"]}
    bad_order = {**base, "completions": list(reversed(base["completions"]))}
    wrong_descriptor = {
        **base,
        "pending": [
            {
                "id": "req-a",
                "descriptor": "closed",
                "operation": "read",
                "dueAt": 2,
                "resultBytes": 0,
            }
        ],
        "completions": [],
    }
    for invalid in (duplicate_id, bad_order, wrong_descriptor, {**base, "extra": 1}):
        with _raises(ValueError):
            CompletionState.from_json(invalid)


def test_completion_descriptor_capacity_and_open_precedence() -> None:
    profile = VirtualCompletionProfile()
    state = profile.initial_state()
    for index in range(32):
        state = profile.apply(
            state, "descriptor.open", {"id": f"dev-{index:02d}"}
        ).state
    duplicate_at_capacity = profile.apply(state, "descriptor.open", {"id": "dev-00"})
    capacity = profile.apply(state, "descriptor.open", {"id": "dev-extra"})
    assert (
        _effects(duplicate_at_capacity)[0]["data"]["reason"] == "duplicate-descriptor"
    )
    assert _effects(capacity)[0]["data"]["reason"] == "descriptor-limit"
    assert duplicate_at_capacity.state is state and capacity.state is state


def test_completion_invalid_shapes_and_dequeue_limits_fail_without_mutation() -> None:
    profile = VirtualCompletionProfile()
    state = profile.initial_state()
    for kind, data in (
        ("request.submit", {"id": "req-a", "descriptor": "dev-a"}),
        (
            "request.submit",
            {
                "id": "req-a",
                "descriptor": "dev-a",
                "operation": "read",
                "delay": 0,
                "resultBytes": 0,
            },
        ),
        ("clock.advance", {"to": True}),
        ("unknown", {}),
    ):
        with _raises(ValueError):
            profile.apply(state, kind, data)
    bad_dequeue = profile.apply(state, "completion.dequeue", {"maxItems": 0})
    assert bad_dequeue.state is state
    assert _effects(bad_dequeue)[0]["data"]["reason"] == "completion-limit"


def test_completion_boundary_rejects_mutable_and_impossible_records() -> None:
    profile = VirtualCompletionProfile()
    valid = CompletionState(1, (), (), (), ())
    invalid_states = (
        object(),
        CompletionState(1, [], (), (), ()),  # type: ignore[arg-type]
        CompletionState(1, ("dev-a",), (), (), ()),  # type: ignore[arg-type]
        CompletionState(1, (), ("req-a", "req-a"), (), ()),
        CompletionState(1, (), (), ("not-a-record",), ()),  # type: ignore[arg-type]
        CompletionState(
            1, (), (), (), (RequestRecord("req-a", "dev-a", "read", 1, 0),)
        ),
        CompletionState(
            1, (), (), (RequestRecord("req-a", "dev-a", "read", 2, 0),), ()
        ),
        CompletionState(
            1, (), (), (RequestRecord("req-a", "dev-a", "read", 1, 0),), ()
        ),
    )
    for invalid in invalid_states:
        with _raises(ValueError):
            profile.apply(invalid, "clock.advance", {"to": 2})  # type: ignore[arg-type]
    assert valid == CompletionState.from_json(valid.to_json())


def _wrap(fn: Callable[..., None], kwargs: dict[str, Any]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn(**kwargs)
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all virtual I/O profile tests into a deterministic ``Suite``."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if not (name.startswith("test_") and callable(obj)):
            continue
        spec = getattr(obj, "_param_spec", None)
        if spec is not None:
            names, values = spec
            for idx, raw_vals in enumerate(values):
                if len(names) == 1:
                    kwargs = {names[0]: raw_vals}
                    label = getattr(raw_vals, "profile_id", None) or type(raw_vals).__name__
                    suffix = f"{idx}_{label}"
                else:
                    kwargs = dict(zip(names, raw_vals, strict=True))
                    suffix = f"{idx}_{raw_vals[0]}"
                suite.add(f"{name}.{suffix}", _wrap(obj, kwargs))
        else:
            suite.add(name, _wrap(obj, {}))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
