"""Generate the fixed Go parity fixture using the NN58 Python CPU reference.

Set PYTHONPATH to the src directories of the Python multi-directed-graph,
neural-network and neural-graph-vm packages at the pinned source revision.
Write stdout to scalar_training_python.json and retain the final newline.
"""

import json
import random

from neural_graph_vm import (
    compile_neural_graph_to_training_bytecode,
    create_neural_training_state,
    run_neural_bytecode_training_step,
)
from neural_network import (
    WeightedInput,
    add_constant,
    add_input,
    add_output,
    add_weighted_sum,
    create_neural_graph,
)

SOURCE_COMMIT = "8c166f97d2101c97baced703af671b4c0aac1347"


def case(weight, bias, rate, seeds, samples):
    graph = create_neural_graph("go-scalar-training")
    add_input(graph, "x", "x")
    add_constant(graph, "one", 1.0)
    add_weighted_sum(
        graph,
        "affine",
        [
            WeightedInput(
                "one", bias, "bias-edge", {"nn.trainable": True, "nn.param": "a-bias"}
            ),
            WeightedInput(
                "x",
                weight,
                "weight-edge",
                {"nn.trainable": True, "nn.param": "z-weight"},
            ),
        ],
    )
    add_output(graph, "y", "affine", "y", edge_id="output-edge")
    module = compile_neural_graph_to_training_bytecode(graph)
    state = create_neural_training_state(
        module,
        learning_rate=rate,
        sequence_id="ordered-demo",
        gradient_buffers=dict(zip(("z-weight", "a-bias"), seeds, strict=True)),
    )
    steps = []
    for index, (x, target) in enumerate(samples):
        result, state = run_neural_bytecode_training_step(
            module,
            state,
            x=x,
            target=target,
            sequence_id="ordered-demo",
            sample_index=index,
        )
        current = result["current_gradients"]
        accumulated = result["accumulated_gradients"]
        steps.append(
            [
                x,
                target,
                result["prediction"],
                result["loss"],
                current["z-weight"],
                current["a-bias"],
                accumulated["z-weight"],
                accumulated["a-bias"],
                state.parameters["z-weight"],
                state.parameters["a-bias"],
            ]
        )
    return {
        "initial": [weight, bias, rate, *seeds],
        "model_id": module.model_id,
        "steps": steps,
    }


def main():
    rng = random.Random(37)
    cases = [
        case(0.75, -0.5, 0.125, (0.25, -0.125), [(2.0, -0.25), (-0.25, 1.5)]),
        case(1.0 + 2**-27, -1.0, 0.0625, (0.0, 0.0), [(1.0 - 2**-27, 1.0)]),
        case(-0.0, 0.0, 0.125, (0.0, 0.0), [(-0.0, -0.0)]),
        case(0.0, 0.0, 4e307, (0.0, 0.0), [(2.0, -1.0)]),
    ]
    for _ in range(8):
        weight, bias = rng.uniform(-2.0, 2.0), rng.uniform(-2.0, 2.0)
        seeds = (rng.uniform(-0.5, 0.5), rng.uniform(-0.5, 0.5))
        samples = [(rng.uniform(-2.0, 2.0), rng.uniform(-3.0, 3.0)) for _ in range(5)]
        cases.append(case(weight, bias, rng.uniform(0.01, 0.09), seeds, samples))
    metadata = {
        "source_commit": SOURCE_COMMIT,
        "initial_fields": [
            "weight",
            "bias",
            "learning_rate",
            "incoming_dw",
            "incoming_db",
        ],
        "step_fields": [
            "x",
            "target",
            "prediction",
            "loss",
            "dw",
            "db",
            "sum_dw",
            "sum_db",
            "next_w",
            "next_b",
        ],
    }
    metadata_text = json.dumps(metadata, ensure_ascii=True, allow_nan=False)
    print(metadata_text[:-1] + ', "cases": [')
    for index, item in enumerate(cases):
        delimiter = "," if index != len(cases) - 1 else ""
        print(
            "  " + json.dumps(item, allow_nan=False, separators=(",", ":")) + delimiter
        )
    print("]}")


if __name__ == "__main__":
    main()
