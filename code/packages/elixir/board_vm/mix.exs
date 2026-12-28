defmodule CodingAdventures.BoardVm.MixProject do
  use Mix.Project

  # ---------------------------------------------------------------------------
  # coding_adventures_board_vm — a Board VM SDK for the BEAM (spec BVM04g).
  #
  # Pure Elixir/Erlang: no NIF, no port program, no Rust. The point of the
  # package is to show that BVM1 bytecode and the BVM01 wire protocol are the
  # interface a language targets, not the Rust library that happens to
  # implement them first.
  #
  # The only dependency is test-only: the Elixir lane's own property-based
  # testing and fuzzing engines in `test_bootstrap`.
  # ---------------------------------------------------------------------------

  def project do
    [
      app: :coding_adventures_board_vm,
      version: "0.1.0",
      elixir: "~> 1.18",
      start_permanent: Mix.env() == :prod,
      elixirc_paths: elixirc_paths(Mix.env()),
      # The Erlang interop client lives with the test support code.
      erlc_paths: erlc_paths(Mix.env()),
      deps: deps(),
      # Coverage measures the library only: test helpers (the loopback
      # server, fixture readers, the Erlang client) are excluded.
      test_coverage: [
        summary: [threshold: 95],
        ignore_modules: [~r/\.Test\./, :board_vm_erlang_client]
      ],
      description:
        "Board VM SDK for the BEAM: BVM1 bytecode, BVM01 protocol, supervised boards, a compile-time DSL."
    ]
  end

  def application, do: [extra_applications: [:logger]]

  defp elixirc_paths(:test), do: ["lib", "test/support"]
  defp elixirc_paths(_), do: ["lib"]

  defp erlc_paths(:test), do: ["test/support"]
  defp erlc_paths(_), do: []

  defp deps do
    [{:coding_adventures_test_bootstrap, path: "../test_bootstrap", only: :test}]
  end
end
