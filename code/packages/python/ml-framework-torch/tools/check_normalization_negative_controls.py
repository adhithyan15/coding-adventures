"""Run regression oracles against five in-memory normalization source mutants.

The original module/file is never replaced. Each variant is compiled in a fresh
namespace with normal relative imports; existing public-layer tests exercise its
classes. A named numerical assertion or detached-output assertion must fail.
Syntax/import errors do not count as detection. This is a bounded sensitivity
check, not a general mutation score or a source-equivalence proof.
"""

import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PACKAGE / "tests"))
import test_normalization as tests

source_path = PACKAGE / "src/ml_framework_torch/nn/normalization.py"
source = source_path.read_text()
controls = (
    (
        "detached_output",
        "return _LayerNormFunction.apply(x, self.weight, self.bias, self.eps)",
        "return _LayerNormFunction().forward(x, self.weight, self.bias, self.eps)",
        "LayerNorm",
        "test_layer_norm_nonuniform_weight_backward_matches_exact_oracle",
        "LayerNorm public backward did not reach leaves",
    ),
    (
        "batch_norm_missing_training_reductions",
        "grad - mean_grad - normalized[index] * mean_grad_normalized",
        "grad",
        "BatchNorm1d",
        "test_batch_norm_training_input_and_affine_gradients",
        "coordinate",
    ),
    (
        "batch_norm_eval_uses_training_reductions",
        "if training:\n                    grad_x[index]",
        "if True:\n                    grad_x[index]",
        "BatchNorm1d",
        "test_batch_norm_evaluation_uses_fixed_running_statistics",
        "coordinate",
    ),
    (
        "layer_norm_reduces_across_batch_rows",
        "mean_q = sum(q) / features",
        "mean_q = sum(weight_snapshot[0] * grad_output.data[r * features] for r in range(rows)) / rows",
        "LayerNorm",
        "test_layer_norm_nonuniform_weight_backward_matches_exact_oracle",
        "coordinate",
    ),
    (
        "layer_norm_weight_outside_reductions",
        "q[col] - mean_q - normalized[index] * mean_qz",
        "weight_snapshot[col] * (grad_output.data[index] - sum(grad_output.data[start:start + features]) / features - normalized[index] * sum(grad_output.data[start + c] * normalized[start + c] for c in range(features)) / features)",
        "LayerNorm",
        "test_layer_norm_nonuniform_weight_backward_matches_exact_oracle",
        "coordinate",
    ),
)
for name, before, after, class_name, test_name, expected in controls:
    assert source.count(before) == 1, f"{name}: mutation anchor must be unique"
    namespace = {"__name__": "ml_framework_torch.nn.normalization_mutant",
                 "__package__": "ml_framework_torch.nn"}
    # Only the repository-owned normalization source and fixed edits above run.
    exec(compile(source.replace(before, after), f"<mutant:{name}>", "exec"), namespace)  # noqa: S102
    original_class = getattr(tests, class_name)
    setattr(tests, class_name, namespace[class_name])
    try:
        getattr(tests.TestNormalizationAutograd(), test_name)()
    except AssertionError as exc:
        assert expected in str(exc), f"{name}: unrelated assertion: {exc}"
        print(f"REJECTED {name}: {exc}")
    else:
        raise AssertionError(f"{name}: mutant survived {test_name}")
    finally:
        setattr(tests, class_name, original_class)
