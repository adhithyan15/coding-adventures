"""Tests for the layers module."""

import sys

from coding_adventures_test_bootstrap import (
    FuzzOptions,
    PbtOptions,
    check_property,
    fuzz_function,
    gen_constant,
    gen_int,
    gen_list,
)
from ml_framework_core import Tensor, no_grad

import ml_framework_keras.layers as layers_module
from _harness import raises
from ml_framework_keras.layers import (
    BatchNormalization,
    Dense,
    Dropout,
    Embedding,
    Flatten,
    Input,
    Layer,
    LayerNorm,
    LayerNormalization,
    ReLU,
    Softmax,
)


class TestLayerBase:
    def test_default_name(self):
        layer = Layer()
        assert layer._name == "layer"

    def test_custom_name(self):
        layer = Layer(name="my_layer")
        assert layer._name == "my_layer"

    def test_not_built_initially(self):
        layer = Layer()
        assert not layer._built

    def test_empty_weights(self):
        layer = Layer()
        assert layer.trainable_weights == []
        assert layer.non_trainable_weights == []

    def test_count_params_empty(self):
        layer = Layer()
        assert layer.count_params() == 0

    def test_get_config(self):
        layer = Layer(name="test")
        config = layer.get_config()
        assert config["name"] == "test"

    def test_repr(self):
        layer = Layer(name="my_layer")
        assert "my_layer" in repr(layer)

    def test_call_raises_not_implemented(self):
        layer = Layer()
        with raises(NotImplementedError):
            layer(Tensor.from_list([1.0]))

    def test_add_weight_glorot(self):
        layer = Layer()
        param = layer.add_weight("w", (4, 3), initializer="glorot_uniform")
        assert param.shape == (4, 3)
        assert param.requires_grad
        assert len(layer.trainable_weights) == 1

    def test_add_weight_zeros(self):
        layer = Layer()
        param = layer.add_weight("b", (5,), initializer="zeros")
        assert all(v == 0.0 for v in param.data)

    def test_add_weight_ones(self):
        layer = Layer()
        param = layer.add_weight("g", (3,), initializer="ones")
        assert all(v == 1.0 for v in param.data)

    def test_add_weight_non_trainable(self):
        layer = Layer()
        layer.add_weight("w", (3,), trainable=False)
        assert len(layer.trainable_weights) == 0
        assert len(layer.non_trainable_weights) == 1

    def test_add_weight_unknown_initializer(self):
        layer = Layer()
        param = layer.add_weight("w", (3,), initializer="random_normal")
        assert param.shape == (3,)


class TestDense:
    def test_basic_forward(self):
        dense = Dense(4)
        x = Tensor.from_list([[1.0, 2.0, 3.0]], shape=(1, 3))
        y = dense(x)
        assert y.shape == (1, 4)

    def test_lazy_build(self):
        dense = Dense(4)
        assert dense.kernel is None
        x = Tensor.from_list([[1.0, 2.0]], shape=(1, 2))
        dense(x)
        assert dense.kernel is not None
        assert dense.kernel.shape == (2, 4)

    def test_with_activation(self):
        dense = Dense(4, activation="relu")
        x = Tensor.from_list([[1.0, -1.0]], shape=(1, 2))
        y = dense(x)
        assert y.shape == (1, 4)
        # ReLU: no negative values in output
        for val in y.data:
            assert val >= 0.0

    def test_no_bias(self):
        dense = Dense(3, use_bias=False)
        x = Tensor.from_list([[1.0, 2.0]], shape=(1, 2))
        dense(x)
        assert dense.bias is None
        # Only kernel weight, no bias
        assert len(dense.trainable_weights) == 1

    def test_with_bias(self):
        dense = Dense(3, use_bias=True)
        x = Tensor.from_list([[1.0, 2.0]], shape=(1, 2))
        dense(x)
        assert dense.bias is not None
        assert len(dense.trainable_weights) == 2

    def test_batch_processing(self):
        dense = Dense(2)
        x = Tensor.from_list([[1.0, 2.0], [3.0, 4.0]], shape=(2, 2))
        y = dense(x)
        assert y.shape == (2, 2)

    def test_get_config(self):
        dense = Dense(128, activation="relu", use_bias=False)
        config = dense.get_config()
        assert config["units"] == 128
        assert config["activation"] == "relu"
        assert config["use_bias"] is False

    def test_get_config_no_activation(self):
        dense = Dense(64)
        config = dense.get_config()
        assert config["activation"] is None

    def test_repr(self):
        dense = Dense(128, activation="relu")
        assert "128" in repr(dense)
        assert "relu" in repr(dense)

    def test_count_params(self):
        dense = Dense(4, use_bias=True)
        x = Tensor.from_list([[1.0, 2.0, 3.0]], shape=(1, 3))
        dense(x)
        # kernel: 3*4=12, bias: 4 → total 16
        assert dense.count_params() == 16

    def test_build_requires_shape(self):
        dense = Dense(4)
        with raises(ValueError, match="requires an input shape"):
            dense.build(None)


