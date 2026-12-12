defmodule CodingAdventures.TestBootstrap.SelfCorpus do
  @moduledoc """
  Pure evaluator for the 85-case `test-bootstrap-v1` self-corpus (TF01 §4).

  Converts parsed `%Tfv.Record{}` entries into a `Harness.Suite` covering all
  8 operations: `deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`,
  `fnv1a64`, `shuffle`, `sub_seed`, and `tfv_reject`.
  """
  alias CodingAdventures.TestBootstrap.{FailureIds, Prng, Tfv, Verdict}
  alias CodingAdventures.TestBootstrap.Harness.{Ctx, Suite}

  @shapes %{
    "deep_equal" => ~w(op actual expected verdict),
    "error_is" => ~w(op raised expected verdict),
    "failure_id_valid" => ~w(op input valid),
    "splitmix64" => ~w(op seed outputs),
    "fnv1a64" => ~w(op input hash),
    "shuffle" => ~w(op seed ids order),
    "sub_seed" => ~w(op seed test_id sub_seed),
    "tfv_reject" => ~w(op text)
  }

  @doc "Builds a `Harness.Suite` containing one test per TFV record."
  @spec build_suite([Tfv.Record.t()]) :: Suite.t()
  def build_suite(records) when is_list(records) do
    Enum.reduce(records, Suite.new(), fn %Tfv.Record{id: id} = rec, suite ->
      Suite.add(suite, id, fn ctx -> evaluate_record(rec, ctx) end)
    end)
  end

  @doc "Evaluates a single `test-bootstrap-v1` TFV record inside `ctx`."
  @spec evaluate_record(Tfv.Record.t(), Ctx.t()) :: Verdict.t()
  def evaluate_record(%Tfv.Record{fields: fields}, %Ctx{} = ctx) do
    map = Map.new(fields)

    with {:ok, op} <- field(map, "op", :text),
         :ok <- validate_shape(op, map) do
      dispatch(op, map, ctx)
    else
      {:malformed, msg} -> Verdict.fail("corpus-malformed", msg)
    end
  end

  defp validate_shape(op, map) do
    case Map.fetch(@shapes, op) do
      :error ->
        {:malformed, "unknown op #{inspect(op)}"}

      {:ok, base_keys} ->
        expected_keys =
          case Map.get(map, "verdict") do
            {:text, "fail"} when op in ["deep_equal", "error_is"] ->
              MapSet.new(["failure_id" | base_keys])

            _ ->
              MapSet.new(base_keys)
          end

        if MapSet.new(Map.keys(map)) == expected_keys do
          :ok
        else
          {:malformed, "unexpected fields for op #{op}"}
        end
    end
  end

  defp dispatch("deep_equal", map, ctx) do
    with {:ok, expected_verdict} <- parse_expected_verdict(map) do
      actual = Map.fetch!(map, "actual")
      expected = Map.fetch!(map, "expected")
      compare_verdict(Ctx.deep_equal(ctx, actual, expected), expected_verdict)
    else
      {:malformed, msg} -> Verdict.fail("corpus-malformed", msg)
    end
  end

  defp dispatch("error_is", map, ctx) do
    with {:ok, raised} <- field(map, "raised", :nullable_text),
         {:ok, expected} <- field(map, "expected", :text),
         {:ok, expected_verdict} <- parse_expected_verdict(map) do
      compare_verdict(Ctx.error_is(ctx, raised, expected), expected_verdict)
    else
      {:malformed, msg} -> Verdict.fail("corpus-malformed", msg)
    end
  end

  defp dispatch("failure_id_valid", map, _ctx) do
    with {:ok, input} <- field(map, "input", :text),
         {:ok, valid} <- field(map, "valid", :bool) do
      check_eq(FailureIds.valid?(input) == valid, "failure_id_valid mismatch for #{inspect(input)}")
    else
      {:malformed, msg} -> Verdict.fail("corpus-malformed", msg)
    end
  end

  defp dispatch("splitmix64", map, _ctx) do
    with {:ok, seed} <- field(map, "seed", :int),
         {:ok, outputs} <- field(map, "outputs", :int_list) do
      {got_rev, _rng} =
        Enum.reduce(outputs, {[], Prng.new(seed)}, fn _, {acc, r} ->
          {word, r2} = Prng.next_u64(r)
          {[word | acc], r2}
        end)

      check_eq(Enum.reverse(got_rev) == outputs, "splitmix64 outputs mismatch")
    else
      {:malformed, msg} -> Verdict.fail("corpus-malformed", msg)
    end
  end

  defp dispatch("fnv1a64", map, _ctx) do
    with {:ok, input} <- field(map, "input", :bytes),
         {:ok, expected_hash} <- field(map, "hash", :int) do
      got = Prng.fnv1a64(input)
      check_eq(got == expected_hash, "fnv1a64 = #{got}, expected #{expected_hash}")
    else
      {:malformed, msg} -> Verdict.fail("corpus-malformed", msg)
    end
  end

  defp dispatch("shuffle", map, _ctx) do
    with {:ok, seed} <- field(map, "seed", :int),
         {:ok, ids} <- field(map, "ids", :text_list),
         {:ok, expected_order} <- field(map, "order", :text_list) do
      check_eq(Prng.shuffle_order(seed, ids) == expected_order, "shuffle order mismatch")
    else
      {:malformed, msg} -> Verdict.fail("corpus-malformed", msg)
    end
  end

  defp dispatch("sub_seed", map, _ctx) do
    with {:ok, seed} <- field(map, "seed", :int),
         {:ok, test_id} <- field(map, "test_id", :text),
         {:ok, expected} <- field(map, "sub_seed", :int) do
      got = Prng.sub_seed(seed, test_id)
      check_eq(got == expected, "sub_seed = #{got}, expected #{expected}")
    else
      {:malformed, msg} -> Verdict.fail("corpus-malformed", msg)
    end
  end

  defp dispatch("tfv_reject", map, _ctx) do
    with {:ok, text} <- field(map, "text", :text) do
      accepted? =
        try do
          _ = Tfv.parse_file(text)
          true
        rescue
          Tfv.InvalidTfvError -> false
        end

      check_eq(not accepted?, "strict TFV parser accepted invalid document")
    else
      {:malformed, msg} -> Verdict.fail("corpus-malformed", msg)
    end
  end

  defp check_eq(true, _msg), do: Verdict.pass()
  defp check_eq(false, msg), do: Verdict.fail("corpus-mismatch", msg)

  defp parse_expected_verdict(map) do
    case field(map, "verdict", :text) do
      {:ok, "pass"} ->
        {:ok, :pass}

      {:ok, "fail"} ->
        with {:ok, fid} <- field(map, "failure_id", :text), do: {:ok, {:fail, fid}}

      {:ok, other} ->
        {:malformed, "invalid verdict #{inspect(other)}"}

      err ->
        err
    end
  end

  defp compare_verdict(%Verdict{passed: true}, :pass), do: Verdict.pass()

  defp compare_verdict(%Verdict{passed: true}, {:fail, expected_fid}),
    do: Verdict.fail("corpus-mismatch", "expected fail(#{expected_fid}), got pass")

  defp compare_verdict(%Verdict{passed: false, failure_id: fid}, :pass),
    do: Verdict.fail("corpus-mismatch", "expected pass, got fail(#{inspect(fid)})")

  defp compare_verdict(%Verdict{passed: false, failure_id: got_fid}, {:fail, expected_fid}),
    do: check_eq(got_fid === expected_fid, "expected fail(#{expected_fid}), got fail(#{inspect(got_fid)})")

  defp field(map, key, kind) do
    case Map.fetch(map, key) do
      {:ok, val} -> coerce_field(key, val, kind)
      :error -> {:malformed, "missing field #{key}"}
    end
  end

  defp coerce_field(_key, {:text, s}, :text), do: {:ok, s}
  defp coerce_field(_key, :null, :nullable_text), do: {:ok, nil}
  defp coerce_field(_key, {:text, s}, :nullable_text), do: {:ok, s}
  defp coerce_field(_key, {:bool, b}, :bool), do: {:ok, b}
  defp coerce_field(_key, {:int, n}, :int), do: {:ok, n}
  defp coerce_field(_key, {:bytes, b}, :bytes), do: {:ok, b}

  defp coerce_field(key, {:list, items}, :int_list) do
    if Enum.all?(items, &match?({:int, _}, &1)),
      do: {:ok, Enum.map(items, fn {:int, n} -> n end)},
      else: {:malformed, "field #{key} must be a list of ints"}
  end

  defp coerce_field(key, {:list, items}, :text_list) do
    if Enum.all?(items, &match?({:text, _}, &1)),
      do: {:ok, Enum.map(items, fn {:text, s} -> s end)},
      else: {:malformed, "field #{key} must be a list of texts"}
  end

  defp coerce_field(key, _val, kind), do: {:malformed, "field #{key} must be #{kind}"}
end
