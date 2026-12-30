defmodule NeuralNetwork.CausalConv1D.Parameters do
  @moduledoc "Frozen coefficients and dilation for a two-tap temporal layer."

  @enforce_keys [:delayed_weight, :current_weight, :bias, :dilation]
  defstruct [:delayed_weight, :current_weight, :bias, :dilation]

  @type t :: %__MODULE__{
          delayed_weight: number(),
          current_weight: number(),
          bias: number(),
          dilation: 1..8
        }
end

defmodule NeuralNetwork.CausalConv1D.Gradient do
  @moduledoc "Half mean squared error and the three shared parameter adjoints."

  @enforce_keys [:loss, :delayed_weight, :current_weight, :bias]
  defstruct [:loss, :delayed_weight, :current_weight, :bias]

  @type t :: %__MODULE__{
          loss: number(),
          delayed_weight: number(),
          current_weight: number(),
          bias: number()
        }
end

defmodule NeuralNetwork.CausalConv1D.GradientProvider do
  @moduledoc "An explicit gradient dependency for a validated causal Conv1D example."

  alias NeuralNetwork.CausalConv1D.{Gradient, Parameters}

  @callback gradient(Parameters.t(), [number()], [number()]) ::
              {:ok, Gradient.t()} | {:error, term()}
end

