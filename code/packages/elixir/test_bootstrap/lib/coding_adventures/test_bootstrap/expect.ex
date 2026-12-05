defmodule CodingAdventures.TestBootstrap.Expect do
  @moduledoc """
  Ergonomic Level 1 assertion matchers built on top of TF01 deep equality
  (TF01n §7).

  Because `not` is a reserved keyword in Elixir, negate an expectation with
  `negate/1` or `not_/1` in a pipeline:

      import CodingAdventures.TestBootstrap.Expect

      expect(1 + 2) |> to_be(3)
      expect([1, 2]) |> not_() |> to_equal([2, 1])
  """
  import Bitwise
  alias CodingAdventures.TestBootstrap.Tfv

  defmodule AssertionError do
    @moduledoc "Raised when a Level 1 expectation fails."
    defexception [:message]
  end

  defmodule Expectation do
    @moduledoc "Fluent Level 1 wrapper around an observed value and negation flag."
    defstruct [:actual, negated: false]

    @type t :: %__MODULE__{actual: term(), negated: boolean()}
  end

  @doc "Wraps `actual` in an `%Expectation{}`."
  @spec expect(term()) :: Expectation.t()
  def expect(actual), do: %Expectation{actual: actual, negated: false}

  @doc "Inverts the sense of the next matcher on `expectation`."
  @spec negate(Expectation.t()) :: Expectation.t()
  def negate(%Expectation{} = exp), do: %{exp | negated: not exp.negated}

  @doc "Alias for `negate/1` (`not` is a reserved operator in Elixir)."
  @spec not_(Expectation.t()) :: Expectation.t()
  def not_(%Expectation{} = exp), do: negate(exp)

  # -- Matchers --------------------------------------------------------------------------

  @doc """
  Strict identity (`===`) with TF01 float64 bit-exact semantics (`-0.0` != `+0.0`,
  canonical NaN equality for `{:f64, bits}`).
  """
  @spec to_be(Expectation.t(), term()) :: :ok
  def to_be(%Expectation{actual: actual} = exp, expected) do
    pass = strict_same?(actual, expected)

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to be #{inspect(expected)}",
      "expected #{inspect(actual)} not to be #{inspect(expected)}"
    )
  end

  @doc "TF01 deep equality via `Tfv.values_equal?(Tfv.to_value(actual), Tfv.to_value(expected))`."
  @spec to_equal(Expectation.t(), term()) :: :ok
  def to_equal(%Expectation{actual: actual} = exp, expected) do
    pass = Tfv.values_equal?(Tfv.to_value(actual), Tfv.to_value(expected))

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to equal #{inspect(expected)}",
      "expected #{inspect(actual)} not to equal #{inspect(expected)}"
    )
  end

  @doc "Structural strict equality preserving struct types, tuple shapes, and float64 bits."
  @spec to_strict_equal(Expectation.t(), term()) :: :ok
  def to_strict_equal(%Expectation{actual: actual} = exp, expected) do
    pass = strict_same?(actual, expected)

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to strictly equal #{inspect(expected)}",
      "expected #{inspect(actual)} not to strictly equal #{inspect(expected)}"
    )
  end

  @doc "Asserts Elixir truthiness (`actual not in [false, nil]`)."
  @spec to_be_truthy(Expectation.t()) :: :ok
  def to_be_truthy(%Expectation{actual: actual} = exp) do
    pass = actual not in [false, nil]

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to be truthy",
      "expected #{inspect(actual)} not to be truthy"
    )
  end

  @doc "Asserts Elixir falsiness (`actual in [false, nil]`)."
  @spec to_be_falsy(Expectation.t()) :: :ok
  def to_be_falsy(%Expectation{actual: actual} = exp) do
    pass = actual in [false, nil]

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to be falsy",
      "expected #{inspect(actual)} not to be falsy"
    )
  end

  @doc "Asserts `is_nil(actual)`."
  @spec to_be_nil(Expectation.t()) :: :ok
  def to_be_nil(%Expectation{actual: actual} = exp) do
    check(
      exp,
      is_nil(actual),
      "expected #{inspect(actual)} to be nil",
      "expected #{inspect(actual)} not to be nil"
    )
  end

  @doc "Asserts `{:f64, bits}` with an IEEE-754 NaN payload (or `:nan`). Finite BEAM floats are never NaN."
  @spec to_be_nan(Expectation.t()) :: :ok
  def to_be_nan(%Expectation{actual: actual} = exp) do
    pass = nan_value?(actual)

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to be NaN",
      "expected #{inspect(actual)} not to be NaN"
    )
  end

  @doc "Asserts numeric `actual > expected`."
  @spec to_be_greater_than(Expectation.t(), number()) :: :ok
  def to_be_greater_than(%Expectation{actual: actual} = exp, expected) when is_number(expected) do
    pass = is_number(actual) and actual > expected

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to be > #{inspect(expected)}",
      "expected #{inspect(actual)} not to be > #{inspect(expected)}"
    )
  end

  @doc "Asserts numeric `actual >= expected`."
  @spec to_be_greater_than_or_equal(Expectation.t(), number()) :: :ok
  def to_be_greater_than_or_equal(%Expectation{actual: actual} = exp, expected) when is_number(expected) do
    pass = is_number(actual) and actual >= expected

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to be >= #{inspect(expected)}",
      "expected #{inspect(actual)} not to be >= #{inspect(expected)}"
    )
  end

  @doc "Asserts numeric `actual < expected`."
  @spec to_be_less_than(Expectation.t(), number()) :: :ok
  def to_be_less_than(%Expectation{actual: actual} = exp, expected) when is_number(expected) do
    pass = is_number(actual) and actual < expected

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to be < #{inspect(expected)}",
      "expected #{inspect(actual)} not to be < #{inspect(expected)}"
    )
  end

  @doc "Asserts numeric `actual <= expected`."
  @spec to_be_less_than_or_equal(Expectation.t(), number()) :: :ok
  def to_be_less_than_or_equal(%Expectation{actual: actual} = exp, expected) when is_number(expected) do
    pass = is_number(actual) and actual <= expected

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to be <= #{inspect(expected)}",
      "expected #{inspect(actual)} not to be <= #{inspect(expected)}"
    )
  end

  @doc "Asserts `abs(actual - expected) < 10^-precision / 2` (default `precision = 2`)."
  @spec to_be_close_to(Expectation.t(), number(), non_neg_integer()) :: :ok
  def to_be_close_to(%Expectation{actual: actual} = exp, expected, precision \\ 2)
      when is_number(expected) and is_integer(precision) and precision >= 0 do
    tolerance = :math.pow(10, -precision) / 2.0
    pass = is_number(actual) and abs(actual - expected) < tolerance

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to be close to #{inspect(expected)} (precision #{precision})",
      "expected #{inspect(actual)} not to be close to #{inspect(expected)} (precision #{precision})"
    )
  end

  @doc "Asserts substring containment (binaries), deep element membership (lists/MapSets), or key membership (maps)."
  @spec to_contain(Expectation.t(), term()) :: :ok
  def to_contain(%Expectation{actual: actual} = exp, item) do
    pass =
      cond do
        is_binary(actual) and is_binary(item) ->
          String.contains?(actual, item)

        is_list(actual) ->
          item_val = Tfv.to_value(item)
          Enum.any?(actual, fn elem -> Tfv.values_equal?(Tfv.to_value(elem), item_val) end)

        match?(%MapSet{}, actual) ->
          MapSet.member?(actual, item)

        is_map(actual) ->
          Map.has_key?(actual, item)

        true ->
          false
      end

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to contain #{inspect(item)}",
      "expected #{inspect(actual)} not to contain #{inspect(item)}"
    )
  end

  @doc "Asserts length for strings (`String.length/1`), `{:bytes, bin}` (`byte_size/1`), lists, maps, or tuples."
  @spec to_have_length(Expectation.t(), non_neg_integer()) :: :ok
  def to_have_length(%Expectation{actual: actual} = exp, expected_len)
      when is_integer(expected_len) and expected_len >= 0 do
    len =
      cond do
        is_binary(actual) -> String.length(actual)
        match?({:bytes, b} when is_binary(b), actual) -> byte_size(elem(actual, 1))
        is_list(actual) -> length(actual)
        is_map(actual) and not is_struct(actual) -> map_size(actual)
        match?(%MapSet{}, actual) -> MapSet.size(actual)
        is_tuple(actual) -> tuple_size(actual)
        true -> nil
      end

    pass = len == expected_len

    check(
      exp,
      pass,
      "expected #{inspect(actual)} to have length #{expected_len}, got #{inspect(len)}",
      "expected #{inspect(actual)} not to have length #{expected_len}"
    )
  end

  @doc """
  Invokes 0-arity `actual.()` and asserts it raises, throws, or exits.
  Optional `expected` may be an exception module, a `Regex`, or a substring.
  """
  @spec to_throw(Expectation.t(), module() | Regex.t() | String.t() | nil) :: :ok
  def to_throw(%Expectation{actual: fun} = exp, expected \\ nil) when is_function(fun, 0) do
    outcome =
      try do
        _ = fun.()
        :no_throw
      rescue
        e -> {:error, e}
      catch
        kind, reason -> {:caught, kind, reason}
      end

    {pass, detail} = match_thrown(outcome, expected)

    check(
      exp,
      pass,
      detail,
      "expected function not to throw#{if expected, do: " #{inspect(expected)}", else: ""}, but it did"
    )
  end

  defp match_thrown(:no_throw, expected),
    do: {false, "expected function to throw#{if expected, do: " #{inspect(expected)}", else: ""}, but nothing was thrown"}

  defp match_thrown({_tag, _}, nil), do: {true, ""}
  defp match_thrown({:caught, _, _}, nil), do: {true, ""}

  defp match_thrown({:error, e}, mod) when is_atom(mod) do
    {e.__struct__ == mod, "expected exception #{inspect(mod)}, got #{inspect(e.__struct__)}"}
  end

  defp match_thrown({:error, e}, %Regex{} = re) do
    msg = Exception.message(e)
    {Regex.match?(re, msg), "expected exception message #{inspect(msg)} to match #{inspect(re)}"}
  end

  defp match_thrown({:error, e}, sub) when is_binary(sub) do
    msg = Exception.message(e)
    {String.contains?(msg, sub), "expected exception message #{inspect(msg)} to contain #{inspect(sub)}"}
  end

  defp match_thrown({:caught, kind, reason}, expected) do
    text = "#{kind}: #{inspect(reason)}"

    case expected do
      %Regex{} = re -> {Regex.match?(re, text), "expected thrown #{text} to match #{inspect(re)}"}
      sub when is_binary(sub) -> {String.contains?(text, sub), "expected thrown #{text} to contain #{inspect(sub)}"}
      other -> {reason === other, "expected thrown #{inspect(reason)} to match #{inspect(other)}"}
    end
  end

  defp check(%Expectation{negated: negated}, pass, pos_msg, neg_msg) do
    ok = if negated, do: not pass, else: pass
    if ok, do: :ok, else: raise(AssertionError, message: if(negated, do: neg_msg, else: pos_msg))
  end

  defp nan_value?(:nan), do: true

  defp nan_value?({:f64, bits}) when is_integer(bits) and bits >= 0 and bits <= 0xFFFF_FFFF_FFFF_FFFF do
    band(bits, 0x7FF0_0000_0000_0000) == 0x7FF0_0000_0000_0000 and
      band(bits, 0x000F_FFFF_FFFF_FFFF) != 0
  end

  defp nan_value?(_), do: false

  defp strict_same?(a, b) when is_float(a) and is_float(b),
    do: Tfv.canonical_f64_bits(Tfv.float_to_f64_bits(a)) == Tfv.canonical_f64_bits(Tfv.float_to_f64_bits(b))

  defp strict_same?({:f64, a}, {:f64, b}) when is_integer(a) and is_integer(b),
    do: Tfv.canonical_f64_bits(a) == Tfv.canonical_f64_bits(b)

  defp strict_same?(%mod{} = a, %mod{} = b),
    do: strict_same?(Map.from_struct(a), Map.from_struct(b))

  defp strict_same?(a, b) when is_map(a) and is_map(b) and not is_struct(a) and not is_struct(b) do
    map_size(a) == map_size(b) and
      Enum.all?(a, fn {k, v} ->
        case Map.fetch(b, k) do
          {:ok, bv} -> strict_same?(v, bv)
          :error -> false
        end
      end)
  end

  defp strict_same?(a, b) when is_list(a) and is_list(b) do
    length(a) == length(b) and Enum.all?(Enum.zip(a, b), fn {x, y} -> strict_same?(x, y) end)
  end

  defp strict_same?(a, b) when is_tuple(a) and is_tuple(b) do
    tuple_size(a) == tuple_size(b) and strict_same?(Tuple.to_list(a), Tuple.to_list(b))
  end

  defp strict_same?(a, b), do: a === b
end
