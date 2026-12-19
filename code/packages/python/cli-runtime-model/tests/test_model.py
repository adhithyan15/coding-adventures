from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    expect,
    run_main,
)

from cli_runtime_model import (
    CLI_BOOLEAN,
    CLI_CHAR,
    CLI_INT32,
    CLI_INT64,
    CLI_NATIVE_INT,
    CLI_OBJECT,
    CLI_STRING,
    CLI_VOID,
    CliCallKind,
    CliEvaluationStack,
    CliExceptionClauseKind,
    CliExceptionHandler,
    CliFieldDescriptor,
    CliMethodDescriptor,
    CliMethodSignature,
    CliRuntimeModelError,
    CliTokenTable,
    CliType,
    CliTypeKind,
    CliValue,
    ClrFrame,
    ClrHeap,
    ClrHeapRef,
    ClrThreadState,
    MapCliTokenResolver,
    collect_call_arguments,
    decode_cli_token,
    find_exception_handler,
)


def test_type_and_default_value_helpers_cover_core_cli_shapes() -> None:
    custom_value = CliType.value_type("Point")
    int_array = CliType.szarray(CLI_INT32)

    assert custom_value.kind == CliTypeKind.VALUE_TYPE
    assert int_array.name == "int32[]"
    assert int_array.element_type == CLI_INT32
    assert CLI_OBJECT.is_assignable_from(CLI_STRING)
    assert CliValue.boolean(1) == CliValue(CLI_BOOLEAN, True)
    assert CliValue.default_for(CLI_BOOLEAN) == CliValue.boolean(False)
    assert CliValue.default_for(CLI_CHAR) == CliValue(CLI_CHAR, 0)
    assert CliValue.default_for(CLI_INT64) == CliValue(CLI_INT64, 0)
    assert CliValue.default_for(CLI_NATIVE_INT) == CliValue(CLI_NATIVE_INT, 0)
    assert CliValue.default_for(CLI_STRING).is_null
    assert CliValue.default_for(custom_value) == CliValue(custom_value, {})

    expect(lambda: CliValue(CLI_VOID)).to_raise(CliRuntimeModelError, "void is not")
    expect(lambda: CliValue(CLI_INT32, 1, boxed_type=CLI_INT32)).to_raise(
        CliRuntimeModelError, "boxed values"
    )
    expect(lambda: CliValue.default_for(CLI_VOID)).to_raise(
        CliRuntimeModelError, "cannot create"
    )


def test_heap_reference_and_value_validation_errors_are_deterministic() -> None:
    expect(lambda: ClrHeapRef(0, CLI_OBJECT)).to_raise(
        CliRuntimeModelError, "must be positive"
    )
    expect(lambda: ClrHeapRef(1, CLI_INT32)).to_raise(
        CliRuntimeModelError, "reference-like"
    )
    expect(lambda: CliValue.int32(1).heap_ref_value).to_raise(
        CliRuntimeModelError, "not a heap reference"
    )


def test_evaluation_stack_preserves_typed_values_and_bounds() -> None:
    stack = CliEvaluationStack(max_depth=2)
    stack.push(CliValue.int32(10))
    stack.push(CliValue.string("hello"))

    expect(lambda: stack.push(CliValue.int32(30))).to_raise(
        CliRuntimeModelError, "overflow"
    )

    assert stack.peek() == CliValue.string("hello")
    assert stack.pop(CLI_STRING) == CliValue.string("hello")
    assert stack.pop_many(0) == ()
    assert stack.snapshot() == (CliValue.int32(10),)
    assert stack.pop(CLI_INT32) == CliValue.int32(10)

    expect(stack.pop).to_raise(CliRuntimeModelError, "underflow")

    expect(lambda: CliEvaluationStack(max_depth=-1)).to_raise(
        CliRuntimeModelError, "non-negative"
    )

    stack.push(CliValue.int32(1))
    expect(lambda: stack.pop_many(-1)).to_raise(CliRuntimeModelError, "count must")
    expect(lambda: stack.pop_many(2)).to_raise(CliRuntimeModelError, "cannot pop 2")
    stack.clear()
    assert len(stack) == 0
    expect(stack.peek).to_raise(CliRuntimeModelError, "empty")


