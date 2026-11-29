## Changed

- The build-tool conformance runner now reuses successful schema metadata
  checks for identical JSON schemas while creating a fresh validator and
  validating each document independently.
