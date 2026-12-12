defmodule CodingAdventures.TestBootstrap.Harness do
  @moduledoc """
  Level 0 bootstrap test runner and TAP v14 protocol (TF01 §5, §6, §8.3, §8.4).

  Responsibilities:
  - Parse `--seed <u64>`, `--sabotage always-pass`, and `--nocapture` (exit 2 on bad CLI).
  - Validate test IDs at registration (`[A-Za-z0-9._/-]+`, unique) and bail out before
    emitting a plan if any registration error occurred.
  - Sort IDs by unsigned UTF-8 byte order and shuffle via `Prng.shuffle_order/2`.
  - Write and flush `1..N` before executing any test.
  - Isolate each test with `Prng.sub_seed(run_seed, id)` and contain any `raise`,
    `throw`, or `exit` into `Verdict.fail("panic", "the test panicked")` without
    leaking exception text into TAP.
  - Enforce `FailureIds.valid?/1` at the TAP serialization boundary, emitting
    `Bail out! invalid failure id` before any unregistered failure ID can print.
  """
  alias CodingAdventures.TestBootstrap.{FailureIds, Prng, Verdict}

  @max_u64 0xFFFF_FFFF_FFFF_FFFF
  @id_regex ~r{\A[A-Za-z0-9._/-]+\z}

  defmodule Options do
    @moduledoc "Parsed CLI options for a bootstrap run."
    defstruct seed: 0, sabotage: false

    @type t :: %__MODULE__{seed: non_neg_integer(), sabotage: boolean()}
  end

  defmodule Ctx do
    @moduledoc "Per-test execution context carrying an isolated sub-seed and sabotage flag."
    defstruct seed: 0, sabotage: false

    @type t :: %__MODULE__{seed: non_neg_integer(), sabotage: boolean()}

    @doc "Evaluates TF01 deep equality, returning `Verdict.pass()` when sabotaged."
    @spec deep_equal(t(), term(), term()) :: Verdict.t()
    def deep_equal(%__MODULE__{sabotage: true}, _actual, _expected), do: Verdict.pass()
    def deep_equal(%__MODULE__{sabotage: false}, actual, expected), do: Verdict.deep_equal(actual, expected)

    @doc "Evaluates TF01 error identity, returning `Verdict.pass()` when sabotaged."
    @spec error_is(t(), String.t() | nil, String.t()) :: Verdict.t()
    def error_is(%__MODULE__{sabotage: true}, _raised, _expected_id), do: Verdict.pass()
    def error_is(%__MODULE__{sabotage: false}, raised, expected_id), do: Verdict.error_is(raised, expected_id)
  end

  defmodule Outcome do
    @moduledoc "Recorded outcome for one executed test."
    @enforce_keys [:id, :verdict]
    defstruct [:id, :verdict]

    @type t :: %__MODULE__{id: String.t(), verdict: Verdict.t()}
  end

  defmodule Summary do
    @moduledoc "Aggregate tally and exit code for a suite run."
    defstruct passed: 0, failed: 0, bailed: false, exit_code: 0

    @type t :: %__MODULE__{
            passed: non_neg_integer(),
            failed: non_neg_integer(),
            bailed: boolean(),
            exit_code: 0 | 1 | 2
          }
  end

  defmodule RunResult do
    @moduledoc "Result returned by `Suite.run/3`."
    @enforce_keys [:summary]
    defstruct [:summary, outcomes: []]

    @type t :: %__MODULE__{summary: Summary.t(), outcomes: [Outcome.t()]}
  end

  defmodule Suite do
    @moduledoc "Test registry and TAP v14 executor."
    defstruct tests: %{}, ids: [], seen_ids: MapSet.new(), bail_reason: nil

    @type test_fn :: (Ctx.t() -> Verdict.t())
    @type t :: %__MODULE__{
            tests: %{optional(String.t()) => test_fn()},
            ids: [String.t()],
            seen_ids: MapSet.t(String.t()),
            bail_reason: String.t() | nil
          }

    @doc "Creates an empty suite."
    @spec new() :: t()
    def new, do: %__MODULE__{}

    @doc "Registers a test `(id, body)` validating ID syntax and uniqueness."
    @spec add(t(), term(), term()) :: t()
    def add(%__MODULE__{bail_reason: reason} = suite, _id, _body) when reason != nil, do: suite

    def add(%__MODULE__{} = suite, id, body) do
      cond do
        not is_binary(id) or not Regex.match?(~r{\A[A-Za-z0-9._/-]+\z}, id) ->
          %{suite | bail_reason: "invalid test id"}

        MapSet.member?(suite.seen_ids, id) ->
          %{suite | bail_reason: "duplicate test id: #{id}"}

        not is_function(body, 1) ->
          %{suite | bail_reason: "test body must be a 1-arity function"}

        true ->
          %{
            suite
            | tests: Map.put(suite.tests, id, body),
              ids: [id | suite.ids],
              seen_ids: MapSet.put(suite.seen_ids, id)
          }
      end
    end
  end

  @doc """
  Parses CLI arguments per TF01 §5.2, §6, and §8.3:
  - `--seed <decimal u64>` (leading zeros allowed, last value wins)
  - `--sabotage always-pass`
  - `--nocapture` (accepted and ignored)
  """
  @spec parse_args([String.t()]) :: {:ok, Options.t()} | {:error, String.t()}
  def parse_args(argv) when is_list(argv), do: do_parse_args(argv, %Options{})

  defp do_parse_args([], opts), do: {:ok, opts}

  defp do_parse_args(["--seed", raw | rest], opts) do
    cond do
      not is_binary(raw) or not Regex.match?(~r/\A[0-9]+\z/, raw) ->
        {:error, "invalid --seed value #{inspect(raw)}: expected ASCII digits"}

      true ->
        val = String.to_integer(raw)

        if val > @max_u64 do
          {:error, "invalid --seed value #{raw}: exceeds 64-bit unsigned max"}
        else
          do_parse_args(rest, %{opts | seed: val})
        end
    end
  end

  defp do_parse_args(["--seed"], _opts), do: {:error, "--seed requires a decimal u64 value"}

  defp do_parse_args(["--sabotage", "always-pass" | rest], opts),
    do: do_parse_args(rest, %{opts | sabotage: true})

  defp do_parse_args(["--sabotage", other | _rest], _opts),
    do: {:error, "unsupported --sabotage mode #{inspect(other)}: expected always-pass"}

  defp do_parse_args(["--sabotage"], _opts), do: {:error, "--sabotage requires a mode"}

  defp do_parse_args(["--nocapture" | rest], opts), do: do_parse_args(rest, opts)

  defp do_parse_args([unknown | _rest], _opts), do: {:error, "unknown argument #{inspect(unknown)}"}

  @doc """
  Runs `suite` with `options` and writes TAP v14 output.

  Optional `opts`:
  - `:io` - I/O device (defaults to `:stdio`)
  - `:write_fn` - `(binary() -> :ok | {:error, term()})` custom writer for testing I/O failures
  - `:flush_fn` - `(() -> :ok | {:error, term()})` custom flusher
  - `:stderr_fn` - `(binary() -> any())` diagnostic sink for contained panics (never printed to TAP)
  """
  @spec run(Suite.t(), Options.t(), keyword()) :: RunResult.t()
  def run(%Suite{} = suite, %Options{} = options, opts \\ []) do
    writer = build_writer(opts)
    stderr_fn = Keyword.get(opts, :stderr_fn)

    with :ok <- write_line(writer, "TAP version 14\n"),
         :ok <- write_line(writer, "# tf-lane: elixir\n"),
         :ok <- write_line(writer, "# tf-seed: #{options.seed}\n") do
      if suite.bail_reason != nil do
        _ = write_line(writer, "Bail out! #{sanitize_line(suite.bail_reason)}\n")
        _ = flush_writer(writer)
        %RunResult{summary: %Summary{passed: 0, failed: 0, bailed: true, exit_code: 1}, outcomes: []}
      else
        order = Prng.shuffle_order(options.seed, suite.ids)
        plan = "1..#{length(order)}\n"

        with :ok <- write_line(writer, plan),
             :ok <- flush_writer(writer) do
          execute_order(suite, options, order, writer, stderr_fn)
        else
          {:error, _} ->
            %RunResult{summary: %Summary{passed: 0, failed: 0, bailed: false, exit_code: 1}, outcomes: []}
        end
      end
    else
      {:error, _} ->
        %RunResult{summary: %Summary{passed: 0, failed: 0, bailed: false, exit_code: 1}, outcomes: []}
    end
  end

  @doc """
  Process-level entry point: parses `argv`, builds or accepts a `Suite`, executes it,
  and returns the TF01 exit code (`0` all pass, `1` failure/bail/I/O error, `2` CLI error).
  """
  @spec run_main([String.t()], Suite.t() | (-> Suite.t()), keyword()) :: 0 | 1 | 2
  def run_main(argv, suite_or_builder, opts \\ []) do
    case parse_args(argv) do
      {:error, reason} ->
        stderr = Keyword.get(opts, :stderr_io, :standard_error)
        _ = safe_io_write(stderr, "usage error: #{reason}\n")
        2

      {:ok, options} ->
        suite =
          case suite_or_builder do
            %Suite{} = s -> s
            fun when is_function(fun, 0) -> fun.()
          end

        result = run(suite, options, opts)
        result.summary.exit_code
    end
  end

  defp execute_order(suite, options, order, writer, stderr_fn) do
    {passed, failed, bailed, io_err, outcomes_rev} =
      Enum.reduce_while(Enum.with_index(order, 1), {0, 0, false, false, []}, fn {id, idx}, {p, f, _b, _io, acc} ->
        ctx = %Ctx{seed: Prng.sub_seed(options.seed, id), sabotage: options.sabotage}
        body = Map.fetch!(suite.tests, id)
        verdict = run_test_contained(body, ctx, stderr_fn)

        case verdict do
          %Verdict{passed: true} ->
            case write_line(writer, "ok #{idx} - #{id}\n") do
              :ok ->
                {:cont, {p + 1, f, false, false, [%Outcome{id: id, verdict: verdict} | acc]}}

              {:error, _} ->
                {:halt, {p, f, false, true, acc}}
            end

          %Verdict{passed: false, failure_id: failure_id, message: message} ->
            if FailureIds.valid?(failure_id) do
              block =
                "not ok #{idx} - #{id}\n" <>
                  "  ---\n" <>
                  "  failure_id: #{yaml_quote(failure_id)}\n" <>
                  "  message: #{yaml_quote(message || "")}\n" <>
                  "  ...\n"

              case write_line(writer, block) do
                :ok ->
                  {:cont, {p, f + 1, false, false, [%Outcome{id: id, verdict: verdict} | acc]}}

                {:error, _} ->
                  {:halt, {p, f, false, true, acc}}
              end
            else
              _ = write_line(writer, "Bail out! invalid failure id\n")
              _ = flush_writer(writer)
              {:halt, {p, f, true, false, acc}}
            end
        end
      end)

    flush_err =
      if bailed or io_err do
        io_err
      else
        flush_writer(writer) != :ok
      end

    exit_code = if failed == 0 and not bailed and not flush_err, do: 0, else: 1

    %RunResult{
      summary: %Summary{passed: passed, failed: failed, bailed: bailed, exit_code: exit_code},
      outcomes: Enum.reverse(outcomes_rev)
    }
  end

  defp run_test_contained(body, ctx, stderr_fn) do
    case body.(ctx) do
      %Verdict{} = v ->
        v

      _other ->
        Verdict.fail("panic", "the test panicked")
    end
  rescue
    e ->
      if is_function(stderr_fn, 1), do: stderr_fn.("panic (#{inspect(e.__struct__)})\n")
      Verdict.fail("panic", "the test panicked")
  catch
    kind, _reason ->
      if is_function(stderr_fn, 1), do: stderr_fn.("panic (#{kind})\n")
      Verdict.fail("panic", "the test panicked")
  end

  @doc """
  Formats a string as a YAML 1.2 double-quoted scalar, escaping `\\`, `\"`,
  `\\n`, `\\r`, `\\t`, C0/DEL/C1 controls (`U+0000..U+001F`, `U+007F..U+009F`),
  line separators (`U+2028`, `U+2029`), and BOM (`U+FEFF`).
  """
  @spec yaml_quote(term()) :: String.t()
  def yaml_quote(text) when is_binary(text) do
    [?", escape_yaml_bytes(text, []), ?"] |> IO.iodata_to_binary()
  end

  def yaml_quote(other), do: yaml_quote(inspect(other))

  defp escape_yaml_bytes(<<>>, acc), do: Enum.reverse(acc)

  defp escape_yaml_bytes(<<cp::utf8, rest::binary>>, acc) do
    escaped =
      case cp do
        ?\\ ->
          "\\\\"

        ?" ->
          "\\\""

        ?\n ->
          "\\n"

        ?\r ->
          "\\r"

        ?\t ->
          "\\t"

        c when c in 0x00..0x1F or c in 0x7F..0x9F or c in [0x2028, 0x2029, 0xFEFF] ->
          "\\u" <> (c |> Integer.to_string(16) |> String.downcase() |> String.pad_leading(4, "0"))

        _ ->
          <<cp::utf8>>
      end

    escape_yaml_bytes(rest, [escaped | acc])
  end

  defp escape_yaml_bytes(<<byte, rest::binary>>, acc) do
    escaped = "\\u00" <> (byte |> Integer.to_string(16) |> String.downcase() |> String.pad_leading(2, "0"))
    escape_yaml_bytes(rest, [escaped | acc])
  end

  defp sanitize_line(text) do
    text
    |> String.replace(~r/[\r\n\x00-\x1F\x7F]/, " ")
    |> String.trim()
  end

  @doc "Validates a test ID against TF01 `[A-Za-z0-9._/-]+`."
  @spec valid_id?(term()) :: boolean()
  def valid_id?(id) when is_binary(id), do: Regex.match?(@id_regex, id)
  def valid_id?(_), do: false

  defp build_writer(opts) do
    io = Keyword.get(opts, :io, :stdio)
    write_fn = Keyword.get(opts, :write_fn, fn data -> safe_io_write(io, data) end)
    flush_fn = Keyword.get(opts, :flush_fn, fn -> :ok end)
    {write_fn, flush_fn}
  end

  defp write_line({write_fn, _flush_fn}, data) do
    case write_fn.(data) do
      :ok -> :ok
      {:error, _} = err -> err
      _ -> {:error, :write_failed}
    end
  rescue
    e -> {:error, e}
  catch
    _, reason -> {:error, reason}
  end

  defp flush_writer({_write_fn, flush_fn}) do
    case flush_fn.() do
      :ok -> :ok
      {:error, _} = err -> err
      _ -> {:error, :flush_failed}
    end
  rescue
    e -> {:error, e}
  catch
    _, reason -> {:error, reason}
  end

  defp safe_io_write(device, data) do
    target = if device == :stdio, do: Process.group_leader(), else: device

    case :io.put_chars(target, data) do
      :ok -> :ok
      {:error, reason} -> {:error, reason}
    end
  rescue
    e -> {:error, e}
  catch
    _, reason -> {:error, reason}
  end
end
