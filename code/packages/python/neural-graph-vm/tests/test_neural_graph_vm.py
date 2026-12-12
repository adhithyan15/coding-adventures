from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from neural_graph_vm import (
    NeuralGraphCompileError,
    compile_neural_graph_to_bytecode,
    compile_neural_network_to_bytecode,
    run_neural_bytecode_forward,
)
from neural_network import (
    WeightedInput,
    add_activation,
    add_constant,
    add_input,
    add_output,
    add_weighted_sum,
    create_neural_graph,
    create_neural_network,
    create_xor_network,
)


def tiny_weighted_sum_graph():
    graph = create_neural_graph("tiny-weighted-sum")
    add_input(graph, "x0")
    add_input(graph, "x1")
    add_constant(graph, "bias", 1.0)
    add_weighted_sum(graph, "sum", [
        WeightedInput("bias", -1.0, "bias_to_sum"),
        WeightedInput("x0", 0.25, "w0", {"nn.trainable": True}),
        WeightedInput("x1", 0.75, "w1", {"nn.trainable": True}),
    ])
    add_activation(graph, "relu", "sum", "relu", edge_id="sum_to_relu")
    add_output(graph, "out", "relu", "prediction", edge_id="relu_to_out")
    return graph


def test_compiles_forward_bytecode():
    bytecode = compile_neural_graph_to_bytecode(tiny_weighted_sum_graph())

    assert bytecode.magic == "CANN"
    assert bytecode.version == 0
    assert [instruction.op for instruction in bytecode.functions[0].instructions] == [
        "LOAD_CONST",
        "LOAD_INPUT",
        "LOAD_INPUT",
        "LOAD_EDGE_WEIGHT",
        "MUL",
        "LOAD_EDGE_WEIGHT",
        "MUL",
        "LOAD_EDGE_WEIGHT",
        "MUL",
        "ADD",
        "ACTIVATE",
        "STORE_OUTPUT",
    ]


def test_runs_scalar_forward_interpreter():
    bytecode = compile_neural_graph_to_bytecode(tiny_weighted_sum_graph())
    assert run_neural_bytecode_forward(bytecode, {"x0": 4.0, "x1": 8.0}) == {"prediction": 6.0}


def test_compiles_chainable_network():
    network = (
        create_neural_network("tiny-network")
        .input("x0")
        .input("x1")
        .weighted_sum("sum", [WeightedInput("x0", 0.25, "w0"), WeightedInput("x1", 0.75, "w1")])
        .output("out", "sum", "prediction")
    )
    bytecode = compile_neural_network_to_bytecode(network)

    assert run_neural_bytecode_forward(bytecode, {"x0": 4.0, "x1": 8.0}) == {"prediction": 7.0}


def test_runs_xor_network():
    bytecode = compile_neural_network_to_bytecode(create_xor_network())
    predictions = [
        run_neural_bytecode_forward(bytecode, {"x0": 0.0, "x1": 0.0})["prediction"],
        run_neural_bytecode_forward(bytecode, {"x0": 0.0, "x1": 1.0})["prediction"],
        run_neural_bytecode_forward(bytecode, {"x0": 1.0, "x1": 0.0})["prediction"],
        run_neural_bytecode_forward(bytecode, {"x0": 1.0, "x1": 1.0})["prediction"],
    ]

    assert predictions[0] < 0.01
    assert predictions[1] > 0.99
    assert predictions[2] > 0.99
    assert predictions[3] < 0.01


def test_rejects_unsupported_ops():
    graph = create_neural_graph()
    graph.add_node("custom", {"nn.op": "custom_kernel"})

    try:
        compile_neural_graph_to_bytecode(graph)
    except NeuralGraphCompileError:
        return
    raise AssertionError("expected unsupported op to fail")


def _nn58_api(name: str):
    import neural_graph_vm

    api = getattr(neural_graph_vm, name, None)
    assert callable(api), f"NN58 public API {name} is missing"
    return api


def _nn58_graph(initial_w: float = 0.7, initial_b: float = -0.2):
    graph = create_neural_graph("nn58-affine")
    add_input(graph, "x", "x")
    add_constant(graph, "one", 1.0)
    add_weighted_sum(graph, "affine", [
        WeightedInput("x", initial_w, "edge_w", {"nn.trainable": True, "nn.param": "weight"}),
        WeightedInput("one", initial_b, "edge_b", {"nn.trainable": True, "nn.param": "bias"}),
    ])
    add_output(graph, "y", "affine", "y")
    return graph


