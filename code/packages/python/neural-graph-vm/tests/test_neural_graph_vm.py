from __future__ import annotations

import random
from collections.abc import Callable
from dataclasses import replace

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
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

from neural_graph_vm import (
    NeuralGraphCompileError,
    compile_neural_graph_to_bytecode,
    compile_neural_network_to_bytecode,
    run_neural_bytecode_forward,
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


def _no_interpreter() -> dict[str, float]:
    """A register file that must never be built: preflight has to fail first."""
    raise AssertionError("the interpreter started on input that must be rejected")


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
    add_output(graph, "y", "affine", "y", edge_id="edge_y")
    return graph


def _expect_rejected(action: Callable[[], object], label: str) -> None:
    try:
        action()
    except (TypeError, ValueError, ArithmeticError):
        return
    raise AssertionError(label)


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

    def loss(candidate_w: float, candidate_b: float) -> float:
        return (candidate_w * x + candidate_b - target) ** 2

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
    for invalid in (float("nan"), float("inf"), True, 1):
        try:
            run_step(module, state, x=invalid, target=0.0,
                     sequence_id="overflow", sample_index=0)
        except ValueError:
            pass
        else:
            raise AssertionError("invalid scalar types and non-finite inputs must reject")
        assert (state.parameters, state.gradient_buffers, state.next_sample_index) == before


def test_nn58_late_update_overflow_is_atomic_and_forward_api_rejects_training_module():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    module = compile_training(_nn58_graph(1.0, 0.0))
    state = create_state(module, learning_rate=1e154, sequence_id="atomic")
    before = (dict(state.parameters), dict(state.gradient_buffers), state.next_sample_index)
    for target in (-1e154, 1e154):
        try:
            run_step(module, state, x=0.0, target=target,
                     sequence_id="atomic", sample_index=0)
        except ArithmeticError:
            pass
        else:
            raise AssertionError("second candidate overflow must reject the entire update")
        assert (state.parameters, state.gradient_buffers, state.next_sample_index) == before
    try:
        run_neural_bytecode_forward(module, {"x": 1.0})
    except ValueError:
        pass
    else:
        raise AssertionError("forward-only API must reject trainable NN58 modules")


def test_nn58_seeded_property_vectors_match_vm_gradient_and_update():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    rng = random.Random(58)
    for case in range(64):
        w = rng.uniform(-2.0, 2.0)
        b = rng.uniform(-2.0, 2.0)
        x = rng.uniform(-2.0, 2.0)
        target = rng.uniform(-2.0, 2.0)
        rate = rng.uniform(0.001, 0.05)
        module = compile_training(_nn58_graph(w, b))
        state = create_state(module, learning_rate=rate, sequence_id=f"property-{case}")
        prediction = w * x + b
        residual = prediction - target
        grad_w, grad_b = 2.0 * residual * x, 2.0 * residual
        assert grad_w != 0.0 and grad_b != 0.0
        result, next_state = run_step(module, state, x=x, target=target,
                                      sequence_id=f"property-{case}", sample_index=0)
        assert abs(result["loss"] - residual * residual) < 1e-12
        assert abs(result["current_gradients"]["weight"] - grad_w) < 1e-12
        assert abs(result["current_gradients"]["bias"] - grad_b) < 1e-12
        assert abs(next_state.parameters["weight"] - (w - rate * grad_w)) < 1e-12
        assert abs(next_state.parameters["bias"] - (b - rate * grad_b)) < 1e-12


def test_nn58_seeded_malformed_snapshot_fuzz_is_bounded_and_rejects():
    import json

    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    serialize = _nn58_api("serialize_neural_training_state")
    restore = _nn58_api("restore_neural_training_state")
    module = compile_training(_nn58_graph())
    state = create_state(module, learning_rate=0.01, sequence_id="fuzz")
    valid = json.loads(serialize(module, state))
    rng = random.Random(0x58F022)
    for case in range(64):
        malformed = dict(valid)
        mutation = rng.randrange(8)
        if mutation == 0:
            malformed["unknown"] = rng.randrange(100)
        elif mutation == 1:
            malformed["model_id"] = f"{rng.getrandbits(256):064x}"
        elif mutation == 2:
            malformed["parameters"] = {"unknown": 0.5}
        elif mutation == 3:
            malformed["gradient_buffers"] = {"weight": True, "bias": 0.0}
        elif mutation == 4:
            malformed["learning_rate"] = rng.randrange(1, 100)
        elif mutation == 5:
            malformed["next_sample_index"] = float(rng.randrange(0, 10))
        elif mutation == 6:
            malformed["sequence_id"] = "sequence-\N{LATIN SMALL LETTER E WITH ACUTE}"
        else:
            malformed.pop(rng.choice(["format", "model_id", "parameters", "gradient_buffers"]))
        payload = json.dumps(malformed, separators=(",", ":"))
        try:
            restore(module, payload)
        except (TypeError, ValueError):
            continue
        raise AssertionError(f"malformed snapshot fuzz case {case} was accepted")


def test_nn58_executable_wrong_derivative_mutant_fails_independent_oracle():
    import neural_graph_vm

    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    module = compile_training(_nn58_graph())
    state = create_state(module, learning_rate=0.05, sequence_id="mutant")
    x, target = 2.5, 0.8
    w, b = state.parameters["weight"], state.parameters["bias"]
    expected_dw = 2.0 * (w * x + b - target) * x
    bad_functions = []
    for function in module.functions:
        instructions = [
            replace(instruction, right=None)
            if instruction.op == "GRAD_OP" and instruction.parameter_id == "weight"
            else instruction
            for instruction in function.instructions
        ]
        bad_functions.append(replace(function, instructions=instructions))
    bad_module = replace(module, functions=bad_functions)
    # The public entry point refuses the mutated stream outright ...
    _expect_rejected(lambda: run_step(bad_module, state, x=x, target=target,
                                      sequence_id="mutant", sample_index=0),
                     "a mutated instruction stream must be rejected")
    # ... so the oracle is checked against the interpreter itself, which admits
    # nothing and simply executes what it is handed.
    good_gradients = neural_graph_vm._interpret_training(
        module.functions[0].instructions, {}, dict(state.parameters),
        state.gradient_buffers, x=x, target=target, learning_rate=0.05)[1]
    assert good_gradients["weight"] == expected_dw
    bad_gradients = neural_graph_vm._interpret_training(
        bad_module.functions[0].instructions, {}, dict(state.parameters),
        state.gradient_buffers, x=x, target=target, learning_rate=0.05)[1]
    assert bad_gradients["weight"] != expected_dw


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


def test_nn58_model_identity_and_state_inputs_are_copied():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    serialize = _nn58_api("serialize_neural_training_state")
    restore = _nn58_api("restore_neural_training_state")
    module = compile_training(_nn58_graph())
    equivalent = compile_training(_nn58_graph())
    changed = compile_training(_nn58_graph(0.7000000000000001, -0.2))
    assert module.model_id == equivalent.model_id
    assert module.model_id != changed.model_id
    params = {"weight": 0.3, "bias": -0.1}
    gradients = {"weight": 0.0, "bias": 0.0}
    state = create_state(module, learning_rate=0.05, sequence_id="copy",
                         parameter_values=params, gradient_buffers=gradients)
    params["weight"] = 88.0
    gradients["bias"] = 99.0
    assert state.parameters["weight"] == 0.3
    assert state.gradient_buffers["bias"] == 0.0
    try:
        state.parameters["weight"] = 1.0
    except TypeError:
        pass
    else:
        raise AssertionError("training-state parameter snapshots must be immutable")
    snapshot = serialize(module, state)
    try:
        restore(changed, snapshot)
    except ValueError:
        pass
    else:
        raise AssertionError("restore must reject a different compiled model identity")


def test_nn58_compiler_rejects_admission_boundary_variants():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    cases = []

    graph = _nn58_graph()
    graph.set_graph_property("nn.loss", "other")
    cases.append((graph, "graph-level semantics must be rejected"))
    graph = _nn58_graph()
    graph.add_node("extra", {"nn.op": "input", "nn.input": "extra"})
    cases.append((graph, "extra nodes must be rejected"))
    graph = _nn58_graph()
    graph.set_node_property("affine", "nn.role", "unsupported")
    cases.append((graph, "unrecognized node annotations must be rejected"))
    graph = _nn58_graph()
    graph.set_node_property("one", "nn.value", 1)
    cases.append((graph, "integer bias constant must be rejected"))
    graph = _nn58_graph()
    graph.remove_edge("edge_y")
    cases.append((graph, "missing output edge must be rejected"))
    graph = _nn58_graph()
    graph.set_edge_property("edge_y", "weight", 2.0)
    cases.append((graph, "non-unit output edge must be rejected"))
    graph = _nn58_graph()
    graph.set_edge_property("edge_w", "nn.channel", "extra")
    cases.append((graph, "unknown trainable-edge annotations must be rejected"))
    graph = _nn58_graph()
    graph.set_edge_property("edge_w", "nn.trainable", False)
    cases.append((graph, "non-trainable affine edge must be rejected"))
    graph = _nn58_graph()
    graph.set_edge_property("edge_w", "nn.param", "w-é")
    cases.append((graph, "non-ASCII parameter IDs must be rejected"))
    graph = _nn58_graph()
    graph.set_edge_property("edge_w", "nn.param", "w" * 65)
    cases.append((graph, "overlong parameter IDs must be rejected"))
    graph = _nn58_graph()
    graph.remove_edge("edge_y")
    graph.add_edge("x", "affine", 0.5, {"nn.trainable": True, "nn.param": "other"}, "extra_w")
    cases.append((graph, "parallel duplicate parameter edge must be rejected"))
    graph = _nn58_graph()
    graph.remove_edge("edge_y")
    graph.add_edge("x", "y", 1.0, edge_id="wrong_output")
    cases.append((graph, "wrong edge endpoints must be rejected"))

    for graph, message in cases:
        _expect_rejected(lambda graph=graph: compile_training(graph), message)


def test_nn58_rejects_invalid_state_and_snapshot_variants():
    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    serialize = _nn58_api("serialize_neural_training_state")
    restore = _nn58_api("restore_neural_training_state")
    module = compile_training(_nn58_graph())
    for kwargs in (
        {"learning_rate": 0.0, "sequence_id": "bad"},
        {"learning_rate": float("nan"), "sequence_id": "bad"},
        {"learning_rate": 0.1, "sequence_id": ""},
        {"learning_rate": 0.1, "sequence_id": "bad-é"},
        {"learning_rate": 0.1, "sequence_id": "bad", "next_sample_index": -1},
        {"learning_rate": 0.1, "sequence_id": "bad", "next_sample_index": True},
        {"learning_rate": 0.1, "sequence_id": "bad", "parameter_values": {"weight": 1.0}},
        {"learning_rate": 0.1, "sequence_id": "bad", "gradient_buffers": {"weight": 0.0, "bias": 1}},
    ):
        _expect_rejected(lambda kwargs=kwargs: create_state(module, **kwargs),
                         "invalid training state must be rejected")

    state = create_state(module, learning_rate=0.1, sequence_id="strict")
    snapshot = serialize(module, state)
    bad_snapshots = (
        snapshot.replace('"format":"NN58-v1"', '"format":"NN58-v0"'),
        snapshot.replace('"learning_rate":0.1', '"learning_rate":0.0'),
        snapshot.replace('"sequence_id":"strict"', '"sequence_id":""'),
        snapshot.replace('"next_sample_index":0', '"next_sample_index":2147483648'),
        snapshot.replace('"parameters":{', '"parameters":{"other":0.0,'),
        snapshot.replace('"gradient_buffers":{"bias":0.0', '"gradient_buffers":{"bias":1.0'),
        snapshot.replace('"gradient_buffers":', '"unknown":0,"gradient_buffers":'),
    )
    for bad in bad_snapshots:
        _expect_rejected(lambda bad=bad: restore(module, bad),
                         "invalid snapshot field must be rejected")

    pending = create_state(module, learning_rate=0.1, sequence_id="strict",
                           gradient_buffers={"weight": 0.5, "bias": 0.0})
    _expect_rejected(lambda: serialize(module, pending), "pending gradients cannot be checkpointed")
    wrong_model = replace(state, model_id="0" * 64)
    _expect_rejected(lambda: serialize(module, wrong_model), "serializer must reject a foreign state")
    _expect_rejected(lambda: _nn58_api("run_neural_bytecode_training_step")(
        module, wrong_model, x=1.0, target=0.0, sequence_id="strict", sample_index=0),
        "runner must reject a foreign state")
    invalid_rate = replace(state, learning_rate=-0.1)
    _expect_rejected(lambda: serialize(module, invalid_rate), "serializer must reject invalid learning rates")
    _expect_rejected(lambda: _nn58_api("run_neural_bytecode_training_step")(
        module, invalid_rate, x=1.0, target=0.0, sequence_id="strict", sample_index=0),
        "runner must reject invalid learning rates")


def test_nn58_rejects_tampered_bytecode_and_legacy_forward_operands():
    import neural_graph_vm

    compile_training = _nn58_api("compile_neural_graph_to_training_bytecode")
    create_state = _nn58_api("create_neural_training_state")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    module = compile_training(_nn58_graph())
    state = create_state(module, learning_rate=0.1, sequence_id="tamper")
    weight_binding, bias_binding = module.parameter_bindings
    malformed = [
        replace(module, version=0),
        replace(module, model_id="0" * 64),
        replace(module, parameter_bindings=(replace(weight_binding, parameter_id="é"), bias_binding)),
        replace(module, parameter_bindings=(weight_binding, replace(bias_binding, parameter_id=weight_binding.parameter_id))),
        replace(module, parameter_bindings=(replace(weight_binding, shape="vector"), bias_binding)),
        replace(module, parameter_bindings=(replace(weight_binding, initial_value=float("inf")), bias_binding)),
        replace(module, functions=[replace(module.functions[0], kind="forward")]),
        replace(module, functions=[*module.functions, replace(module.functions[0], id="other", kind="forward")]),
        replace(module, functions=[replace(module.functions[0], instructions=[
            replace(item, output_name="wrong") if item.op == "STORE_OUTPUT" else item
            for item in module.functions[0].instructions
        ])]),
    ]
    for bad_module in malformed:
        _expect_rejected(lambda bad_module=bad_module: run_step(
            bad_module, state, x=1.0, target=0.0, sequence_id="tamper", sample_index=0),
            "tampered NN58 module must be rejected before execution")
    _expect_rejected(lambda: create_state(compile_neural_graph_to_bytecode(_nn58_graph()),
                                          learning_rate=0.1, sequence_id="wrong-module"),
                     "forward-only module must not become a train-step module")

    legacy = compile_neural_graph_to_bytecode(tiny_weighted_sum_graph())
    _expect_rejected(lambda: run_neural_bytecode_forward(legacy, {}), "missing legacy input must fail")
    bad_load = replace(legacy.functions[0], instructions=[
        neural_graph_vm.NeuralBytecodeInstruction("LOAD_INPUT", input_name="x0")
    ])
    _expect_rejected(lambda: run_neural_bytecode_forward(replace(legacy, functions=[bad_load]), {"x0": 1.0}),
                     "legacy input instruction without dst must fail")
    missing_value = replace(legacy.functions[0], instructions=[
        neural_graph_vm.NeuralBytecodeInstruction("MUL", dst="out", left="absent", right="absent")
    ])
    _expect_rejected(lambda: run_neural_bytecode_forward(replace(legacy, functions=[missing_value]), {}),
                     "legacy instruction with missing operand must fail")
    _expect_rejected(lambda: run_neural_bytecode_forward(replace(legacy, functions=[]), {}),
                     "legacy module without forward function must fail")

    graph = create_neural_graph("single-input-helper")
    add_input(graph, "x")
    add_output(graph, "y", "x", "y", edge_id="out")
    _expect_rejected(lambda: neural_graph_vm._single_input_value(graph, {}, "y"),
                     "missing compiled input value must fail")
    graph.remove_edge("out")
    _expect_rejected(lambda: neural_graph_vm._single_input_value(graph, {"x": "v0"}, "y"),
                     "output with zero input edges must fail")
    assert neural_graph_vm.apply_neural_activation(0.5, "tanh") != 0.5
    assert neural_graph_vm.apply_neural_activation(0.5, "none") == 0.5
    assert neural_graph_vm.apply_neural_activation(0.5, "unknown") == 0.5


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
    terminal = create_state(module, learning_rate=0.01, sequence_id="terminal",
                            next_sample_index=2**31 - 1)
    _expect_rejected(lambda: run_step(
        module, terminal, x=1.0, target=0.0, sequence_id="terminal",
        sample_index=2**31 - 1, register_file=_no_interpreter),
        "terminal cursor must be rejected")

    malformed = snapshot.replace('"learning_rate":0.01', '"learning_rate":NaN')
    try:
        restore(module, malformed)
    except (TypeError, ValueError):
        pass
    else:
        raise AssertionError("non-standard NaN token must be rejected")
    integer_float = snapshot.replace('"learning_rate":0.01', '"learning_rate":1')
    try:
        restore(module, integer_float)
    except ValueError:
        pass
    else:
        raise AssertionError("float fields must reject integer-form JSON tokens")
    cursor_float = snapshot.replace('"next_sample_index":0', '"next_sample_index":0.0')
    try:
        restore(module, cursor_float)
    except ValueError:
        pass
    else:
        raise AssertionError("cursor must reject decimal/exponent JSON tokens")
    duplicate = snapshot.replace('"format":"NN58-v1",', '"format":"NN58-v1","format":"NN58-v1",')
    try:
        restore(module, duplicate)
    except ValueError:
        pass
    else:
        raise AssertionError("duplicate JSON keys must be rejected")
    try:
        restore(module, " " * 4097)
    except ValueError:
        pass
    else:
        raise AssertionError("oversized snapshots must be rejected")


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
    graph.set_edge_property("edge_w", "weight", 99.0)
    assert module.parameter_bindings == before
    graph = _nn58_graph()
    graph.set_edge_property("edge_y", "nn.param", "unexpected")
    try:
        compile_training(graph)
    except NeuralGraphCompileError:
        pass
    else:
        raise AssertionError("output edge annotations must be rejected")


def test_nn58_stored_cursor_schema_is_preflighted_independently_of_equality():
    module = _nn58_api("compile_neural_graph_to_training_bytecode")(_nn58_graph(0.75, -0.25))
    state = _nn58_api("create_neural_training_state")(
        module, learning_rate=0.125, sequence_id="stored-schema")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    maximum = 2**31 - 1
    cases = [(replace(state, next_sample_index=cursor), "stored-schema", caller)
             for cursor, caller in ((False, 0), (True, 1), (0.0, 0), (1.0, 1),
                                    (-1, -1), (maximum + 1, maximum + 1), ("0", 0), (None, 0))]
    cases.extend((replace(state, sequence_id=sequence), sequence, 0)
                 for sequence in ("", "has\0nul", "é", "a" * 65, None, False))
    observations = []
    for forged, sequence, caller in cases:
        before = repr(forged)
        rejected = False
        try:
            run_step(module, forged, x=1.5, target=0.5, sequence_id=sequence,
                     sample_index=caller, register_file=_no_interpreter)
        except (TypeError, ValueError):
            rejected = True
        observations.append((type(forged.next_sample_index).__name__,
                             repr(forged.next_sample_index), rejected))
        assert repr(forged) == before, "rejected ingress must not mutate caller state"
    assert all(rejected for _, _, rejected in observations), observations


def test_nn58_caller_adjacent_state_and_terminal_preflight_preserve_continuation():
    module = _nn58_api("compile_neural_graph_to_training_bytecode")(_nn58_graph(0.75, -0.25))
    create_state = _nn58_api("create_neural_training_state")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    state = create_state(module, learning_rate=0.125, sequence_id="preflight")
    maximum = 2**31 - 1
    cases = [(state, "preflight", value) for value in (False, True, 0.0, 1.0, -1, maximum + 1)]
    cases.extend((state, sequence, 0) for sequence in ("", "has\0nul", "é", "a" * 65, None, False))
    cases.extend((replace(state, learning_rate=value), "preflight", 0)
                 for value in (False, 1, 0.0, -0.1, float("nan"), float("inf")))
    cases.extend((bad_state, "preflight", 0) for bad_state in (
        replace(state, model_id="0" * 64),
        replace(state, parameters={"weight": False, "bias": 0.0}),
        replace(state, parameters={"weight": 0.0}),
        replace(state, gradient_buffers={"weight": 0.0, "bias": 1}),
        replace(state, gradient_buffers={"weight": 0.0, "bias": 0.0, "extra": 0.0}),
    ))
    terminal = create_state(module, learning_rate=0.125, sequence_id="preflight",
                            next_sample_index=maximum)
    cases.append((terminal, "preflight", maximum))
    for candidate, sequence, cursor in cases:
        before = repr(candidate)
        _expect_rejected(lambda candidate=candidate, sequence=sequence, cursor=cursor: run_step(
            module, candidate, x=1.5, target=0.5, sequence_id=sequence, sample_index=cursor,
            register_file=_no_interpreter),
                         "invalid caller or adjacent state field must reject")
        assert repr(candidate) == before, "failed preflight must preserve every stored field"

    # Negative control: a valid step does reach the register file, so the
    # tripwire used above really is on the interpreter's path.
    try:
        run_step(module, state, x=1.5, target=0.5, sequence_id="preflight",
                 sample_index=0, register_file=_no_interpreter)
    except AssertionError:
        pass
    else:
        raise AssertionError("a valid step must build a register file")

    # Independent valid controls prevent an always-rejecting preflight from satisfying the test.
    before = repr(state)
    first, next_state = run_step(module, state, x=1.5, target=0.5,
                                sequence_id="preflight", sample_index=0)
    assert first["prediction"] == 0.875
    assert next_state.next_sample_index == 1 and type(next_state.next_sample_index) is int
    assert repr(state) == before
    resumed = _nn58_api("restore_neural_training_state")(
        module, _nn58_api("serialize_neural_training_state")(module, next_state))
    assert run_step(module, resumed, x=1.0, target=0.25, sequence_id="preflight", sample_index=1) == \
        run_step(module, next_state, x=1.0, target=0.25, sequence_id="preflight", sample_index=1)
    penultimate = replace(state, next_sample_index=maximum - 1)
    _, completed = run_step(module, penultimate, x=1.5, target=0.5,
                           sequence_id="preflight", sample_index=maximum - 1)
    assert completed.next_sample_index == maximum
    _expect_rejected(lambda: run_step(module, completed, x=1.5, target=0.5,
                                     sequence_id="preflight", sample_index=maximum),
                     "a successful penultimate step must stop at the terminal sentinel")


class _LyingRegisters(dict):
    """A register file whose first read of one slot returns NaN."""

    def __init__(self, slot: str) -> None:
        super().__init__()
        self._slot: str | None = slot

    def __getitem__(self, name: str) -> float:
        if name == self._slot:
            self._slot = None
            return float("nan")
        return super().__getitem__(name)


def test_nn58_cwe20_non_finite_register_reads_never_reach_the_caller():
    module = _nn58_api("compile_neural_graph_to_training_bytecode")(_nn58_graph())
    state = _nn58_api("create_neural_training_state")(
        module, learning_rate=0.05, sequence_id="lying")
    run_step = _nn58_api("run_neural_bytecode_training_step")
    for slot in ("prediction", "loss"):
        try:
            run_step(module, state, x=1.0, target=0.0, sequence_id="lying",
                     sample_index=0, register_file=lambda slot=slot: _LyingRegisters(slot))
        except ArithmeticError as exc:
            assert str(exc) == "NN58 register file returned a non-finite result"
        else:
            raise AssertionError(f"a NaN {slot} read must be refused")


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
