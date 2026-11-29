The build tool now selects `elixir/historical_web` for the exact shared HWEB-00
vectors file and records that file as its sole fallback hash input and Kiln
repository input. Linux and Windows projection tests confirm the test bootstrap
dependency stays attached to the package.
