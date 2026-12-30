defmodule NeuralNetwork.CausalConv1DTest do
  use ExUnit.Case, async: true

  alias NeuralNetwork.CausalConv1D
  alias NeuralNetwork.CausalConv1D.{Gradient, Parameters}

  defmodule GradientProbe do
    @behaviour NeuralNetwork.CausalConv1D.GradientProvider

    @impl true
    def gradient(parameters, signal, target) do
      send(self(), {:gradient_called, parameters, signal, target})

      case hd(signal) do
        -2.0 -> {:error, {:busy, 7}}
        -1.5 -> {:ok, %{loss: 0.4, delayed_weight: 0.5, current_weight: 0.0, bias: 0.0}}
        -1.0 -> {:ok, %Gradient{loss: 0.4, delayed_weight: 8.1, current_weight: 0.0, bias: 0.0}}
        -0.5 -> {:ok, %Gradient{loss: -0.1, delayed_weight: 0.5, current_weight: 0.0, bias: 0.0}}
        zero when zero == 0.0 -> raise ArgumentError, "fixture raise"
        0.5 -> throw(:fixture_throw)
        1.0 -> exit(:fixture_exit)
        1.5 -> {:ok, %Gradient{loss: 0.4, delayed_weight: 0.5, current_weight: -0.25, bias: -1.0}}
        2.0 -> %{unrecognized: :reply}
      end
    end
  end

  defp model(overrides \\ []) do
    struct!(
      %Parameters{delayed_weight: 0.7, current_weight: -0.4, bias: 0.2, dilation: 2},
      overrides
    )
  end

  defp oracle_predict(parameters, signal) do
    for {current, t} <- Enum.with_index(signal) do
      delayed =
        if t < parameters.dilation, do: 0.0, else: Enum.at(signal, t - parameters.dilation)

      :math.tanh(
        parameters.current_weight * current + parameters.delayed_weight * delayed +
          parameters.bias
      )
    end
  end

  defp oracle_loss(parameters, signal, target) do
    loss =
      for {y, expected} <- Enum.zip(oracle_predict(parameters, signal), target), reduce: 0.0 do
        acc -> acc + :math.pow(y - expected, 2)
      end

    loss / (2 * length(target))
  end

  defp random_signal(seed, count) do
    state = :rand.seed_s(:exsss, {seed, 17, 29})

    {signal, _state} =
      Enum.map_reduce(1..count, state, fn _, random ->
        {value, next} = :rand.uniform_s(random)
        {3.0 * value - 1.5, next}
      end)

    signal
  end

  test "oldest and current taps follow the exact causal dilation phase" do
    p = model()
    signal = [1.0, -0.5, 0.25, 1.25, -0.75, 0.0]
    expected = Enum.map([-0.2, 0.4, 0.8, -0.65, 0.675, 1.075], &:math.tanh/1)
    assert {:ok, actual} = CausalConv1D.predict(p, signal)

    for {found, wanted} <- Enum.zip(actual, expected) do
      assert_in_delta found, wanted, 1.0e-15
    end

    assert {:ok, changed} = CausalConv1D.predict(p, List.replace_at(signal, 1, 0.5))

    for {before, after_pulse, t} <- Enum.zip([actual, changed, Enum.to_list(0..5)]) do
      if t in [1, 3] do
        refute_in_delta before, after_pulse, 0.1
      else
        assert <<before::float-64>> == <<after_pulse::float-64>>
      end
    end

    assert {:ok, prefix} = CausalConv1D.predict(p, Enum.take(signal, 3))
    assert prefix === Enum.take(actual, 3)
  end

  test "all three shared adjoints match independent centered differences" do
    for seed <- 1..72 do
      steps = 1 + rem(seed * 13, 37)
      signal = random_signal(seed, steps)
      target = random_signal(seed + 1_000, steps)
      [delayed, current, bias] = random_signal(seed + 200, 3)

      p =
        model(
          delayed_weight: delayed,
          current_weight: current,
          bias: bias,
          dilation: 1 + rem(seed, 8)
        )

      assert {:ok, actual} = CausalConv1D.gradients(p, signal, target)
      assert_in_delta actual.loss, oracle_loss(p, signal, target), 1.0e-14

      for field <- [:delayed_weight, :current_weight, :bias] do
        h = 1.0e-6
        plus = Map.update!(p, field, &(&1 + h))
        minus = Map.update!(p, field, &(&1 - h))

        estimate =
          (oracle_loss(plus, signal, target) - oracle_loss(minus, signal, target)) / (2 * h)

        assert_in_delta Map.fetch!(actual, field), estimate, 2.0e-9
      end
    end
  end

  test "left padding has a zero delayed adjoint and full supported shapes stay bounded" do
    p = model(dilation: 8)
    assert {:ok, result} = CausalConv1D.gradients(p, [1.25], [-0.2])
    assert result.delayed_weight == 0.0
    predicted = :math.tanh(-0.3)
    expected_bias = (predicted + 0.2) * (1 - predicted * predicted)
    assert_in_delta result.current_weight, 1.25 * expected_bias, 1.0e-15
    assert_in_delta result.bias, expected_bias, 1.0e-15

    edge = model(delayed_weight: 4, current_weight: 4, bias: 4, dilation: 1)
    signal = List.duplicate(2, 128)
    target = List.duplicate(-2, 128)
    assert {:ok, predicted} = CausalConv1D.predict(edge, signal)
    assert length(predicted) == 128
    assert {:ok, %Gradient{loss: loss}} = CausalConv1D.gradients(edge, signal, target)
    assert_in_delta loss, 4.5, 1.0e-9
  end

  test "invalid input returns before any dependency call" do
    p = model()

    for invalid <- [
          nil,
          %{p | dilation: 0},
          %{p | dilation: 9},
          %{p | dilation: 2.0},
          %{p | bias: 4.1},
          %{p | delayed_weight: :bad},
          %{p | current_weight: Integer.pow(2, 2000)}
        ] do
      assert {:error, :invalid_parameters} =
               CausalConv1D.step(invalid, [1.5], [0.0], 0.1, GradientProbe)
    end

    invalid_series = [[], [1 | :tail], %{0 => 1.0}, [:bad], [2.1], List.duplicate(0, 129)]

    for invalid <- invalid_series do
      assert {:error, :invalid_signal} = CausalConv1D.predict(p, invalid)
      assert {:error, :invalid_signal} = CausalConv1D.step(p, invalid, [0.0], 0.1, GradientProbe)
      assert {:error, :invalid_target} = CausalConv1D.step(p, [1.5], invalid, 0.1, GradientProbe)
    end

    assert {:error, :invalid_target} = CausalConv1D.gradients(p, [1.5], [0.0, 0.0])

    for rate <- [:bad, 0, -0.01, 1.01] do
      assert {:error, :invalid_learning_rate} =
               CausalConv1D.step(p, [1.5], [0.0], rate, GradientProbe)
    end

    for provider <- [:missing_causal_conv1d_provider, String, fn -> nil end] do
      assert {:error, :invalid_gradient_provider} =
               CausalConv1D.step(p, [1.5], [0.0], 0.1, provider)
    end

    refute_received {:gradient_called, _, _, _}
  end

  test "provider refusal, malformed replies and catchable exceptions are typed" do
    p = model()
    target = [0.0]

    for {first, error} <- [
          {-2.0, {:gradient_refused, {:busy, 7}}},
          {-1.5, :invalid_gradient_reply},
          {-1.0, :invalid_gradient_reply},
          {-0.5, :invalid_gradient_reply},
          {0.0, {:gradient_failed, :error}},
          {0.5, {:gradient_failed, :throw}},
          {1.0, {:gradient_failed, :exit}},
          {2.0, :invalid_gradient_reply}
        ] do
      signal = [first]
      assert {:error, ^error} = CausalConv1D.step(p, signal, target, 0.1, GradientProbe)
      assert_received {:gradient_called, ^p, ^signal, ^target}
      refute_received {:gradient_called, _, _, _}
    end
  end

  test "a last-coordinate rejection allows a complete retry from the original bits" do
    p = model(delayed_weight: -0.0, bias: 3.99)
    input = [1.5]
    target = [0.0]
    original = <<p.delayed_weight::float-64, p.current_weight::float-64, p.bias::float-64>>

    assert {:error, :update_out_of_range} =
             CausalConv1D.step(p, input, target, 0.1, GradientProbe)

    assert_received {:gradient_called, ^p, ^input, ^target}

    assert <<p.delayed_weight::float-64, p.current_weight::float-64, p.bias::float-64>> ==
             original

    assert {:ok, next, %Gradient{loss: 0.4}} =
             CausalConv1D.step(p, input, target, 0.005, GradientProbe)

    assert_received {:gradient_called, ^p, ^input, ^target}
    refute_received {:gradient_called, _, _, _}
    assert_in_delta next.delayed_weight, -0.0025, 1.0e-15
    assert_in_delta next.current_weight, -0.39875, 1.0e-15
    assert_in_delta next.bias, 3.995, 1.0e-15
    assert next.dilation == p.dilation
  end

  test "a fitted layer learns held-out delayed information" do
    truth = model(delayed_weight: 1.1, current_weight: -0.35, bias: 0.15, dilation: 3)
    p = model(delayed_weight: -0.1, current_weight: 0.2, bias: 0.0, dilation: 3)
    training = random_signal(190, 81)
    held_out = random_signal(1151, 64)
    training_target = oracle_predict(truth, training)
    held_out_target = oracle_predict(truth, held_out)
    baseline = oracle_loss(p, held_out, held_out_target)

    fitted =
      Enum.reduce(1..350, p, fn _, parameters ->
        assert {:ok, next, %Gradient{}} =
                 CausalConv1D.step(parameters, training, training_target, 0.18)

        next
      end)

    loss = oracle_loss(fitted, held_out, held_out_target)
    ablated = oracle_loss(%{fitted | delayed_weight: 0.0}, held_out, held_out_target)
    assert loss < 1.0e-4
    assert loss < baseline / 100
    assert ablated > 0.05
    assert ablated > 100 * loss
  end
end