class TestDropout:
    def test_training_mode_changes_values(self):
        dropout = Dropout(0.99)  # Very high rate for testing
        x = Tensor.from_list([1.0] * 100, shape=(10, 10))
        y = dropout(x, training=True)
        # With 99% dropout, most values should be 0
        zeros = sum(1 for v in y.data if v == 0.0)
        assert zeros > 50  # probabilistic, but very likely

    def test_inference_mode_passthrough(self):
        dropout = Dropout(0.5)
        x = Tensor.from_list([1.0, 2.0, 3.0])
        y = dropout(x, training=False)
        assert y.data == [1.0, 2.0, 3.0]

    def test_zero_rate_passthrough(self):
        dropout = Dropout(0.0)
        x = Tensor.from_list([1.0, 2.0])
        y = dropout(x, training=True)
        assert y.data == [1.0, 2.0]

    def test_invalid_rate(self):
        with raises(ValueError, match="Dropout rate"):
            Dropout(1.0)
        with raises(ValueError, match="Dropout rate"):
            Dropout(-0.1)

    def test_get_config(self):
        dropout = Dropout(0.3)
        config = dropout.get_config()
        assert config["rate"] == 0.3

    def test_repr(self):
        dropout = Dropout(0.5)
        assert "0.5" in repr(dropout)

    def test_no_weights(self):
        dropout = Dropout(0.5)
        assert dropout.trainable_weights == []


class TestBatchNormalization:
    def test_basic_forward_training(self):
        bn = BatchNormalization()
        x = Tensor.from_list([[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]], shape=(3, 2))
        y = bn(x, training=True)
        assert y.shape == (3, 2)

    def test_normalizes_to_zero_mean(self):
        bn = BatchNormalization()
        x = Tensor.from_list([[1.0, 10.0], [3.0, 20.0], [5.0, 30.0]], shape=(3, 2))
        y = bn(x, training=True)
        # Each feature should have approximately zero mean
        for j in range(2):
            col_mean = sum(y.data[i * 2 + j] for i in range(3)) / 3
            assert abs(col_mean) < 1e-5

    def test_inference_mode(self):
        bn = BatchNormalization()
        x = Tensor.from_list([[1.0, 2.0], [3.0, 4.0]], shape=(2, 2))
        # First call in training to set running stats
        bn(x, training=True)
        # Then inference
        y = bn(x, training=False)
        assert y.shape == (2, 2)

    def test_has_trainable_weights(self):
        bn = BatchNormalization()
        x = Tensor.from_list([[1.0, 2.0], [3.0, 4.0]], shape=(2, 2))
        bn(x, training=True)
        # gamma and beta
        assert len(bn.trainable_weights) == 2

    def test_get_config(self):
        bn = BatchNormalization(epsilon=1e-5, momentum=0.9)
        config = bn.get_config()
        assert config["epsilon"] == 1e-5
        assert config["momentum"] == 0.9

    def test_repr(self):
        bn = BatchNormalization()
        assert "BatchNormalization" in repr(bn)


