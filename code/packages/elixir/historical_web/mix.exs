defmodule CodingAdventures.HistoricalWeb.MixProject do
  use Mix.Project

  def project do
    [
      app: :coding_adventures_historical_web,
      version: "0.1.0",
      elixir: "~> 1.18",
      start_permanent: Mix.env() == :prod,
      deps: deps(),
      test_coverage: [summary: [threshold: 95]]
    ]
  end

  def application, do: [extra_applications: [:logger]]

  defp deps do
    [{:coding_adventures_test_bootstrap, path: "../test_bootstrap", only: :test}]
  end
end