def test_frame_and_thread_state_expose_immutable_snapshots() -> None:
    method = CliMethodDescriptor(
        token=0x06000001,
        declaring_type=CliType.reference("Program"),
        name="Main",
        signature=CliMethodSignature((CLI_INT32,), return_type=CLI_INT32),
    )
    frame = ClrFrame.create(
        method,
        [CliValue.int32(7)],
        local_types=[CLI_INT32, CLI_STRING],
        return_address=99,
    )

    assert frame.load_argument(0) == CliValue.int32(7)
    expect(lambda: frame.load_local(0)).to_raise(CliRuntimeModelError, "uninitialized")

    frame.store_local(0, CliValue.int32(11))
    frame.evaluation_stack.push(CliValue.int32(18))
    frame.instruction_pointer = 12

    thread = ClrThreadState(managed_thread_id=42)
    thread.push_frame(frame)
    snapshot = thread.snapshot()

    assert snapshot.managed_thread_id == 42
    assert snapshot.frames[0].arguments == (CliValue.int32(7),)
    assert snapshot.frames[0].locals[0] == CliValue.int32(11)
    assert snapshot.frames[0].evaluation_stack == (CliValue.int32(18),)
    assert snapshot.frames[0].instruction_pointer == 12
    assert snapshot.frames[0].return_address == 99
    assert thread.frames == (frame,)
    assert thread.current_frame is frame
    assert thread.pop_frame() is frame

    expect(lambda: thread.current_frame).to_raise(
        CliRuntimeModelError, "current frame"
    )
    expect(thread.pop_frame).to_raise(CliRuntimeModelError, "cannot pop")
    expect(lambda: ClrThreadState(managed_thread_id=0)).to_raise(
        CliRuntimeModelError, "positive"
    )
    expect(lambda: ClrFrame.create(method)).to_raise(CliRuntimeModelError, "got 0")
    expect(lambda: frame.load_argument(4)).to_raise(
        CliRuntimeModelError, "out of range"
    )
    expect(lambda: frame.store_argument(4, CliValue.int32(1))).to_raise(
        CliRuntimeModelError, "out of range"
    )


def test_heap_allocates_objects_fields_and_boxed_values() -> None:
    heap = ClrHeap()
    point_type = CliType.reference("Point")
    point_ref = heap.allocate(point_type, fields={"x": CliValue.int32(1)})

    assert heap.get_field(point_ref, "x") == CliValue.int32(1)
    heap.set_field(point_ref, "x", CliValue.int32(5))
    assert heap.get_field(point_ref, "x") == CliValue.int32(5)

    boxed = heap.box(CliValue.int32(123))
    assert boxed.boxed_type == CLI_INT32
    assert heap.unbox(boxed.heap_ref_value, CLI_INT32) == CliValue.int32(123)

    expect(
        lambda: heap.unbox(boxed.heap_ref_value, CliType.primitive("int64"))
    ).to_raise(CliRuntimeModelError, "not int64")
    expect(lambda: heap.allocate(CLI_INT32)).to_raise(
        CliRuntimeModelError, "non-reference"
    )
    expect(lambda: heap.get(ClrHeapRef(999, point_type))).to_raise(
        CliRuntimeModelError, "unknown heap reference"
    )
    expect(lambda: heap.get_field(point_ref, "missing")).to_raise(
        CliRuntimeModelError, "unknown field"
    )
    expect(lambda: heap.unbox(point_ref, CLI_INT32)).to_raise(
        CliRuntimeModelError, "does not contain"
    )


