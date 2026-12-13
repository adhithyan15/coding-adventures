"""Two fixed in-memory constructor mutants; source files are never overwritten."""
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PACKAGE / "tests"))
import test_normalization as tests

source = (PACKAGE / "src/ml_framework_torch/nn/normalization.py").read_text()
controls = (
    ("epsilon_checks_only_original_positive_value", "if normalized <= 0:",
     "if eps <= 0:", "LayerNorm",
     "test_epsilon_rejects_positive_fraction_underflow",
     "positive epsilon rounds to zero: expected ValueError"),
    ("momentum_rounds_before_range_check", "or not 0 <= momentum <= 1",
     "or not 0 <= float(momentum) <= 1", "BatchNorm1d",
     "test_fraction_momentum_bounds_do_not_round_into_acceptance",
     "original rational momentum: expected ValueError"),
)
for name, before, after, target_class, test_name, expected in controls:
    assert source.count(before) == 1, f"{name}: mutation anchor must be unique"
    namespace = {"__name__": "ml_framework_torch.nn.constructor_mutant",
                 "__package__": "ml_framework_torch.nn"}
    # Only this repository-owned source and the two closed edits above execute.
    exec(compile(source.replace(before, after), f"<mutant:{name}>", "exec"), namespace)  # noqa: S102
    original = getattr(tests, target_class)
    setattr(tests, target_class, namespace[target_class])
    try:
        getattr(tests.TestNormalizationNumericBoundary(), test_name)()
    except AssertionError as exc:
        assert str(exc) == expected, f"{name}: unrelated assertion: {exc}"
        print(f"REJECTED {name}: {exc}")
    else:
        raise AssertionError(f"{name}: mutant escaped")
    finally:
        setattr(tests, target_class, original)
