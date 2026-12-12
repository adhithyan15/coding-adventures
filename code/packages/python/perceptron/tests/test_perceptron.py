from __future__ import annotations

import io
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager, redirect_stdout

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    run_main,
)
from perceptron import Perceptron


def test_constructor_preserves_training_configuration() -> None:
    model = Perceptron(learning_rate=0.25, epochs=12)
    assert model.lr == 0.25
    assert model.epochs == 12
    assert model.weights is None
    assert model.bias == 0.0


def test_predict_before_fit_raises() -> None:
    with _raises(ValueError, match="has not been trained"):
        Perceptron().predict([[0.0, 0.0]])


def test_fit_learns_and_gate_with_bounded_logging() -> None:
    features = [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]]
    labels = [[0.0], [0.0], [0.0], [1.0]]
    model = Perceptron(learning_rate=0.8, epochs=5000)

    buf = io.StringIO()
    with redirect_stdout(buf):
        model.fit(features, labels, log_steps=5001)

    assert model.weights is not None
    assert (model.weights.rows, model.weights.cols) == (2, 1)
    predictions = model.predict(features)
    assert len(predictions) == len(labels)
    assert all(0.0 <= prediction <= 1.0 for prediction in predictions)
    assert all(prediction < 0.2 for prediction in predictions[:3])
    assert predictions[3] > 0.8
    output = buf.getvalue()
    assert output.count("Epoch") == 1


@contextmanager
def _raises(
    exc_type: type[BaseException],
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


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all perceptron tests into a deterministic Suite."""
    suite = Suite()
    suite.add(
        "test_constructor_preserves_training_configuration",
        _wrap(test_constructor_preserves_training_configuration),
    )
    suite.add("test_predict_before_fit_raises", _wrap(test_predict_before_fit_raises))
    suite.add(
        "test_fit_learns_and_gate_with_bounded_logging",
        _wrap(test_fit_learns_and_gate_with_bounded_logging),
    )
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