def test_map_token_resolver_validates_token_kinds() -> None:
    method = CliMethodDescriptor(
        token=0x0A000001,
        declaring_type=CliType.reference("System.Console"),
        name="WriteLine",
        signature=CliMethodSignature((CLI_STRING,), return_type=CLI_VOID),
    )
    field = CliFieldDescriptor(
        token=0x04000001,
        declaring_type=CliType.reference("Program"),
        name="counter",
        field_type=CLI_INT32,
        is_static=True,
    )
    resolver = MapCliTokenResolver(
        methods=[method],
        fields=[field],
        types={0x01000001: CLI_STRING},
        user_strings={0x70000001: "hello"},
    )

    token = decode_cli_token(0x0A000001)
    assert token.table == CliTokenTable.MEMBER_REF
    assert token.row == 1
    assert resolver.resolve_method(0x0A000001) is method
    assert resolver.resolve_field(0x04000001) is field
    assert resolver.resolve_type(0x01000001) == CLI_STRING
    assert resolver.resolve_user_string(0x70000001) == "hello"

    expect(lambda: resolver.resolve_method(0x70000001)).to_raise(
        CliRuntimeModelError, "not a method token"
    )

    resolver.add_method(method).add_field(field)
    resolver.add_type(0x02000001, CliType.reference("Program"))
    resolver.add_user_string(0x70000002, "world")
    assert resolver.resolve_type(0x02000001).name == "Program"
    assert resolver.resolve_user_string(0x70000002) == "world"

    for bad_token in (-1, 0x1_0000_0000, 0x99000001, 0x06000000):
        expect(lambda bt=bad_token: decode_cli_token(bt)).to_raise(CliRuntimeModelError)
    expect(lambda: resolver.add_type(0x06000001, CLI_OBJECT)).to_raise(
        CliRuntimeModelError, "not a type token"
    )
    expect(lambda: resolver.add_user_string(0x06000001, "bad")).to_raise(
        CliRuntimeModelError, "not a user string token"
    )
    expect(lambda: resolver.resolve_method(0x06000001)).to_raise(
        CliRuntimeModelError, "unknown method"
    )
    expect(lambda: resolver.resolve_field(0x06000001)).to_raise(
        CliRuntimeModelError, "not a field token"
    )
    expect(lambda: resolver.resolve_field(0x04000002)).to_raise(
        CliRuntimeModelError, "unknown field"
    )
    expect(lambda: resolver.resolve_type(0x04000001)).to_raise(
        CliRuntimeModelError, "not a type token"
    )
    expect(lambda: resolver.resolve_type(0x01000002)).to_raise(
        CliRuntimeModelError, "unknown type"
    )
    expect(lambda: resolver.resolve_user_string(0x01000001)).to_raise(
        CliRuntimeModelError, "not a user string token"
    )
    expect(lambda: resolver.resolve_user_string(0x70000003)).to_raise(
        CliRuntimeModelError, "unknown user string"
    )


def test_collect_call_arguments_models_call_and_callvirt() -> None:
    program_type = CliType.reference("Program")
    instance_method = CliMethodDescriptor(
        token=0x06000001,
        declaring_type=program_type,
        name="Add",
        signature=CliMethodSignature((CLI_INT32, CLI_INT32), return_type=CLI_INT32),
        is_static=False,
        is_virtual=True,
    )
    heap = ClrHeap()
    receiver = CliValue.heap_ref(heap.allocate(program_type))
    stack = CliEvaluationStack()
    stack.push(receiver)
    stack.push(CliValue.int32(2))
    stack.push(CliValue.int32(3))

    args = collect_call_arguments(
        stack,
        instance_method,
        kind=CliCallKind.CALLVIRT,
    )

    assert args.instance == receiver
    assert args.parameters == (CliValue.int32(2), CliValue.int32(3))
    assert stack.snapshot() == ()

    stack.push(CliValue.null(program_type))
    stack.push(CliValue.int32(2))
    stack.push(CliValue.int32(3))
    expect(
        lambda: collect_call_arguments(
            stack, instance_method, kind=CliCallKind.CALLVIRT
        )
    ).to_raise(CliRuntimeModelError, "target is null")

    static_method = CliMethodDescriptor(
        token=0x06000002,
        declaring_type=program_type,
        name="Static",
        signature=CliMethodSignature(()),
    )
    expect(
        lambda: collect_call_arguments(
            CliEvaluationStack(),
            static_method,
            kind=CliCallKind.CALLVIRT,
        )
    ).to_raise(CliRuntimeModelError, "static method")

    wrong_receiver = CliEvaluationStack()
    wrong_receiver.push(CliValue.string("not a Program"))
    wrong_receiver.push(CliValue.int32(2))
    wrong_receiver.push(CliValue.int32(3))
    expect(lambda: collect_call_arguments(wrong_receiver, instance_method)).to_raise(
        CliRuntimeModelError, "instance type"
    )

    wrong_parameter = CliEvaluationStack()
    wrong_parameter.push(receiver)
    wrong_parameter.push(CliValue.string("bad"))
    wrong_parameter.push(CliValue.int32(3))
    expect(lambda: collect_call_arguments(wrong_parameter, instance_method)).to_raise(
        CliRuntimeModelError, "not assignable"
    )


