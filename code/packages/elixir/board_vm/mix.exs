defmodule CodingAdventures.BoardVm.MixProject do
  use Mix.Project

  # ---------------------------------------------------------------------------
  # coding_adventures_board_vm — a Board VM SDK for the BEAM (spec BVM04g).
  #
  # There is one Board VM, in Rust. The bytes (bytecode, frames, the virtual
  # board) belong to the shared Rust crates, reached through this package's
  # own NIF in native/board_vm_native, built on code/packages/rust/
  # erl-nif-bridge. BUILD compiles it and copies it to
  # priv/board_vm_native.so, where Native's @on_load finds it. Elixir keeps
  # the API, the DSL, supervision and typo-safe errors.
  #
  # No Hex dependencies. The only Mix dependency is test-only: the Elixir
  # lane's own property-based testing and fuzzing engines in
  # `test_bootstrap`.
  # ---------------------------------------------------------------------------

  def project do
    [
      app: :coding_adventures_board_vm,
      version: "0.2.0",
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
        # Native's function bodies are stubs that the NIF replaces when the
        # module loads, so no test can run them; the Rust behind them is
        # measured separately (see README, "Testing").
        ignore_modules: [~r/\.Test\./, :board_vm_erlang_client, CodingAdventures.BoardVm.Native]
      ],
      description:
        "Board VM SDK for the BEAM over the shared Rust Board VM (a NIF): supervised boards, a compile-time DSL, a virtual board."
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
