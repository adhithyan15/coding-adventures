"""Tests for tf.keras.layers — neural network building blocks."""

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

import ml_framework_tf as tf
import ml_framework_tf.keras.layers as layers_module
from _harness import raises
from ml_framework_tf.keras.layers import (
    BatchNormalization,
    Dense,
    Dropout,
    Embedding,
    Flatten,
    Input,
    Layer,
    LayerNormalization,
    ReLU,
    Softmax,
)


class TestDense:
    def test_output_shape(self):
        layer = Dense(64, input_dim=10)
        x = Tensor.randn(4, 10)
        y = layer(x)
        assert y.shape == (4, 64)

    def test_lazy_build(self):
        layer = Dense(32)
        assert not layer._built
        x = Tensor.randn(2, 8)
        y = layer(x)
        assert layer._built
        assert y.shape == (2, 32)

    def test_with_activation(self):
        layer = Dense(8, activation="relu", input_dim=4)
        x = Tensor.randn(2, 4)
        y = layer(x)
        assert y.shape == (2, 8)
        # ReLU means no negative values
        for val in y.data:
            assert val >= 0.0

    def test_no_bias(self):
        layer = Dense(4, use_bias=False, input_dim=3)
        assert layer.bias is None
        assert len(layer.trainable_weights) == 1  # only kernel

    def test_trainable_weights(self):
        layer = Dense(4, input_dim=3)
        weights = layer.trainable_weights
        assert len(weights) == 2  # kernel + bias

    def test_repr(self):
        layer = Dense(64, activation="relu")
        assert "Dense" in repr(layer)


class TestFlatten:
    def test_3d_to_2d(self):
        x = Tensor.randn(4, 3, 8)
        flat = Flatten()(x)
        assert flat.shape == (4, 24)

    def test_2d_passthrough(self):
        x = Tensor.randn(4, 10)
        flat = Flatten()(x)
        assert flat.shape == (4, 10)

    def test_repr(self):
        assert "Flatten" in repr(Flatten())


class TestDropout:
    def test_training_mode(self):
        dropout = Dropout(rate=0.5)
        dropout.training = True
        x = Tensor.ones(100)
        y = dropout(x)
        # Some values should be zero, others scaled
        num_zeros = sum(1 for v in y.data if v == 0.0)
        assert num_zeros > 10  # statistical check
        assert num_zeros < 90

    def test_eval_mode(self):
        dropout = Dropout(rate=0.5)
        dropout.training = False
        x = Tensor.ones(10)
        y = dropout(x)
        assert y.data == [1.0] * 10

    def test_rate_zero(self):
        dropout = Dropout(rate=0.0)
        dropout.training = True
        x = Tensor.ones(10)
        y = dropout(x)
        assert y.data == [1.0] * 10

    def test_invalid_rate(self):
        with raises(ValueError):
            Dropout(rate=1.0)

    def test_repr(self):
        assert "0.3" in repr(Dropout(rate=0.3))


class TestBatchNormalization:
    def test_output_shape(self):
        bn = BatchNormalization()
        x = Tensor.randn(4, 8)
        y = bn(x)
        assert y.shape == (4, 8)

    def test_training_normalizes(self):
        bn = BatchNormalization()
        bn.training = True
        # Create data with known mean/var
        data = [10.0] * 8 + [20.0] * 8  # two samples
        x = Tensor(data, (2, 8))
        y = bn(x)
        # After normalization, values should be close to -1 and +1
        assert abs(y.data[0] - y.data[8]) > 0.1

    def test_eval_uses_running_stats(self):
        bn = BatchNormalization()
        bn.training = True
        x = Tensor.randn(4, 4)
        bn(x)  # update running stats
        bn.training = False
        y = bn(x)
        assert y.shape == x.shape

    def test_trainable_weights(self):
        bn = BatchNormalization()
        x = Tensor.randn(4, 4)
        bn(x)  # triggers build
        assert len(bn.trainable_weights) == 2  # gamma + beta

    def test_invalid_ndim(self):
        bn = BatchNormalization()
        x = Tensor.from_list([1.0, 2.0, 3.0])
        with raises(ValueError, match="2-D"):
            bn(x)


class TestLayerNormalization:
    def test_output_shape(self):
        ln = LayerNormalization()
        x = Tensor.randn(4, 8)
        y = ln(x)
        assert y.shape == (4, 8)

    def test_per_sample_normalization(self):
        ln = LayerNormalization()
        x = Tensor.from_list([[10.0, 20.0, 30.0, 40.0]])
        y = ln(x)
        # Mean of normalized output should be ~0
        mean = sum(y.data) / len(y.data)
        assert abs(mean) < 0.1

    def test_trainable_weights(self):
        ln = LayerNormalization()
        x = Tensor.randn(2, 4)
        ln(x)
        assert len(ln.trainable_weights) == 2