class TestLayerNormalization:
    def test_basic_forward(self):
        ln = LayerNormalization()
        x = Tensor.from_list([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]], shape=(2, 3))
        y = ln(x)
        assert y.shape == (2, 3)

    def test_normalizes_each_sample(self):
        ln = LayerNormalization()
        x = Tensor.from_list([[1.0, 2.0, 3.0], [10.0, 20.0, 30.0]], shape=(2, 3))
        y = ln(x)
        # Each row should have approximately zero mean
        for i in range(2):
            row = y.data[i * 3 : (i + 1) * 3]
            row_mean = sum(row) / 3
            assert abs(row_mean) < 1e-5

    def test_has_weights(self):
        ln = LayerNormalization()
        x = Tensor.from_list([[1.0, 2.0]], shape=(1, 2))
        ln(x)
        assert len(ln.trainable_weights) == 2

    def test_alias(self):
        assert LayerNorm is LayerNormalization

    def test_get_config(self):
        ln = LayerNormalization(epsilon=1e-4)
        config = ln.get_config()
        assert config["epsilon"] == 1e-4


class TestFlatten:
    def test_basic(self):
        flatten = Flatten()
        x = Tensor.from_list([1.0, 2.0, 3.0, 4.0, 5.0, 6.0], shape=(1, 2, 3))
        y = flatten(x)
        assert y.shape == (1, 6)
        assert y.data == [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]

    def test_batch_preserved(self):
        flatten = Flatten()
        x = Tensor.zeros(3, 2, 4)
        y = flatten(x)
        assert y.shape == (3, 8)

    def test_get_config(self):
        flatten = Flatten()
        config = flatten.get_config()
        assert "name" in config

    def test_repr(self):
        assert "Flatten" in repr(Flatten())


