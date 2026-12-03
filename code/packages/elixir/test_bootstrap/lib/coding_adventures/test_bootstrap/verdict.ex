defmodule CodingAdventures.TestBootstrap.Verdict do
  @moduledoc """
  Pure Level 0 verdict core (TF01 §3).

  Verdicts are data values (`%Verdict{passed: true | false, failure_id: ..., message: ...}`).
  Constructing `fail/2` intentionally does not restrict `failure_id` so the
  TAP serialization boundary in `Harness` must enforce the closed 15-ID
  vocabulary even on caller-constructed verdicts.
  """
  alias CodingAdventures.TestBootstrap.CorpusJson.Canon
  alias CodingAdventures.TestBootstrap.Tfv

  defstruct passed: true, failure_id: nil, message: nil

  @type t :: %__MODULE__{
          passed: boolean(),
          failure_id: String.t() | nil,
          message: String.t() | nil
        }

  @doc "Constructs a passing L0 verdict."
  @spec pass() :: t()
  def pass, do: %__MODULE__{passed: true, failure_id: nil, message: nil}

  @doc "Constructs a failing L0 verdict with `failure_id` and diagnostic `message`."
  @spec fail(term(), term()) :: t()
  def fail(failure_id, message),
    do: %__MODULE__{passed: false, failure_id: failure_id, message: message}

  @doc "Returns `true` iff `verdict` is a passing `%Verdict{}`."
  @spec pass?(term()) :: boolean()
  def pass?(%__MODULE__{passed: true}), do: true
  def pass?(_), do: false

  @doc "TF01 §3.1 pure deep equality check returning `pass()` or `fail(\"not-deep-equal\", ...)`."
  @spec deep_equal(Tfv.value(), Tfv.value()) :: t()
  def deep_equal(actual, expected) do
    if Tfv.values_equal?(actual, expected) do
      pass()
    else
      fail(
        "not-deep-equal",
        "expected #{Tfv.encode_value(expected)}, got #{Tfv.encode_value(actual)}"
      )
    end
  end

  @doc """
  TF01 §3.2 pure error identity check:
  - `nil` -> `fail("no-error", ...)`
  - equal to `expected_id` -> `pass()`
  - otherwise -> `fail("wrong-error", ...)`
  """
  @spec error_is(String.t() | nil, String.t()) :: t()
  def error_is(nil, expected_id) when is_binary(expected_id),
    do: fail("no-error", ~s(expected error "#{escape_debug(expected_id)}", none raised))

  def error_is(raised, expected_id) when is_binary(raised) and is_binary(expected_id) do
    if raised === expected_id do
      pass()
    else
      fail(
        "wrong-error",
        ~s(expected error "#{escape_debug(expected_id)}", got "#{escape_debug(raised)}")
      )
    end
  end

  defp escape_debug(text), do: Canon.escape(text, quote: true)
end
