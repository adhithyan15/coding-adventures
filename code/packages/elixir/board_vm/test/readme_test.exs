defmodule CodingAdventures.BoardVm.ReadmeTest do
  # The README leads with runnable examples; this keeps them runnable. Every
  # ```elixir block preceded by a `<!-- readme-test -->` marker is compiled
  # and run, in order. The examples assert with pattern matches, so an
  # example that stops being true fails here with a MatchError.
  use ExUnit.Case, async: false

  @readme Path.expand("../README.md", __DIR__)
  @external_resource @readme

  test "the README's marked examples run" do
    blocks =
      ~r/<!-- readme-test -->\n```elixir\n(.*?)```/s
      |> Regex.scan(File.read!(@readme), capture: :all_but_first)
      |> List.flatten()

    assert length(blocks) == 2

    for block <- blocks do
      Code.compile_string(block, "README.md")
    end
  end
end