class TestEmbedding:
    def test_output_shape(self):
        embed = Embedding(100, 16)
        indices = Tensor.from_list([0.0, 5.0, 10.0])
        y = embed(indices)
        assert y.shape == (3, 16)

    def test_lookup_values(self):
        embed = Embedding(10, 4)
        indices = Tensor.from_list([0.0])
        y = embed(indices)
        # Should match the first row of the weight matrix
        assert y.data == embed.embeddings.data[:4]

    def test_out_of_range(self):
        embed = Embedding(10, 4)
        indices = Tensor.from_list([10.0])
        with raises(IndexError):
            embed(indices)

    def test_trainable_weights(self):
        embed = Embedding(10, 4)
        assert len(embed.trainable_weights) == 1

    def test_gradient_tape_training_with_repeated_indices(self):
        """Embedding lookup participates in the public training path."""
        embed = Embedding(4, 2)
        embed.embeddings.data = [
            1.0,
            2.0,
            3.0,
            4.0,
            5.0,
            6.0,
            7.0,
            8.0,
        ]
        indices = Tensor([2.0, 0.0, 2.0], (3,))
        upstream = Tensor.from_list([[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]])

        with tf.GradientTape() as tape:
            output = embed(indices)
            loss = tf.reduce_sum(output * upstream)

        weight_gradient, index_gradient = tape.gradient(
            loss, [embed.embeddings, indices]
        )
        assert output.data == [5.0, 6.0, 1.0, 2.0, 5.0, 6.0]
        assert output.shape == (3, 2)
        assert output.requires_grad is True and output.grad_fn is not None
        assert loss.data == [89.0]
        assert weight_gradient is not None
        # Independent scatter-add oracle: selected row contributions sum.
        assert weight_gradient.shape == (4, 2)
        assert weight_gradient.data == [3.0, 4.0, 0.0, 0.0, 6.0, 8.0, 0.0, 0.0]
        assert index_gradient is None

        # Finite-difference every table coordinate against a separate scalar
        # list-arithmetic objective, independent of the autograd operation.
        def scalar_objective(table_values: list[float]) -> float:
            return sum(
                table_values[row * 2 + column]
                * upstream.data[batch_index * 2 + column]
                for batch_index, row in enumerate((2, 0, 2))
                for column in range(2)
            )

        epsilon = 1e-5
        base_table = list(embed.embeddings.data)
        for coordinate, analytical in enumerate(weight_gradient.data):
            plus = list(base_table)
            minus = list(base_table)
            plus[coordinate] += epsilon
            minus[coordinate] -= epsilon
            numerical = (
                scalar_objective(plus) - scalar_objective(minus)
            ) / (2 * epsilon)
            assert abs(numerical - analytical) < 1e-7

    def test_empty_rank_one_indices_have_empty_output_and_zero_weight_gradient(self):
        embed = Embedding(3, 2)
        indices = Tensor([], (0,))
        with tf.GradientTape() as tape:
            output = embed(indices)
            loss = output.sum()
        gradient = tape.gradient(loss, [embed.embeddings])[0]
        assert output.shape == (0, 2)
        assert output.data == []
        assert gradient is not None
        assert gradient.shape == (3, 2)
        assert gradient.data == [0.0] * 6

    def test_public_sgd_step_updates_only_selected_rows(self):
        embed = Embedding(3, 2)
        embed.embeddings.data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        indices = tf.constant([2.0, 0.0, 2.0])
        with tf.GradientTape() as tape:
            loss = tf.reduce_sum(embed(indices))
        gradients = tape.gradient(loss, [embed.embeddings])
        tf.keras.optimizers.SGD(learning_rate=0.1).apply_gradients(
            zip(gradients, [embed.embeddings], strict=True)
        )
        assert embed.embeddings.data == [0.9, 1.9, 3.0, 4.0, 4.8, 5.8]

    def test_core_no_grad_disables_lookup_graph_without_changing_forward(self):
        embed = Embedding(3, 2)
        embed.embeddings.data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        indices = tf.constant([2.0, 0.0])
        with no_grad():
            output = embed(indices)
        assert output.data == [5.0, 6.0, 1.0, 2.0]
        assert output.requires_grad is False and output.grad_fn is None
        assert embed.embeddings.requires_grad is True

    def test_output_owns_storage_and_backward_uses_forward_index_snapshot(self):
        embed = Embedding(3, 2)
        embed.embeddings.data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        indices = Tensor([2.0, 0.0, 2.0], (3,))
        with tf.GradientTape() as tape:
            output = embed(indices)
            loss = output.sum()
        assert output.data is not embed.embeddings.data
        output.data[0] = -100.0
        # A caller mutation after forward must not redirect scatter-add.
        indices.data[:] = [1.0, 1.0, 1.0]
        gradient = tape.gradient(loss, [embed.embeddings])[0]
        assert gradient is not None
        assert gradient.data == [1.0, 1.0, 0.0, 0.0, 2.0, 2.0]

    def test_rank_two_indices_remain_rejected(self):
        embed = Embedding(4, 2)
        with raises(ValueError, match="1-D"):
            embed(Tensor.from_list([[0.0, 1.0]]))

    def test_fractional_and_non_finite_indices_are_rejected(self):
        embed = Embedding(4, 2)
        for value in (1.25, float("nan"), float("inf"), -float("inf")):
            with raises(ValueError):
                embed(Tensor([value], (1,)))
        for value in (True, "1"):
            with raises(TypeError):
                embed(Tensor([value], (1,)))

    def test_negative_index_is_rejected_instead_of_using_python_from_end_indexing(self):
        embed = Embedding(4, 2)
        with raises(IndexError, match="out of range"):
            embed(Tensor([-1.0], (1,)))

    def test_huge_exact_integer_indices_are_range_checked_without_float_conversion(self):
        embed = Embedding(4, 2)
        for value in (10**400, -(10**400)):
            with raises(IndexError):
                embed(Tensor([value], (1,)))

    def _assert_huge_id_has_bounded_range_error(self, value):
        # A 5001-digit integer exceeds Python's default decimal-format guard.
        # The public lookup must reject it without formatting the whole ID.
        embed = tf.keras.layers.Embedding(4, 2)
        try:
            embed(Tensor([value], (1,)))
        except IndexError as exc:
            message = str(exc)
            assert "out of range" in message
            assert len(message) <= 80
        else:
            raise AssertionError("Huge exact integer index was accepted")

    def test_positive_5001_digit_index_has_bounded_range_error(self):
        self._assert_huge_id_has_bounded_range_error(10**5000)

    def test_negative_5001_digit_index_has_bounded_range_error(self):
        self._assert_huge_id_has_bounded_range_error(-(10**5000))

    def test_constructor_requires_positive_non_boolean_integers(self):
        for dimensions in (
            (True, 2),
            (2, False),
            (2.5, 2),
            (0, 2),
            (2, 0),
            (-1, 2),
            (2, -1),
        ):
            with raises((TypeError, ValueError)):
                Embedding(*dimensions)

    def test_gradient_property_over_generated_index_sequences(self):
        verdict = check_property(
            20261212,
            gen_list(gen_int(0, 3), min_len=0, max_len=6),
            self._gradient_oracle_holds,
            PbtOptions(num_tests=64, ci=False),
        )
        assert verdict.passed, verdict.message

    def test_bounded_fuzz_campaign_checks_lookup_and_scatter(self):
        def target(data: bytes) -> None:
            # Every byte selects a valid row; repeated bytes exercise collisions.
            rows = [byte % 4 for byte in data[:8]]
            assert self._gradient_oracle_holds(rows)

        report = fuzz_function(
            target,
            [b"", b"\x00", b"\x02\x00\x02", b"\x01\x01\x00\x01"],
            FuzzOptions(
                max_iterations=64,
                seed=5512026,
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
                gen_list(gen_int(0, 3), min_len=1, max_len=3),
                self._gradient_oracle_holds,
                PbtOptions(num_tests=1, ci=False),
            )
        finally:
            layers_module._validate_embedding_indices = original_validate
        assert verdict.passed is False

    @staticmethod
    def _gradient_oracle_holds(rows: list[int]) -> bool:
        """Compare output and gradient with independent list arithmetic."""
        embed = Embedding(4, 2)
        table = [0.25 * (index + 1) for index in range(8)]
        embed.embeddings.data = list(table)
        indices = Tensor([float(row) for row in rows], (len(rows),))
        upstream_data = [
            float((batch_index + 1) * (column + 1))
            for batch_index in range(len(rows))
            for column in range(2)
        ]
        upstream = Tensor(upstream_data, (len(rows), 2))
        with tf.GradientTape() as tape:
            output = embed(indices)
            loss = tf.reduce_sum(output * upstream)
        gradient = tape.gradient(loss, [embed.embeddings])[0]
        if gradient is None:
            return False

        expected_output = [
            table[row * 2 + column]
            for row in rows
            for column in range(2)
        ]
        expected_gradient = [0.0] * len(table)
        for batch_index, row in enumerate(rows):
            for column in range(2):
                expected_gradient[row * 2 + column] += upstream_data[
                    batch_index * 2 + column
                ]
        return (
            output.data == expected_output
            and gradient.data == expected_gradient
            and gradient.shape == (4, 2)
        )


class TestActivationLayers:
    def test_relu_layer(self):
        layer = ReLU()
        x = tf.constant([-1.0, 0.0, 1.0])
        y = layer(x)
        assert y.data == [0.0, 0.0, 1.0]

    def test_softmax_layer(self):
        layer = Softmax()
        x = tf.constant([1.0, 2.0, 3.0])
        y = layer(x)
        assert abs(sum(y.data) - 1.0) < 1e-6


class TestInput:
    def test_shape(self):
        inp = Input(shape=(784,))
        assert inp.shape == (784,)

    def test_repr(self):
        assert "784" in repr(Input(shape=(784,)))


class TestLayerBase:
    def test_abstract_call(self):
        layer = Layer()
        with raises(NotImplementedError):
            layer(Tensor.ones(2))

    def test_name(self):
        layer = Layer(name="my_layer")
        assert layer.name == "my_layer"
