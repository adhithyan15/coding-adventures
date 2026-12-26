`kiln pilot gate` now refuses a directory at `--summary` instead of removing an
empty one. `required_capabilities.json` also declares the creating of the
`--summary` and `--engine-output` files, and names the gate's `kiln-build-*`
temporary directory (#22955).