def test_exception_handler_lookup_matches_protected_regions_and_types() -> None:
    invalid_operation = CliType.reference("System.InvalidOperationException")
    handlers = (
        CliExceptionHandler(
            kind=CliExceptionClauseKind.CATCH,
            try_start=0,
            try_end=10,
            handler_start=20,
            handler_end=30,
            catch_type=invalid_operation,
        ),
        CliExceptionHandler(
            kind=CliExceptionClauseKind.FINALLY,
            try_start=10,
            try_end=20,
            handler_start=30,
            handler_end=35,
        ),
    )

    assert (
        find_exception_handler(
            handlers,
            offset=5,
            exception_type=invalid_operation,
        )
        == handlers[0]
    )
    assert (
        find_exception_handler(
            handlers,
            offset=15,
            exception_type=CliType.reference("AnyException"),
        )
        == handlers[1]
    )
    assert (
        find_exception_handler(
            handlers,
            offset=40,
            exception_type=invalid_operation,
        )
        is None
    )

    object_handler = CliExceptionHandler(
        kind=CliExceptionClauseKind.CATCH,
        try_start=0,
        try_end=10,
        handler_start=40,
        handler_end=50,
        catch_type=CLI_OBJECT,
    )
    assert (
        find_exception_handler(
            [object_handler],
            offset=2,
            exception_type=invalid_operation,
            is_assignable=lambda target, source: target == CLI_OBJECT
            and source == invalid_operation,
        )
        == object_handler
    )

    expect(
        lambda: CliExceptionHandler(
            kind=CliExceptionClauseKind.FINALLY,
            try_start=5,
            try_end=4,
            handler_start=0,
            handler_end=1,
        )
    ).to_raise(CliRuntimeModelError, "invalid try")
    expect(
        lambda: CliExceptionHandler(
            kind=CliExceptionClauseKind.FINALLY,
            try_start=0,
            try_end=1,
            handler_start=5,
            handler_end=4,
        )
    ).to_raise(CliRuntimeModelError, "invalid handler")
    expect(
        lambda: CliExceptionHandler(
            kind=CliExceptionClauseKind.CATCH,
            try_start=0,
            try_end=1,
            handler_start=2,
            handler_end=3,
        )
    ).to_raise(CliRuntimeModelError, "catch_type")
    expect(
        lambda: CliExceptionHandler(
            kind=CliExceptionClauseKind.FILTER,
            try_start=0,
            try_end=1,
            handler_start=2,
            handler_end=3,
        )
    ).to_raise(CliRuntimeModelError, "filter_start")


def test_assignability_rejects_non_reference_nulls_and_wrong_slot_types() -> None:
    expect(lambda: CliValue.null(CLI_INT32)).to_raise(
        CliRuntimeModelError, "null requires"
    )

    frame = ClrFrame.create(
        CliMethodDescriptor(
            token=0x06000002,
            declaring_type=CliType.reference("Program"),
            name="Store",
            signature=CliMethodSignature(()),
        ),
        local_types=[CLI_INT32],
    )
    expect(lambda: frame.store_local(0, CliValue.null(CLI_OBJECT))).to_raise(
        CliRuntimeModelError, "not assignable"
    )


def _wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_tests(suite: Suite) -> None:
    """Register all cli-runtime-model tests into ``suite``."""
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(f"model/{name}", _wrap_test(obj))


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