defmodule NeuralNetwork.CausalConv1D do
  @moduledoc """
  A single-channel, two-tap causal convolution with a Tanh activation.

  Each output uses the current input and the input at its configured delay.
  A missing earlier input contributes zero. The delayed and current weights
  and the bias are shared across the sequence.
  """

  alias NeuralNetwork.CausalConv1D.{Gradient, Parameters}

  @max_steps 128
  @max_coefficient 4
  @max_signal 2
  @max_returned_gradient 8
  @max_returned_loss 5

  @type error_reason ::
          :invalid_parameters
          | :invalid_signal
          | :invalid_target
          | :invalid_learning_rate
          | :invalid_gradient_provider
          | :invalid_gradient_reply
          | :update_out_of_range
          | {:gradient_refused, term()}
          | {:gradient_failed, :error | :exit | :throw}

  @type step_result :: {:ok, Parameters.t(), Gradient.t()} | {:error, error_reason()}

  @doc "Returns one Tanh prediction per input timestep."
  @spec predict(Parameters.t(), [number()]) :: {:ok, [float()]} | {:error, error_reason()}
  def predict(parameters, signal) do
    with :ok <- validate_parameters(parameters),
         {:ok, _steps} <- validate_series(signal, :invalid_signal) do
      history = padded_history(signal, parameters.dilation)
      {:ok, Enum.zip_with(signal, history, &activate(parameters, &1, &2))}
    end
  end

  @doc "Returns the objective and mean analytic adjoints over a single sequence."
  @spec gradients(Parameters.t(), [number()], [number()]) ::
          {:ok, Gradient.t()} | {:error, error_reason()}
  def gradients(parameters, signal, target) do
    with :ok <- validate_parameters(parameters),
         :ok <- validate_example(signal, target) do
      calculate_gradient(parameters, signal, target)
    end
  end

  @doc "Returns a new parameter value and its pre-update objective and adjoints."
  @spec step(Parameters.t(), [number()], [number()], number()) :: step_result()
  def step(parameters, signal, target, rate) do
    checked_step(parameters, signal, target, rate, &calculate_gradient/3)
  end

  @doc "Runs the checked update using a module implementing the gradient behaviour."
  @spec step(Parameters.t(), [number()], [number()], number(), module()) :: step_result()
  def step(parameters, signal, target, rate, provider) do
    checked_step(parameters, signal, target, rate, &request_gradient(provider, &1, &2, &3))
  end

  defp checked_step(parameters, signal, target, rate, gradient_fn) do
    with :ok <- validate_parameters(parameters),
         :ok <- validate_example(signal, target),
         :ok <- validate_rate(rate),
         {:ok, gradient} <- gradient_fn.(parameters, signal, target),
         :ok <- validate_gradient(gradient) do
      rate = rate / 1

      candidate = %Parameters{
        delayed_weight: parameters.delayed_weight - rate * gradient.delayed_weight,
        current_weight: parameters.current_weight - rate * gradient.current_weight,
        bias: parameters.bias - rate * gradient.bias,
        dilation: parameters.dilation
      }

      if valid_parameters?(candidate),
        do: {:ok, candidate, gradient},
        else: {:error, :update_out_of_range}
    end
  end

  defp calculate_gradient(parameters, signal, target) do
    history = padded_history(signal, parameters.dilation)

    # Each timestep contributes to the same three coefficients. Keep the
    # reduction order chronological and divide once after accumulating.
    {loss, delayed_gradient, current_gradient, bias_gradient} =
      for {current, delayed, expected} <- Enum.zip([signal, history, target]),
          reduce: {0.0, 0.0, 0.0, 0.0} do
        {loss, delayed_sum, current_sum, bias_sum} ->
          predicted = activate(parameters, current, delayed)
          residual = predicted - expected
          local_gradient = residual * (1.0 - predicted * predicted)

          {
            loss + 0.5 * residual * residual,
            delayed_sum + local_gradient * delayed,
            current_sum + local_gradient * current,
            bias_sum + local_gradient
          }
      end

    count = length(signal)

    {:ok,
     %Gradient{
       loss: loss / count,
       delayed_weight: delayed_gradient / count,
       current_weight: current_gradient / count,
       bias: bias_gradient / count
     }}
  end

  defp padded_history(signal, dilation), do: List.duplicate(0.0, dilation) ++ signal

  defp activate(parameters, current, delayed) do
    :math.tanh(
      parameters.bias + delayed * parameters.delayed_weight + current * parameters.current_weight
    )
  end

  defp request_gradient(provider, parameters, signal, target) do
    if is_atom(provider) and Code.ensure_loaded?(provider) and
         function_exported?(provider, :gradient, 3) do
      try do
        case provider.gradient(parameters, signal, target) do
          {:ok, gradient} -> {:ok, gradient}
          {:error, reason} -> {:error, {:gradient_refused, reason}}
          _ -> {:error, :invalid_gradient_reply}
        end
      catch
        kind, _reason -> {:error, {:gradient_failed, kind}}
      end
    else
      {:error, :invalid_gradient_provider}
    end
  end

  defp validate_parameters(parameters) do
    if valid_parameters?(parameters), do: :ok, else: {:error, :invalid_parameters}
  end

  defp valid_parameters?(%Parameters{
         dilation: dilation,
         delayed_weight: delayed,
         current_weight: current,
         bias: bias
       }) do
    is_integer(dilation) and dilation in 1..8 and
      within?(delayed, -@max_coefficient, @max_coefficient) and
      within?(current, -@max_coefficient, @max_coefficient) and
      within?(bias, -@max_coefficient, @max_coefficient)
  end

  defp valid_parameters?(_), do: false

  defp validate_rate(rate) do
    if is_number(rate) and rate > 0 and rate <= 1,
      do: :ok,
      else: {:error, :invalid_learning_rate}
  end

  defp validate_gradient(%Gradient{
         loss: loss,
         delayed_weight: delayed,
         current_weight: current,
         bias: bias
       }) do
    if within?(loss, 0, @max_returned_loss) and
         within?(delayed, -@max_returned_gradient, @max_returned_gradient) and
         within?(current, -@max_returned_gradient, @max_returned_gradient) and
         within?(bias, -@max_returned_gradient, @max_returned_gradient) do
      :ok
    else
      {:error, :invalid_gradient_reply}
    end
  end

  defp validate_gradient(_), do: {:error, :invalid_gradient_reply}

  defp validate_example(signal, target) do
    with {:ok, count} <- validate_series(signal, :invalid_signal),
         {:ok, ^count} <- validate_series(target, :invalid_target) do
      :ok
    else
      {:ok, _wrong_length} -> {:error, :invalid_target}
      {:error, _reason} = error -> error
    end
  end

  defp validate_series(series, reason) do
    case count_samples(series, 0) do
      {:ok, count} -> {:ok, count}
      :error -> {:error, reason}
    end
  end

  # Visit at most the admitted prefix, and require a proper list terminator.
  defp count_samples([], count) when count > 0, do: {:ok, count}

  defp count_samples([sample | rest], count) when count < @max_steps do
    if within?(sample, -@max_signal, @max_signal),
      do: count_samples(rest, count + 1),
      else: :error
  end

  defp count_samples(_, _), do: :error

  defp within?(value, minimum, maximum) do
    is_number(value) and value >= minimum and value <= maximum
  end
end
