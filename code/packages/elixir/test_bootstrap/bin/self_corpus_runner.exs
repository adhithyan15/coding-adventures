# Standalone CLI runner for the 85-case TF01 test-bootstrap-v1 self-corpus.
#
# Run after `mix compile`:
#   mix run --no-compile bin/self_corpus_runner.exs [--seed N] [--sabotage always-pass]

alias CodingAdventures.TestBootstrap.{Harness, SelfCorpus, Tfv}

defmodule CodingAdventures.TestBootstrap.SelfCorpusCli do
  @moduledoc false

  def main(argv) do
    exit_code =
      Harness.run_main(argv, fn ->
        path = find_cases_tfv!(File.cwd!())
        records = path |> File.read!() |> Tfv.parse_file()
        SelfCorpus.build_suite(records)
      end)

    System.halt(exit_code)
  end

  defp find_cases_tfv!(dir) do
    candidate = Path.join(dir, "code/specs/fixtures/test-bootstrap-v1/cases.tfv")

    cond do
      File.regular?(candidate) ->
        candidate

      Path.dirname(dir) == dir ->
        raise "could not locate code/specs/fixtures/test-bootstrap-v1/cases.tfv"

      true ->
        find_cases_tfv!(Path.dirname(dir))
    end
  end
end

CodingAdventures.TestBootstrap.SelfCorpusCli.main(System.argv())
