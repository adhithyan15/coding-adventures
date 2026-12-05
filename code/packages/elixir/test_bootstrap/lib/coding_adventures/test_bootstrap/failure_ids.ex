defmodule CodingAdventures.TestBootstrap.FailureIds do
  @moduledoc """
  The closed 15-ID failure vocabulary of TF01 §5.3, VER05m, and VER06n.

  The TAP serialization boundary enforces `valid?/1` before printing any
  `not ok` line so unregistered, blank, uppercase, or injection-bearing failure
  IDs trigger `Bail out! invalid failure id` rather than forging TAP output.
  """
  alias CodingAdventures.TestBootstrap.Fuzz
  alias CodingAdventures.TestBootstrap.Pbt

  @l0_ids [
    "not-deep-equal",
    "no-error",
    "wrong-error",
    "panic",
    "corpus-mismatch",
    "corpus-malformed"
  ]

  @all @l0_ids ++ Pbt.FailureIds.all() ++ Fuzz.FailureIds.all()
  @all_set MapSet.new(@all)

  @doc "The 6 Level 0 core and runner failure IDs."
  @spec l0() :: [String.t()]
  def l0, do: @l0_ids

  @doc "All 15 registered TF01 / VER05m / VER06n failure IDs."
  @spec all() :: [String.t()]
  def all, do: @all

  @doc "Returns `true` iff `candidate` is a binary in the closed 15-ID vocabulary."
  @spec valid?(term()) :: boolean()
  def valid?(candidate) when is_binary(candidate), do: MapSet.member?(@all_set, candidate)
  def valid?(_), do: false
end