class TestEmbedding:
    def test_basic_lookup(self):
        embed = Embedding(10, 4)
        indices = Tensor.from_list([0.0, 1.0, 2.0], shape=(3,))
        y = embed(indices)
        assert y.shape == (3, 4)

    def test_2d_input(self):
        embed = Embedding(10, 3)
        indices = Tensor.from_list([[0.0, 1.0], [2.0, 3.0]], shape=(2, 2))
        y = embed(indices)
        assert y.shape == (2, 2, 3)

    def test_out_of_range_raises(self):
        embed = Embedding(5, 3)
        indices = Tensor.from_list([10.0], shape=(1,))
        embed.build((1,))
        with raises(IndexError):
            embed(indices)

    def test_has_weights(self):
        embed = Embedding(100, 32)
        indices = Tensor.from_list([0.0], shape=(1,))
        embed(indices)
        assert len(embed.trainable_weights) == 1
        assert embed.trainable_weights[0].shape == (100, 32)

    def test_get_config(self):
        embed = Embedding(100, 64)
        config = embed.get_config()
        assert config["input_dim"] == 100
        assert config["output_dim"] == 64

    def test_repr(self):
        embed = Embedding(100, 64)
        assert "100" in repr(embed)
        assert "64" in repr(embed)

    def test_scalar_and_multidimensional_inputs_preserve_shape(self):
        embed = Embedding(4, 2)
        scalar = Tensor([2.0], ())
        matrix = Tensor([2.0, 0.0, 2.0, 1.0], (2, 2))
        embed(scalar)
        embed.embeddings.data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]

        scalar_output = embed(scalar)
        matrix_output = embed(matrix)

        assert scalar_output.shape == (2,)
        assert scalar_output.data == [5.0, 6.0]
        assert matrix_output.shape == (2, 2, 2)
        assert matrix_output.data == [5.0, 6.0, 1.0, 2.0, 5.0, 6.0, 3.0, 4.0]

    def test_empty_input_has_appended_embedding_dimension_and_zero_gradient(self):
        embed = Embedding(4, 2)
        indices = Tensor([], (2, 0))
        output = embed(indices)
        assert output.shape == (2, 0, 2)
        assert output.data == []

        output.sum().backward()
        assert embed.embeddings.grad is not None
        assert embed.embeddings.grad.shape == (4, 2)
        assert embed.embeddings.grad.data == [0.0] * 8

    def test_exact_integer_indices_and_reject_fractional_nonfinite_and_other_types(self):
        embed = Embedding(4, 2)
        output = embed(Tensor([2, 0], (2,)))
        assert output.shape == (2, 2)

        for value in (1.25, float("nan"), float("inf"), -float("inf")):
            with raises(ValueError):
                embed(Tensor([value], (1,)))
        for value in (True, "1"):
            with raises(TypeError):
                embed(Tensor([value], (1,)))

    def test_huge_exact_integer_indices_are_range_checked_without_float_conversion(self):
        embed = Embedding(4, 2)
        for value in (10**400, -(10**400)):
            with raises(IndexError):
                embed(Tensor([value], (1,)))

    def test_oversized_positive_integer_raises_bounded_index_error(self):
        self._assert_bounded_index_error(10**5000)

    def test_oversized_negative_integer_raises_bounded_index_error(self):
        self._assert_bounded_index_error(-(10**5000))

    def test_oversized_integer_regressions_reject_old_formatter(self):
        original_validate = layers_module._validate_embedding_indices
        observed_signs: list[bool] = []

        def old_formatter(indices, input_dim):
            for value in indices.data:
                if type(value) is int and (value < 0 or value >= input_dim):
                    observed_signs.append(value > 0)
                    raise IndexError(
                        f"Embedding index {value} out of range [0, {input_dim})"
                    )
            return original_validate(indices, input_dim)

        try:
            layers_module._validate_embedding_indices = old_formatter
            for regression in (
                self.test_oversized_positive_integer_raises_bounded_index_error,
                self.test_oversized_negative_integer_raises_bounded_index_error,
            ):
                # The intended failure is the old decimal conversion, not an
                # import/setup error or merely any exception from the test.
                with raises(ValueError, match=r"Exceeds the limit \(4300 digits\)"):
                    regression()
        finally:
            layers_module._validate_embedding_indices = original_validate
        assert observed_signs == [True, False]
        assert sys.get_int_max_str_digits() == 4300

    def test_oversized_integer_regressions_reject_unbounded_error_message(self):
        original_validate = layers_module._validate_embedding_indices
        observed_signs: list[bool] = []

        def oversized_message(indices, input_dim):
            for value in indices.data:
                if type(value) is int and (value < 0 or value >= input_dim):
                    observed_signs.append(value > 0)
                    raise IndexError("X" * 81)
            return original_validate(indices, input_dim)

        try:
            layers_module._validate_embedding_indices = oversized_message
            for regression in (
                self.test_oversized_positive_integer_raises_bounded_index_error,
                self.test_oversized_negative_integer_raises_bounded_index_error,
            ):
                with raises(AssertionError, match="Embedding range diagnostic is unbounded"):
                    regression()
        finally:
            layers_module._validate_embedding_indices = original_validate
        assert observed_signs == [True, False]
        assert sys.get_int_max_str_digits() == 4300

    @staticmethod
    def _assert_bounded_index_error(value: int) -> None:
        # Range rejection must not decimal-format arbitrary caller integers:
        # Python's existing digit guard must remain enabled, not be relaxed.
        guard = sys.get_int_max_str_digits()
        assert guard == 4300
        embed = Embedding(4, 2)
        embed.build((1,))
        before = list(embed.embeddings.data)
        try:
            embed(Tensor([value], (1,)))
        except IndexError as error:
            assert len(str(error)) <= 80, "Embedding range diagnostic is unbounded"
        else:
            raise AssertionError("out-of-range exact integer was accepted")
        assert sys.get_int_max_str_digits() == guard
        assert embed.embeddings.data == before
        assert embed.embeddings.grad is None

    def test_constructor_requires_positive_exact_nonboolean_dimensions(self):
        for dimensions in (
            (True, 2),
            (2, False),
            (2.5, 2),
            (2, 1.5),
            (0, 2),
            (2, 0),
            (-1, 2),
            (2, -1),
        ):
            with raises((TypeError, ValueError)):
                Embedding(*dimensions)

    def test_embedding_lookup_scatter_add_matches_finite_differences(self):
        embed = Embedding(4, 2)
        indices = Tensor([2.0, 0.0, 2.0], (3,))
        embed(indices)
        table = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]
        embed.embeddings.data = list(table)
        upstream = Tensor([1.0, 2.0, 3.0, 4.0, 5.0, 6.0], (3, 2))

        output = embed(indices)
        assert output.shape == (3, 2)
        assert output.data == [5.0, 6.0, 1.0, 2.0, 5.0, 6.0]
        assert output.requires_grad is True and output.grad_fn is not None
        (output * upstream).sum().backward()

        gradient = embed.embeddings.grad
        assert gradient is not None
        assert gradient.shape == (4, 2)
        assert gradient.data == [3.0, 4.0, 0.0, 0.0, 6.0, 8.0, 0.0, 0.0]

        def scalar_objective(values: list[float]) -> float:
            return sum(
                values[row * 2 + column] * upstream.data[batch * 2 + column]
                for batch, row in enumerate((2, 0, 2))
                for column in range(2)
            )

        epsilon = 1e-5
        for coordinate, analytical in enumerate(gradient.data):
            plus = list(table)
            minus = list(table)
            plus[coordinate] += epsilon
            minus[coordinate] -= epsilon
            numerical = (scalar_objective(plus) - scalar_objective(minus)) / (
                2 * epsilon
            )
            assert abs(numerical - analytical) < 1e-7

    def test_forward_owns_output_and_backward_uses_index_snapshot(self):
        embed = Embedding(4, 2)
        indices = Tensor([2.0, 0.0, 2.0], (3,))
        embed(indices)
        embed.embeddings.data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]
        output = embed(indices)
        assert output.data is not embed.embeddings.data
        output.data[0] = -100.0
        indices.data[:] = [1.0, 1.0, 1.0]

        output.sum().backward()
        assert embed.embeddings.grad is not None
        assert embed.embeddings.grad.data == [1.0, 1.0, 0.0, 0.0, 2.0, 2.0, 0.0, 0.0]
        assert embed.embeddings.data == [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]

    def test_no_grad_keeps_lookup_values_but_suppresses_graph(self):
        embed = Embedding(4, 2)
        indices = Tensor([2.0, 0.0], (2,))
        embed(indices)
        embed.embeddings.data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]

        with no_grad():
            output = embed(indices)

        assert output.data == [5.0, 6.0, 1.0, 2.0]
        assert output.requires_grad is False and output.grad_fn is None
        assert embed.embeddings.requires_grad is True

    def test_public_sequential_fit_updates_only_selected_embedding_rows(self):
        from ml_framework_keras.models import Sequential
        from ml_framework_keras.optimizers import SGD

        embed = Embedding(4, 2)
        model = Sequential([embed])
        indices = Tensor([2.0, 0.0, 2.0], (3,))
        targets = Tensor([0.0] * 6, (3, 2))
        model(indices)
        embed.embeddings.data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]
        before = list(embed.embeddings.data)
        model.compile(optimizer=SGD(learning_rate=0.1), loss="mse")

        history = model.fit(indices, targets, epochs=1, batch_size=3, verbose=0)

        assert len(history.history["loss"]) == 1
        assert embed.embeddings.grad is not None
        assert embed.embeddings.data != before
        assert embed.embeddings.data[2:4] == before[2:4]
        assert embed.embeddings.data[6:8] == before[6:8]

    def test_generated_index_sequences_match_an_independent_gradient_oracle(self):
        verdict = check_property(
            20261212,
            gen_list(gen_int(0, 3), min_len=0, max_len=6),
            self._gradient_oracle_holds,
            PbtOptions(num_tests=64, ci=False),
        )
        assert verdict.passed, verdict.message

    def test_bounded_fuzz_checks_lookup_and_scatter(self):
        def target(data: bytes) -> None:
            rows = [byte % 4 for byte in data[:8]]
            assert self._gradient_oracle_holds(rows)

        report = fuzz_function(
            target,
            [b"", b"\x00", b"\x02\x00\x02", b"\x01\x01\x00\x01"],
            FuzzOptions(
                max_iterations=64,
                seed=5612026,
                max_input_len=8,
                base_energy=1,
                minimize_budget=0,
            ),
            coverage="auto",
        )
        assert report.iterations == 64
        assert report.total_edges > 0
        assert not report.crashes
        assert report.timeouts == 0 and report.ooms == 0

    def test_gradient_property_rejects_last_write_duplicate_mutant(self):
        lookup_type = layers_module._EmbeddingLookupFunction
        original_backward = lookup_type.backward

        def last_write_mutant(function, grad_output):
            embeddings = function.saved_tensors[0]
            rows = function.saved_metadata["rows"]
            output_dim = function.saved_metadata["output_dim"]
            values = [0.0] * len(embeddings.data)
            for batch_index, row in enumerate(rows):
                source = batch_index * output_dim
                destination = row * output_dim
                for column in range(output_dim):
                    values[destination + column] = grad_output.data[
                        source + column
                    ]
            gradient = Tensor(values, function.saved_metadata["weight_shape"])
            return gradient, None, None, None

        try:
            lookup_type.backward = last_write_mutant
            verdict = check_property(
                31,
                gen_constant([2, 0, 2]),
                self._gradient_oracle_holds,
                PbtOptions(num_tests=1, ci=False),
            )
        finally:
            lookup_type.backward = original_backward
        assert verdict.passed is False

    def test_gradient_property_rejects_wrong_row_mutant(self):
        original_validate = layers_module._validate_embedding_indices

        def wrong_row_mutant(indices, input_dim):
            return [
                (row + 1) % input_dim
                for row in original_validate(indices, input_dim)
            ]

        try:
            layers_module._validate_embedding_indices = wrong_row_mutant
            verdict = check_property(
                32,
                gen_constant([2, 0, 2]),
                self._gradient_oracle_holds,
                PbtOptions(num_tests=1, ci=False),
            )
        finally:
            layers_module._validate_embedding_indices = original_validate
        assert verdict.passed is False

    @staticmethod
    def _gradient_oracle_holds(rows: list[int]) -> bool:
        embed = Embedding(4, 2)
        table = [0.25 * (index + 1) for index in range(8)]
        embed(Tensor([float(row) for row in rows], (len(rows),)))
        embed.embeddings.data = list(table)
        upstream_data = [
            float((batch + 1) * (column + 1))
            for batch in range(len(rows))
            for column in range(2)
        ]
        upstream = Tensor(upstream_data, (len(rows), 2))
        indices = Tensor([float(row) for row in rows], (len(rows),))
        output = embed(indices)
        if not output.requires_grad or output.grad_fn is None:
            return False
        (output * upstream).sum().backward()
        gradient = embed.embeddings.grad
        if gradient is None:
            return False

        expected_output = [
            table[row * 2 + column]
            for row in rows
            for column in range(2)
        ]
        expected_gradient = [0.0] * len(table)
        for batch, row in enumerate(rows):
            for column in range(2):
                expected_gradient[row * 2 + column] += upstream_data[
                    batch * 2 + column
                ]
        return (
            output.data == expected_output
            and gradient.data == expected_gradient
            and gradient.shape == (4, 2)
        )


class TestInput:
    def test_creation(self):
        inp = Input(shape=(784,))
        assert inp.shape == (784,)

    def test_with_name(self):
        inp = Input(shape=(784,), name="my_input")
        assert inp._name == "my_input"

    def test_repr(self):
        inp = Input(shape=(784,))
        assert "784" in repr(inp)


class TestReLULayer:
    def test_forward(self):
        layer = ReLU()
        x = Tensor.from_list([-1.0, 0.0, 1.0, 2.0])
        y = layer(x)
        assert y.data == [0.0, 0.0, 1.0, 2.0]

    def test_repr(self):
        assert "ReLU" in repr(ReLU())


class TestSoftmaxLayer:
    def test_forward(self):
        layer = Softmax()
        x = Tensor.from_list([1.0, 2.0, 3.0])
        y = layer(x)
        assert abs(sum(y.data) - 1.0) < 1e-6

    def test_custom_axis(self):
        layer = Softmax(axis=-1)
        config = layer.get_config()
        assert config["axis"] == -1

    def test_repr(self):
        assert "Softmax" in repr(Softmax())
