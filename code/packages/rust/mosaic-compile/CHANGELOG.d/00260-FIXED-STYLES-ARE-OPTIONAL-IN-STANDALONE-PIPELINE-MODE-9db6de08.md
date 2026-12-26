### Fixed - styles are optional in standalone pipeline mode

Standalone pipeline compilation now accepts `--interface` and `--layout`
without `--style`. The compiler supplies an empty local stylesheet while still
composing styles from referenced packages, matching Mosaic package discovery's
existing optional-`.msl` contract.