def test_nn58_public_vm_step_matches_independent_gradient_oracles():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    module = compile_training(_nn58_graph())
    state = create_state(module, learning_rate=0.05, sequence_id="fixture-A")
    x, target = 1.5, 0.8
    w, b = state.parameters["weight"], state.parameters["bias"]
    prediction = w * x + b
    residual = prediction - target
    expected_loss = residual * residual
    expected_dw, expected_db = 2.0 * residual * x, 2.0 * residual
    epsilon = 1e-5
    loss = lambda candidate_w, candidate_b: (candidate_w * x + candidate_b - target) ** 2
    finite_dw = (loss(w + epsilon, b) - loss(w - epsilon, b)) / (2.0 * epsilon)
    finite_db = (loss(w, b + epsilon) - loss(w, b - epsilon)) / (2.0 * epsilon)
    assert expected_dw != 0.0 and expected_db != 0.0
    assert abs(expected_dw - finite_dw) < 1e-7
    assert abs(expected_db - finite_db) < 1e-7

    result, next_state = run_step(module, state, x=x, target=target,
                                  sequence_id="fixture-A", sample_index=0)
    assert abs(result["prediction"] - prediction) < 1e-14
    assert abs(result["loss"] - expected_loss) < 1e-14
    assert abs(result["current_gradients"]["weight"] - expected_dw) < 1e-14
    assert abs(result["current_gradients"]["bias"] - expected_db) < 1e-14
    assert abs(next_state.parameters["weight"] - (w - 0.05 * expected_dw)) < 1e-14
    assert abs(next_state.parameters["bias"] - (b - 0.05 * expected_db)) < 1e-14
    assert next_state.gradient_buffers == {"weight": 0.0, "bias": 0.0}
    assert next_state.next_sample_index == 1

    ops = [instruction.op for function in module.functions for instruction in function.instructions]
    assert {"LOAD_PARAM", "SAVE_TAPE", "MSE", "GRAD_SEED", "GRAD_OP",
            "ACCUM_GRAD", "APPLY_SGD"}.issubset(ops)
    assert all(instruction.op != "HOST_UPDATE" for function in module.functions
               for instruction in function.instructions)


def test_nn58_accumulates_both_nonzero_incoming_gradients():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    module = compile_training(_nn58_graph())
    state = create_state(module, learning_rate=0.1, sequence_id="accum",
                         gradient_buffers={"weight": 0.25, "bias": -0.5})
    _, trained = run_step(module, state, x=2.0, target=0.0,
                          sequence_id="accum", sample_index=0)
    prediction = 0.7 * 2.0 - 0.2
    residual = prediction
    dw, db = 2 * residual * 2.0, 2 * residual
    assert abs(trained.parameters["weight"] - (0.7 - 0.1 * (0.25 + dw))) < 1e-14
    assert abs(trained.parameters["bias"] - (-0.2 - 0.1 * (-0.5 + db))) < 1e-14


def test_nn58_failed_numeric_step_does_not_mutate_state():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    module = compile_training(_nn58_graph(1.0, 0.0))
    state = create_state(module, learning_rate=0.1, sequence_id="overflow")
    before = (dict(state.parameters), dict(state.gradient_buffers), state.next_sample_index)
    try:
        run_step(module, state, x=1e308, target=0.0,
                 sequence_id="overflow", sample_index=0)
    except (ArithmeticError, ValueError):
        pass
    else:
        raise AssertionError("non-finite VM intermediate must reject the step")
    assert (state.parameters, state.gradient_buffers, state.next_sample_index) == before


def test_nn58_snapshot_restore_resumes_inside_vm():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    serialize = _nn58_api("serialize_neural_training_state")
    restore = _nn58_api("restore_neural_training_state")
    module = compile_training(_nn58_graph())
    state = create_state(module, learning_rate=0.02, sequence_id="resume")
    _, midway = run_step(module, state, x=0.5, target=1.0,
                         sequence_id="resume", sample_index=0)
    snapshot = serialize(module, midway)
    restored = restore(module, snapshot)
    uninterrupted_result, uninterrupted = run_step(
        module, midway, x=-0.75, target=0.1, sequence_id="resume", sample_index=1)
    resumed_result, resumed = run_step(
        module, restored, x=-0.75, target=0.1, sequence_id="resume", sample_index=1)
    assert resumed_result == uninterrupted_result
    assert resumed.parameters == uninterrupted.parameters
    assert resumed.next_sample_index == uninterrupted.next_sample_index == 2
    assert restored is not midway


def test_nn58_rejects_wrong_cursor_and_nonfinite_snapshot_atomically():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    serialize = _nn58_api("serialize_neural_training_state")
    restore = _nn58_api("restore_neural_training_state")
    module = compile_training(_nn58_graph())
    state = create_state(module, learning_rate=0.01, sequence_id="strict")
    before = (dict(state.parameters), dict(state.gradient_buffers), state.next_sample_index)
    for sequence_id, index in (("wrong", 0), ("strict", 1), ("strict", 2**31 - 1)):
        try:
            run_step(module, state, x=1.0, target=0.0,
                     sequence_id=sequence_id, sample_index=index)
        except ValueError:
            pass
        else:
            raise AssertionError("invalid cursor must be rejected")
        assert (state.parameters, state.gradient_buffers, state.next_sample_index) == before
    snapshot = serialize(module, state)
    malformed = snapshot.replace('"learning_rate":0.01', '"learning_rate":NaN')
    try:
        restore(module, malformed)
    except (TypeError, ValueError):
        pass
    else:
        raise AssertionError("non-standard NaN token must be rejected")


def test_nn58_compiler_rejects_duplicate_parameter_ids_and_graph_mutation_isolated():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    graph = _nn58_graph()
    graph.set_edge_property("edge_b", "nn.param", "weight")
    try:
        compile_training(graph)
    except NeuralGraphCompileError:
        pass
    else:
        raise AssertionError("duplicate trainable parameter IDs must be rejected")

    graph = _nn58_graph()
    module = compile_training(graph)
    before = module.parameter_bindings
    graph.set_edge_weight("edge_w", 99.0)
    assert module.parameter_bindings == before


def _wrap(fn: Callable[[], object]) -> Callable[[Ctx], HarnessVerdict]:
    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all tests in this module into one deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
